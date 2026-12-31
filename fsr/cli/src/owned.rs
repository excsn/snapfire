//! What `fsr dev` started and is answerable for. [`watch`] starts a second process that outlives it: `fsr dev` names each process it starts there and, when the pipe between them closes, whatever is left of them is stopped. The kernel closes that pipe however `fsr dev` ended, so a kill it cannot catch leaves nothing running. [`stop`] ends the same processes while `fsr dev` is still there, so one it waits for does not hold it.
//!
//! No process has to cooperate: each is asked with SIGTERM and killed after [`GRACE`], with everything below it.

use std::io;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The argument that makes this binary the watcher.
pub const WATCHER: &str = "__owned-by-fsr-dev";

/// How long a process has between being asked to stop and being killed: the host's own shutdown plus a little more.
const GRACE: Duration = Duration::from_secs(6);

/// The same for a build step `fsr dev` waits for when it is told to stop.
const WORK_GRACE: Duration = Duration::from_secs(2);

/// How long `fsr dev` has to end on its own once told to stop.
const END_WITHIN: Duration = Duration::from_secs(10);

static STOPPING: AtomicBool = AtomicBool::new(false);

/// Whether `fsr dev` was told to stop, after which it starts nothing.
pub(crate) fn stopping() -> bool {
  STOPPING.load(Ordering::SeqCst)
}

/// Starts `command` as a process of `fsr dev`'s, which stops with it. Outside `fsr dev` it is an ordinary spawn.
pub(crate) fn spawn(command: &mut Command) -> io::Result<Child> {
  if stopping() {
    return Err(io::Error::other("fsr dev is stopping"));
  }
  let child = command.spawn()?;
  table::own(child.id());
  Ok(child)
}

/// [`Command::output`] of a process of `fsr dev`'s.
pub(crate) fn output(command: &mut Command) -> io::Result<std::process::Output> {
  use std::process::Stdio;
  spawn(command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()))?.wait_with_output()
}

/// Takes in a process a library started for `fsr dev`, which knows no id of it.
pub(crate) fn adopt() {
  table::adopt();
}

#[cfg(not(unix))]
mod table {
  pub(super) fn own(_: u32) {}
  pub(super) fn adopt() {}
}

#[cfg(not(unix))]
pub(crate) fn watch() {}

#[cfg(not(unix))]
pub(crate) fn stop() {
  STOPPING.store(true, Ordering::SeqCst);
}

#[cfg(not(unix))]
pub fn watcher() {}

#[cfg(unix)]
pub(crate) use unix::{stop, watch};
#[cfg(unix)]
pub use unix::watcher;
#[cfg(unix)]
use unix as table;

#[cfg(unix)]
mod unix {
  use std::collections::{BTreeMap, HashMap};
  use std::io::{BufRead, Write};
  use std::os::unix::process::CommandExt;
  use std::process::{ChildStdin, Command, Stdio};
  use std::sync::atomic::Ordering;
  use std::time::{Duration, Instant};

  use parking_lot::Mutex;

  use super::{END_WITHIN, GRACE, STOPPING, WATCHER, WORK_GRACE};

  const LOOK: Duration = Duration::from_millis(100);

  /// The write end of the watcher's input and the watcher's id.
  static HELD: Mutex<Option<(ChildStdin, u32)>> = Mutex::new(None);

  struct Process {
    parent: u32,
    /// When it started, which tells it from a later process given the same id.
    started: String,
  }

