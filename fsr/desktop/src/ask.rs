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

/// How long a tools process waits for the window of the application it opened.
const OPENS_WITHIN: Duration = Duration::from_secs(30);

/// How long a window tries for its lock, which a tools process looking for a window holds for an instant.
const LOCKS_WITHIN: Duration = Duration::from_millis(250);

const EVERY: Duration = Duration::from_millis(100);

/// What the window hands its answer to, once: `Ok` when the user answered, whatever they chose.
pub type Answer = Box<dyn FnOnce(Result<(), String>) + Send>;

type Show = Arc<dyn Fn(FolderRequest, Answer) + Send + Sync>;

/// How the window open in this process is asked.
static HERE: Mutex<Option<Show>> = Mutex::new(None);

static NUMBER: AtomicU64 = AtomicU64::new(1);

/// What the user is asked for: the folders to open, the paths that need them and the reason a client gave.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderRequest {
  pub folders: Vec<PathBuf>,
  #[serde(default)]
  pub paths: Vec<PathBuf>,
  pub reason: Option<String>,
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

/// The message of the chooser shown at `folder`. A reason is shown as it was given. With none, the message says that
/// `app` cannot use the first of `paths` under the folder and how many more need it.
pub fn chooser_message(app: &str, folder: &Path, paths: &[PathBuf], reason: Option<&str>) -> String {
  let shown = folder.display();
  if let Some(reason) = reason {
    return format!("{reason}. Choose {shown} to give access to it.");
  }
  let under: Vec<&PathBuf> = paths.iter().filter(|path| path.starts_with(folder)).collect();
  let Some(first) = under.first() else { return format!("Choose {shown} to give access to it.") };
  let name = folder.file_name().map_or_else(|| shown.to_string(), |name| name.to_string_lossy().into_owned());
  let until = match (under.len(), first.as_path() == folder) {
    (1, true) => "until you allow it".to_owned(),
    (1, false) => "until you allow its folder".to_owned(),
    (several, _) => format!("and {} more until you allow their folder", several - 1),
  };
  format!("{app} cannot use {} {until}. Choose {name} to give access to it.", first.display())
}

/// Shows the chooser at each folder of `request` through `pick`, which is handed its message and the folder to open
/// at. Each folder the user chooses is kept in `kept` and answered. A chooser the user closes keeps nothing. `app` is
/// the application's name, for a request that gave no reason.
pub fn choose_folders(app: &str, request: &FolderRequest, kept: &Folders, pick: impl Fn(&str, &Path) -> Option<PathBuf>) -> Result<Vec<PathBuf>, Error> {
  let mut chosen = Vec::new();
  for folder in &request.folders {
    let title = chooser_message(app, folder, &request.paths, request.reason.as_deref());
    if let Some(folder) = pick(&title, folder) {
      kept.remember(&folder)?;
      chosen.push(folder);
    }
  }
  Ok(chosen)
}

fn wait_script(request: &FolderRequest, waiting: bool, chosen: &[PathBuf], token: Option<u64>) -> String {
  let shown = |paths: &[PathBuf]| paths.iter().map(|path| path.display().to_string()).collect::<Vec<_>>();
  let wait = serde_json::json!({ "waiting": waiting, "folders": shown(&request.folders), "paths": shown(&request.paths), "reason": request.reason, "chosen": shown(chosen) });
  let wait = wait.to_string().replace('<', "\\u003c");
  let token = token.map(|token| format!(",{token}")).unwrap_or_default();
  format!("window.__sfDesktop&&window.__sfDesktop.access({wait}{token})")
}

/// The script that tells the page the window is about to show its chooser for `request`. The page calls
/// `accessNoticed` with `token` once it has had a frame to draw the wait in.
pub fn waiting_script(request: &FolderRequest, token: u64) -> String {
  wait_script(request, true, &[], Some(token))
}

/// The script that tells the page the chooser for `request` has closed and which folders were `chosen`.
pub fn answered_script(request: &FolderRequest, chosen: &[PathBuf]) -> String {
  wait_script(request, false, chosen, None)
}

/// The requests the page was told of whose chooser the window has not shown yet, each under the token the page
/// answers with. A token is taken once, so the page's answer and the window's own timer show one chooser.
#[derive(Default)]
pub(crate) struct Waiting {
  next: u64,
  held: Vec<(u64, FolderRequest, Answer)>,
}

impl Waiting {
  pub(crate) fn hold(&mut self, request: FolderRequest, answer: Answer) -> u64 {
    self.next += 1;
    self.held.push((self.next, request, answer));
    self.next
  }

