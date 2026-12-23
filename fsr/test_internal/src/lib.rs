//! What FSR's own tests share. A dev-dependency inside this workspace, never published.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const ROOT_PREFIX: &str = "fsr-test-root-";

/// Where a root is made before its owner holds it, so no sweep sees it unheld under its root name.
const STAGING_PREFIX: &str = "fsr-test-staging-";

/// The file in a root its owner holds an exclusive `flock` on for as long as it runs. The kernel lets it go when the process ends, however it ends.
const OWNER_LOCK: &str = ".owner.lock";

/// How old a staging directory is before a sweep takes it for one whose maker died before renaming it.
const STAGING_AGE: Duration = Duration::from_secs(3600);

/// This process's own directory under the system's temporary one, removed when the process exits. A test's directories go under it, so what a test leaves does not outlive the run. A root whose process was killed before it could remove its own goes the next time any test process starts.
pub fn scratch_root() -> PathBuf {
  static ROOT: OnceLock<PathBuf> = OnceLock::new();
  extern "C" fn remove_root() {
    if let Some(root) = ROOT.get() {
      let _ = std::fs::remove_dir_all(root);
    }
  }
  static OWNER: OnceLock<std::fs::File> = OnceLock::new();
  ROOT
    .get_or_init(|| {
      let system = std::env::temp_dir();
      // Miri cannot signal a process or register an exit hook.
      if !cfg!(miri) {
        sweep_roots_of_dead_processes(&system);
      }
      let started = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default();
      let name = format!("{}-{started}", std::process::id());
      let staging = system.join(format!("{STAGING_PREFIX}{name}"));
      let root = system.join(format!("{ROOT_PREFIX}{name}"));
      std::fs::create_dir_all(&staging).unwrap_or_else(|e| panic!("creating {}: {e}", staging.display()));
      if !cfg!(miri) {
        let lock = std::fs::File::create(staging.join(OWNER_LOCK)).unwrap_or_else(|e| panic!("creating the owner lock in {}: {e}", staging.display()));
        assert!(try_lock(&lock), "a lock nothing else can know of is free");
        let _ = OWNER.set(lock);
      }
      std::fs::rename(&staging, &root).unwrap_or_else(|e| panic!("naming {} {}: {e}", staging.display(), root.display()));
      // SAFETY: registers a function with C linkage that takes nothing, once.
      if !cfg!(miri) {
        unsafe {
          libc::atexit(remove_root);
        }
      }
      root
    })
    .clone()
}

/// Removes the roots no process holds. A root with an owner lock goes when the lock can be taken, whatever pid its name carries, since a pid can be handed to a new process. A root without one, from a build before the lock, goes when no process has the pid its name carries. A staging directory goes once it is an hour old and unheld.
fn sweep_roots_of_dead_processes(system: &Path) {
  let Ok(entries) = std::fs::read_dir(system) else { return };
  for entry in entries.flatten() {
    let name = entry.file_name();
    let Some(name) = name.to_str() else { continue };
    let path = entry.path();
    if let Some(rest) = name.strip_prefix(ROOT_PREFIX) {
      let unheld = match std::fs::File::open(path.join(OWNER_LOCK)) {
        Ok(lock) => try_lock(&lock),
        Err(_) => rest.parse::<i32>().is_ok_and(pid_gone),
      };
      if unheld {
        let _ = std::fs::remove_dir_all(&path);
      }
    } else if name.starts_with(STAGING_PREFIX) {
      let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age > STAGING_AGE);
      let unheld = std::fs::File::open(path.join(OWNER_LOCK)).map(|lock| try_lock(&lock)).unwrap_or(true);
      if old && unheld {
        let _ = std::fs::remove_dir_all(&path);
      }
    }
  }
}

/// Whether no process has `pid`.
fn pid_gone(pid: i32) -> bool {
  // SAFETY: signal 0 only asks whether the process exists.
  let answered = unsafe { libc::kill(pid, 0) };
  answered == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

/// Takes an exclusive lock on `file` without waiting. False when another open file holds one.
fn try_lock(file: &std::fs::File) -> bool {
  use std::os::fd::AsRawFd;
  // SAFETY: `flock` on a descriptor this function borrows for the call.
  unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 }
}

/// A directory of its own under [`scratch_root`], removed when dropped. Two tests, two processes or two runs never share one.
#[derive(Debug)]
pub struct Scratch {
  path: PathBuf,
}