  /// Every process that is running, by id.
  fn processes() -> HashMap<u32, Process> {
    let read = |ps: &str| Command::new(ps).args(["-axo", "pid=,ppid=,stat=,lstart="]).env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null()).output();
    let Ok(out) = read("/bin/ps").or_else(|_| read("ps")) else { return HashMap::new() };
    String::from_utf8_lossy(&out.stdout)
      .lines()
      .filter_map(|line| {
        let mut fields = line.split_whitespace();
        let (pid, parent, state) = (fields.next()?.parse().ok()?, fields.next()?.parse().ok()?, fields.next()?);
        (!state.starts_with('Z')).then(|| (pid, Process { parent, started: fields.collect::<Vec<_>>().join(" ") }))
      })
      .collect()
  }

  /// Every process below one of `roots`, the roots left out.
  fn below(roots: &[u32], running: &HashMap<u32, Process>) -> Vec<u32> {
    let mut found: Vec<u32> = roots.to_vec();
    let mut at = 0;
    while at < found.len() {
      let parent = found[at];
      let children: Vec<u32> = running.iter().filter(|(pid, process)| process.parent == parent && !found.contains(pid)).map(|(pid, _)| *pid).collect();
      found.extend(children);
      at += 1;
    }
    found.split_off(roots.len())
  }

  fn signal(pid: u32, signal: libc::c_int) {
    let Ok(pid) = libc::pid_t::try_from(pid) else { return };
    // SAFETY: kill with a positive id and a valid signal touches no memory.
    unsafe {
      libc::kill(pid, signal);
    }
  }

  /// Processes by id, each with when it started, kept until it ends whatever became of its parent.
  #[derive(Default)]
  struct Known(BTreeMap<u32, String>);

  impl Known {
    fn add(&mut self, pid: u32, running: &HashMap<u32, Process>) {
      if let Some(process) = running.get(&pid) {
        self.0.insert(pid, process.started.clone());
      }
    }

    /// Drops the ones that ended and takes in what is below `roots` and below the ones still known.
    fn look(&mut self, roots: &[u32], running: &HashMap<u32, Process>) {
      self.0.retain(|pid, started| running.get(pid).is_some_and(|process| process.started == *started));
      let from: Vec<u32> = roots.iter().copied().chain(self.0.keys().copied()).collect();
      for pid in below(&from, running) {
        self.add(pid, running);
      }
    }
  }

  /// The processes being stopped, each with when it was asked to.
  #[derive(Default)]
  struct Asked(BTreeMap<u32, (String, Instant)>);

  impl Asked {
    /// Asks each of `pids` once and kills one that was asked `grace` ago.
    fn stop(&mut self, known: &Known, running: &HashMap<u32, Process>, grace: Duration) {
      for pid in known.0.keys() {
        let Some(process) = running.get(pid) else { continue };
        match self.0.get(pid).filter(|(started, _)| *started == process.started) {
          Some((_, asked)) if asked.elapsed() >= grace => signal(*pid, libc::SIGKILL),
          Some(_) => {}
          None => {
            self.0.insert(*pid, (process.started.clone(), Instant::now()));
            signal(*pid, libc::SIGTERM);
          }
        }
      }
    }
  }

  fn tell(line: &str) {
    if let Some((stdin, _)) = HELD.lock().as_mut() {
      let _ = stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush());
    }
  }

  pub(super) fn own(pid: u32) {
    tell(&format!("{pid}\n"));
  }

  pub(super) fn adopt() {
    let Some(watcher) = HELD.lock().as_ref().map(|(_, watcher)| *watcher) else { return };
    let me = std::process::id();
    for (pid, _) in processes().into_iter().filter(|(pid, process)| process.parent == me && *pid != watcher) {
      own(pid);
    }
  }

  /// Starts the watcher, in a session of its own so that neither the terminal's signals nor its closing reach it.
  pub(crate) fn watch() {
    let mut held = HELD.lock();
    if held.is_some() {
      return;
    }
    let Ok(fsr) = std::env::current_exe() else { return };
    let mut command = Command::new(fsr);
    command.arg(WATCHER).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: runs in the child between fork and exec and calls only `setsid`, which is async-signal-safe.
    unsafe {
      command.pre_exec(|| {
        libc::setsid();
        Ok(())
      });
    }
    match command.spawn() {
      Ok(mut child) => *held = child.stdin.take().map(|stdin| (stdin, child.id())),
      Err(e) => eprintln!("dev: a process fsr dev starts may outlive it if it is killed: {e}"),
    }
  }

  /// Stops what `fsr dev` runs, so that whatever it waits for ends. It ends itself when it has not within [`END_WITHIN`] and at once when it is told a second time. The watcher takes what is left either way.
  pub(crate) fn stop() {
    if STOPPING.swap(true, Ordering::SeqCst) {
      std::process::exit(130);
    }
    std::thread::spawn(|| {
      let (me, watcher) = (std::process::id(), HELD.lock().as_ref().map(|(_, watcher)| *watcher));
      let told = Instant::now();
      let mut asked = Asked::default();
      let mut mine = Known::default();
      while told.elapsed() < END_WITHIN {
        let running = processes();
        mine.look(&[me], &running);
        if let Some(watcher) = watcher {
          mine.0.remove(&watcher);
        }
        // The watcher hears of each before any is stopped: one whose parent stops first is below nothing.
        for pid in mine.0.keys().filter(|pid| !asked.0.contains_key(pid)) {
          own(*pid);
        }
        asked.stop(&mine, &running, WORK_GRACE);
        std::thread::sleep(LOOK);
      }
      std::process::exit(130);
    });
  }

  /// The watcher: reads the id of each process `fsr dev` starts until the pipe closes, then stops those still running and what is below them.
  pub fn watcher() {
    let mut owned = Known::default();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
      let Ok(pid) = line.trim().parse::<u32>() else { continue };
      let running = processes();
      owned.look(&[], &running);
      owned.add(pid, &running);
    }
    let mut asked = Asked::default();
    let until = Instant::now() + GRACE * 2;
    while Instant::now() < until {
      let running = processes();
      owned.look(&[], &running);
      if owned.0.is_empty() {
        return;
      }
      asked.stop(&owned, &running, GRACE);
      std::thread::sleep(LOOK);
    }
  }
}