  pub(crate) fn take(&mut self, token: u64) -> Option<(FolderRequest, Answer)> {
    let at = self.held.iter().position(|(held, _, _)| *held == token)?;
    let (_, request, answer) = self.held.remove(at);
    Some((request, answer))
  }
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
/// result lives: `show` is handed each request with what takes the answer, on a thread of its own. It holds the lock
/// that tells those processes a window is open.
pub fn watch_requests(dir: &Path, show: impl Fn(FolderRequest, Answer) + Send + Sync + 'static) -> Result<Watching, Error> {
  let requests = dir.join(REQUESTS_DIR);
  let failed = |what: &str, e: std::io::Error| Error(format!("desktop: {what} {}: {e}", requests.display()));
  std::fs::create_dir_all(&requests).map_err(|e| failed("cannot make", e))?;
  let lock = std::fs::File::create(requests.join(WINDOW_LOCK)).map_err(|e| failed("cannot write in", e))?;
  let since = Instant::now();
  while lock.try_lock().is_err() {
    if since.elapsed() > LOCKS_WITHIN {
      return Err(Error(format!("desktop: another window answers the requests in {}", requests.display())));
    }
    std::thread::sleep(Duration::from_millis(1));
  }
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
          let read = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<FolderRequest>(&bytes).ok());
          let _ = std::fs::remove_file(&path);
          let Some(request) = read else { continue };
          let done = path.with_extension("done");
          show(request, Box::new(move |answered| drop(write_whole(&done, answered.err().unwrap_or_default().as_bytes()))));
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

/// Whether a window answers the requests left in `requests`. The lock is taken shared, so two processes looking at once
/// do not take each other for a window.
fn window_open(requests: &Path) -> bool {
  std::fs::File::open(requests.join(WINDOW_LOCK)).is_ok_and(|lock| matches!(lock.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock)))
}

/// Asks the window of the application named `app`, open in another process, to show its chooser at the folders of
/// `request`. It waits up to two minutes for the user. `dir` is the application's data directory. `Err` says why the
/// user was not asked or did not answer. A closed application is not opened: `request_opening` does that.
pub fn request_of_window(dir: &Path, app: &str, request: &FolderRequest) -> Result<(), String> {
  request_opening(dir, app, request, Duration::ZERO, || false)
}

/// `request_of_window` for an application that may be closed. With no window open it calls `open` and waits up to
/// `within` for the window. `open` answers whether the application was launched. The user's two minutes start once the
/// window is there. `Err` says the application is not open when `open` answered `false` or no window came in time.
pub fn request_opening(dir: &Path, app: &str, request: &FolderRequest, within: Duration, open: impl FnOnce() -> bool) -> Result<(), String> {
  let requests = dir.join(REQUESTS_DIR);
  if !window_open(&requests) {
    let since = Instant::now();
    let launched = open();
    while !window_open(&requests) {
      if !launched || since.elapsed() > within {
        return Err(format!("{app} is not open. Open {app}, then call `folders_request` again."));
      }
      std::thread::sleep(EVERY);
    }
  }
  let name = format!("{}-{}", std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed));
  let (asked, done) = (requests.join(format!("{name}.json")), requests.join(format!("{name}.done")));
  let request = serde_json::to_vec(request).map_err(|e| e.to_string())?;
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
pub(crate) fn here(dir: Option<&Path>, show: impl Fn(FolderRequest, Answer) + Send + Sync + 'static) -> Option<Watching> {
  let show: Show = Arc::new(show);
  *HERE.lock() = Some(show.clone());
  dir.and_then(|dir| watch_requests(dir, move |request, answer| show(request, answer)).ok())
}

/// Asks the user to open the folders of `asked` for the application named `app` whose data directory is `dir`: through
/// the window open in this process, else through the one open in another. With none open it opens the application this
/// process was packaged in. A whole home, a volume and the root are never asked for.
pub(crate) async fn ask(dir: PathBuf, app: String, asked: snapfire_fsr_host::tools::Asked) -> Result<(), String> {
  let folders = askable(&asked.folders, crate::bridge::user_home().as_deref());
  if folders.is_empty() {
    let named: Vec<String> = asked.folders.iter().map(|folder| format!("`{}`", folder.display())).collect();
    return Err(format!(
      "The nearest folder that is there is {}, which {app} never asks for: it is a whole home folder, a volume or the disk. Name a folder inside it that is already there. The user has to make a folder that is not there yet.",
      named.join(" and ")
    ));
  }
  let request = FolderRequest { folders, paths: asked.paths, reason: asked.reason };
  let here = HERE.lock().clone();
  tokio::task::spawn_blocking(move || match here {
    Some(show) => {
      let (answered, answer) = std::sync::mpsc::channel();
      show(request, Box::new(move |result| drop(answered.send(result))));
      answer.recv_timeout(WAIT).unwrap_or_else(|_| Err(format!("The user has not answered {app}'s folder chooser in {} seconds. Call `folders` later to see what they opened.", WAIT.as_secs())))
    }
    None => request_opening(&dir, &app, &request, OPENS_WITHIN, || crate::app::open_packaged(OPENS_WITHIN)),
  })
  .await
  .unwrap_or_else(|e| Err(format!("the folder chooser could not be shown: {e}")))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_request_the_page_was_told_of_is_shown_one_chooser() {
    let mut waiting = Waiting::default();
    let first = waiting.hold(FolderRequest { folders: vec![PathBuf::from("/a")], ..FolderRequest::default() }, Box::new(|_| {}));
    let second = waiting.hold(FolderRequest { folders: vec![PathBuf::from("/b")], ..FolderRequest::default() }, Box::new(|_| {}));
    assert_ne!(first, second);
    assert_eq!(waiting.take(second).map(|(request, _)| request.folders), Some(vec![PathBuf::from("/b")]), "the page may answer in any order");
    assert!(waiting.take(second).is_none(), "the timer that fires after the page answered finds nothing to show");
    assert_eq!(waiting.take(first).map(|(request, _)| request.folders), Some(vec![PathBuf::from("/a")]));
  }
}