impl Scratch {
  /// An empty directory whose name starts `fsr-<tag>-`.
  pub fn new(tag: &str) -> Self {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = scratch_root().join(format!("fsr-{tag}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap_or_else(|e| panic!("creating {}: {e}", path.display()));
    Self { path }
  }

  pub fn path(&self) -> &Path {
    &self.path
  }

  pub fn join(&self, relative: impl AsRef<Path>) -> PathBuf {
    self.path.join(relative)
  }

  /// Writes `text` at `relative`, making the directories above it.
  pub fn write(&self, relative: impl AsRef<Path>, text: &str) -> PathBuf {
    let file = self.path.join(relative);
    if let Some(parent) = file.parent() {
      std::fs::create_dir_all(parent).unwrap_or_else(|e| panic!("creating {}: {e}", parent.display()));
    }
    std::fs::write(&file, text).unwrap_or_else(|e| panic!("writing {}: {e}", file.display()));
    file
  }
}

impl Drop for Scratch {
  fn drop(&mut self) {
    let _ = std::fs::remove_dir_all(&self.path);
  }
}

/// A request a test needs answered before it can run.
#[derive(Debug, Clone, Copy)]
pub enum Probe<'a> {
  Get(&'a str),
  /// For a document too large to fetch only to learn that it is there.
  Head(&'a str),
}

/// Whether every probe answers with a success within ten seconds. When one does not, `SKIPPED <test>: <url> ...` goes to stderr, which nextest shows for the targets `fsr/.config/nextest.toml` names and `cargo test` shows always.
pub fn answers(test: &str, probes: &[Probe<'_>]) -> bool {
  let client = match fibre_http::SyncClient::builder().timeout(Duration::from_secs(10)).build_sync() {
    Ok(client) => client,
    Err(e) => return skipped(test, &format!("no HTTP client ({e})")),
  };
  for probe in probes {
    let (url, sent) = match probe {
      Probe::Get(url) => (*url, client.get(*url).send()),
      Probe::Head(url) => (*url, client.head(*url).send()),
    };
    match sent {
      Ok(response) if response.status().is_success() => {}
      Ok(response) => return skipped(test, &format!("{url} answered HTTP {}", response.status())),
      Err(e) => return skipped(test, &format!("{url} did not answer ({e})")),
    }
  }
  true
}

/// Writes the skip line past libtest's capture and answers `false`.
pub fn skipped(test: &str, why: &str) -> bool {
  let _ = writeln!(std::io::stderr(), "SKIPPED {test}: {why}");
  false
}

/// The snapfire repository root, two levels above this crate.
pub fn snapfire_root() -> PathBuf {
  Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The checker a test runs: `$SNAPFIRETC`, else the snapfire root's debug build, else `snapfiretc` on `PATH`. With none
/// of them there it is the root's build, so a test's message names what to build.
pub fn snapfiretc() -> PathBuf {
  checker_from(std::env::var_os("SNAPFIRETC"), snapfire_root().join("target/debug/snapfiretc"), std::env::var_os("PATH"))
}

fn checker_from(named: Option<std::ffi::OsString>, built: PathBuf, path: Option<std::ffi::OsString>) -> PathBuf {
  if let Some(named) = named.filter(|v| !v.is_empty()) {
    return PathBuf::from(named);
  }
  if built.is_file() {
    return built;
  }
  path.iter().flat_map(std::env::split_paths).map(|dir| dir.join("snapfiretc")).find(|candidate| candidate.is_file()).unwrap_or(built)
}

/// A response's body as text.
pub async fn body_of<B>(response: http::Response<B>) -> String
where
  B: http_body::Body,
  B::Error: std::fmt::Debug,
{
  use http_body_util::BodyExt;
  let bytes = response.into_body().collect().await.expect("the body reads").to_bytes();
  String::from_utf8(bytes.to_vec()).expect("the body is UTF-8")
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_checker_is_the_named_one_then_the_roots_build_then_the_one_on_path() {
    let dir = scratch_root().join(format!("fsr-checker-{}", std::process::id()));
    let (built, installed) = (dir.join("target/debug/snapfiretc"), dir.join("bin/snapfiretc"));
    std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
    std::fs::write(&installed, "").unwrap();
    let path = Some(std::env::join_paths([dir.join("empty"), dir.join("bin")]).unwrap());
    assert_eq!(checker_from(Some("/named/snapfiretc".into()), built.clone(), path.clone()), PathBuf::from("/named/snapfiretc"));
    assert_eq!(checker_from(None, built.clone(), path.clone()), installed, "no build at the root");
    assert_eq!(checker_from(None, built.clone(), None), built, "nothing installed names the root's build");
    std::fs::create_dir_all(built.parent().unwrap()).unwrap();
    std::fs::write(&built, "").unwrap();
    assert_eq!(checker_from(None, built.clone(), path), built, "the root's build wins over the installed one");
    std::fs::remove_dir_all(&dir).unwrap();
  }

  /// A pid no process holds: a child's, once it has exited and been reaped.
  fn a_gone_pid() -> u32 {
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    pid
  }

  /// DEFECTS 1.312 and 1.313.
  #[test]
  fn a_root_its_owner_holds_is_never_swept_even_when_no_process_has_the_pid_in_its_name() {
    let system = scratch_root().join("sweep-held");
    let _ = std::fs::remove_dir_all(&system);
    std::fs::create_dir_all(&system).unwrap();
    let root = system.join(format!("{ROOT_PREFIX}{}", a_gone_pid()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("held.txt"), "a test is using this").unwrap();
    let lock = std::fs::File::create(root.join(".owner.lock")).unwrap();
    use std::os::fd::AsRawFd;
    // SAFETY: an exclusive lock on a file this test opened.
    assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);
    sweep_roots_of_dead_processes(&system);
    assert!(root.join("held.txt").is_file(), "the sweep removed a root its owner still holds");
    drop(lock);
    sweep_roots_of_dead_processes(&system);
    assert!(!root.exists(), "a root no one holds goes");
    std::fs::remove_dir_all(&system).unwrap();
  }
}
