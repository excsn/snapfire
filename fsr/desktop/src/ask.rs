//! Asking the user to open folders for the app's tools. The window shows its folder chooser at each folder and keeps
//! what the user chooses. A tools process with no window, such as the one `--mcp` starts, leaves its request in the
//! application's data directory, where the open window finds it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::{Error, Folders};

/// The folder in an application's data directory that holds requests on their way to the window.
pub const REQUESTS_DIR: &str = "folder-requests";

/// The file in it the open window holds locked.
const WINDOW_LOCK: &str = "window.lock";

/// How long a tools process waits for the user to answer the chooser.
const WAIT: Duration = Duration::from_secs(120);

const EVERY: Duration = Duration::from_millis(100);

/// What the window hands its answer to, once: `Ok` when the user answered, whatever they chose.
pub type Answer = Box<dyn FnOnce(Result<(), String>) + Send>;

type Show = Arc<dyn Fn(Vec<PathBuf>, Option<String>, Answer) + Send + Sync>;

/// How the window open in this process is asked.
static HERE: Mutex<Option<Show>> = Mutex::new(None);

static NUMBER: AtomicU64 = AtomicU64::new(1);

#[derive(Serialize, Deserialize)]
struct Request {
  folders: Vec<PathBuf>,
  reason: Option<String>,
}

/// The folders of `folders` the user is asked for, in their order: none that is a whole home, a volume or the root and
/// none inside another of them.
pub fn askable(folders: &[PathBuf], home: Option<&Path>) -> Vec<PathBuf> {
  let mut asked: Vec<PathBuf> = Vec::new();
  for folder in folders {
    if !crate::access::asked_for(folder, home) || asked.iter().any(|held| folder.starts_with(held)) {
      continue;
    }
    asked.retain(|held| !held.starts_with(folder));
    asked.push(folder.clone());
  }
  asked
}

/// Shows the chooser at each of `folders` through `pick`, which is handed its title and the folder to open at, and
/// keeps each folder the user chooses in `kept`. A chooser the user closes keeps nothing.
pub fn choose_folders(folders: &[PathBuf], reason: Option<&str>, kept: &Folders, pick: impl Fn(&str, &Path) -> Option<PathBuf>) -> Result<(), Error> {
  for folder in folders {
    let choose = format!("Choose {} to give access to it.", folder.display());
    let title = reason.map_or_else(|| choose.clone(), |reason| format!("{reason}. {choose}"));
    if let Some(chosen) = pick(&title, folder) {
      kept.remember(&chosen)?;
    }
  }
  Ok(())
}

/// Keeps the window's requests answered until dropped.
#[must_use = "requests stop being answered when this is dropped"]
pub struct Watching {
  stopped: Arc<AtomicBool>,
  _lock: std::fs::File,
}

impl Drop for Watching {
  fn drop(&mut self) {
    self.stopped.store(true, Ordering::Relaxed);
  }
}

/// Answers the requests tools processes leave under `dir`, the application's data directory, for as long as the
/// result lives: `show` is handed each one's folders and reason with what takes the answer, on a thread of its own.
/// It holds the lock that tells those processes a window is open.
pub fn watch_requests(dir: &Path, show: impl Fn(Vec<PathBuf>, Option<String>, Answer) + Send + Sync + 'static) -> Result<Watching, Error> {
  let requests = dir.join(REQUESTS_DIR);
  let failed = |what: &str, e: std::io::Error| Error(format!("desktop: {what} {}: {e}", requests.display()));
  std::fs::create_dir_all(&requests).map_err(|e| failed("cannot make", e))?;
  let lock = std::fs::File::create(requests.join(WINDOW_LOCK)).map_err(|e| failed("cannot write in", e))?;
  lock.try_lock().map_err(|_| Error(format!("desktop: another window answers the requests in {}", requests.display())))?;
  let stopped = Arc::new(AtomicBool::new(false));
  let stop = stopped.clone();
  std::thread::Builder::new()
    .name("folder-requests".to_owned())
    .spawn(move || {
      while !stop.load(Ordering::Relaxed) {
        for entry in std::fs::read_dir(&requests).into_iter().flatten().flatten() {
          let path = entry.path();
          if path.extension().is_none_or(|extension| extension != "json") {
            continue;
          }
          let read = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<Request>(&bytes).ok());
          let _ = std::fs::remove_file(&path);
          let Some(request) = read else { continue };
          let done = path.with_extension("done");
          show(request.folders, request.reason, Box::new(move |answered| drop(write_whole(&done, answered.err().unwrap_or_default().as_bytes()))));
        }
        std::thread::sleep(EVERY);
      }
    })
    .map_err(|e| Error(format!("desktop: cannot watch for folder requests: {e}")))?;
  Ok(Watching { stopped, _lock: lock })
}

/// Writes `bytes` at `path` so a reader sees all of them or no file.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
  let part = path.with_extension("part");
  std::fs::write(&part, bytes)?;
  std::fs::rename(&part, path)
}

/// Asks the window of the application named `app`, open in another process, to show its chooser at `folders`, and
/// waits up to two minutes for the user. `dir` is the application's data directory. `Err` says why the user was not
/// asked or did not answer.
pub fn request_of_window(dir: &Path, app: &str, folders: &[PathBuf], reason: Option<&str>) -> Result<(), String> {
  let requests = dir.join(REQUESTS_DIR);
  let closed = || format!("{app} is not open. Open {app}, then call `folders_request` again.");
  match std::fs::File::open(requests.join(WINDOW_LOCK)) {
    Ok(lock) if lock.try_lock().is_err() => {}
    _ => return Err(closed()),
  }
  let name = format!("{}-{}", std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed));
  let (asked, done) = (requests.join(format!("{name}.json")), requests.join(format!("{name}.done")));
  let request = serde_json::to_vec(&Request { folders: folders.to_vec(), reason: reason.map(str::to_owned) }).map_err(|e| e.to_string())?;
  write_whole(&asked, &request).map_err(|e| format!("{app}'s window could not be asked: {e}"))?;
  let since = Instant::now();
  loop {
    if let Ok(answered) = std::fs::read_to_string(&done) {
      let _ = std::fs::remove_file(&done);
      return if answered.is_empty() { Ok(()) } else { Err(answered) };
    }
    if since.elapsed() > WAIT {
      let _ = std::fs::remove_file(&asked);
      return Err(format!("The user has not answered {app}'s folder chooser in {} seconds. Call `folders` later to see what they opened.", WAIT.as_secs()));
    }
    std::thread::sleep(EVERY);
  }
}

/// Makes `show` how the window open in this process is asked and answers the requests of tools processes under `dir`.
pub(crate) fn here(dir: Option<&Path>, show: impl Fn(Vec<PathBuf>, Option<String>, Answer) + Send + Sync + 'static) -> Option<Watching> {
  let show: Show = Arc::new(show);
  *HERE.lock() = Some(show.clone());
  dir.and_then(|dir| watch_requests(dir, move |folders, reason, answer| show(folders, reason, answer)).ok())
}

/// Asks the user to open `folders` for the application named `app` whose data directory is `dir`: through the window
/// open in this process, else through the one open in another. A whole home, a volume and the root are never asked for.
pub(crate) async fn ask(dir: PathBuf, app: String, folders: Vec<PathBuf>, reason: Option<String>) -> Result<(), String> {
  let asked = askable(&folders, crate::bridge::user_home().as_deref());
  if asked.is_empty() {
    let named: Vec<String> = folders.iter().map(|folder| format!("`{}`", folder.display())).collect();
    return Err(format!(
      "The nearest folder that is there is {}, which {app} never asks for: it is a whole home folder, a volume or the disk. Name a folder inside it that is already there. The user has to make a folder that is not there yet.",
      named.join(" and ")
    ));
  }
  let here = HERE.lock().clone();
  tokio::task::spawn_blocking(move || match here {
    Some(show) => {
      let (answered, answer) = std::sync::mpsc::channel();
      show(asked, reason, Box::new(move |result| drop(answered.send(result))));
      answer.recv_timeout(WAIT).unwrap_or_else(|_| Err(format!("The user has not answered {app}'s folder chooser in {} seconds. Call `folders` later to see what they opened.", WAIT.as_secs())))
    }
    None => request_of_window(&dir, &app, &asked, reason.as_deref()),
  })
  .await
  .unwrap_or_else(|e| Err(format!("the folder chooser could not be shown: {e}")))
}
