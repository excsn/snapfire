//! Whether this process can read a path. A tool's path argument it cannot read is refused before the tool runs. In the
//! macOS App Sandbox a process reads only what the user opened in its window or what a kept bookmark restored to it.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::Value as Json;

/// What this process can do with one path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
  /// It reads the path: a folder's listing or a file's bytes.
  Reachable,
  /// The path may be there, but reading it is refused.
  Denied,
  /// Nothing is at the path.
  Absent,
}

/// Whether this process can read `path`, a file or a folder.
pub fn reach(path: &Path) -> Reach {
  let tried = match path.is_dir() {
    true => std::fs::read_dir(path).map(drop),
    false => std::fs::File::open(path).map(drop),
  };
  match tried {
    Ok(()) => Reach::Reachable,
    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Reach::Absent,
    Err(_) => Reach::Denied,
  }
}

/// The folder to ask the user to open when this process cannot reach `path`. A path not written yet is reached through
/// the nearest folder above it that is there. `None` when it is reached.
fn refused_at(path: &Path) -> Option<PathBuf> {
  let mut at = path;
  loop {
    match reach(at) {
      Reach::Reachable => return None,
      Reach::Denied if at.is_dir() => return Some(at.to_path_buf()),
      Reach::Denied => return Some(at.parent().unwrap_or(at).to_path_buf()),
      Reach::Absent => match at.parent() {
        Some(parent) if parent != at && !parent.as_os_str().is_empty() => at = parent,
        _ => return None,
      },
    }
  }
}

static ON_DENIED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// The folder the user would be asked to open so this process can use `path`, after one `on_denied` refresh. `None` when
/// it can use the path now. A path not written yet can be used when the nearest folder above it that is there is reached.
pub fn folder_needed(path: &Path) -> Option<PathBuf> {
  refused_at(path)?;
  if let Some(refresh) = ON_DENIED.get() {
    refresh();
  }
  refused_at(path)
}

/// Runs `refresh` once before a tool's path argument is refused, then tries the path again. A desktop app restores its
/// kept folders here, so one the user opened in the window after this process started is reached. The first call wins.
pub fn on_denied(refresh: impl Fn() + Send + Sync + 'static) {
  let _ = ON_DENIED.set(Box::new(refresh));
}

/// The folders and files a process reaches beyond its own, as the `folders` tool answers them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reaches {
  pub folders: Vec<PathBuf>,
  pub files: Vec<PathBuf>,
}

static REACHES: OnceLock<Box<dyn Fn() -> Reaches + Send + Sync>> = OnceLock::new();

/// Tells the tools what this process reaches, asked each time it is needed. An application that calls this offers the
/// `folders` tool and names the folders in a refusal. A sandboxed desktop app lists the folders its entitlements open
/// and what the user kept in its window. The first call wins.
pub fn reaches(list: impl Fn() -> Reaches + Send + Sync + 'static) {
  let _ = REACHES.set(Box::new(list));
}

/// Whether the application said what it reaches.
pub(crate) fn says() -> bool {
  REACHES.get().is_some()
}

/// The user being asked to open folders. `Ok` once they answered, whatever they opened. `Err` says why they could not be asked.
pub type Asking = std::pin::Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;

/// What the user is asked: the folders to open, the paths that need them and the reason a client gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Asked {
  pub folders: Vec<PathBuf>,
  pub paths: Vec<PathBuf>,
  pub reason: Option<String>,
}

type Ask = Box<dyn Fn(Asked) -> Asking + Send + Sync>;

static ASKS: OnceLock<Ask> = OnceLock::new();

/// Tells the tools how this process asks the user to open folders: `ask` is handed the folders, the paths that need them
/// and the reason the client gave. An application that calls this offers the `folders_request` tool and its refusals
/// name it. A sandboxed desktop app shows its folder chooser at each folder. From then on a body that calls an async
/// native method with a path this process cannot reach has the user asked first, with the paths and no reason. The
/// method then runs whatever they answer. The first call wins.
pub fn asks(ask: impl Fn(Asked) -> Asking + Send + Sync + 'static) {
  if ASKS.set(Box::new(ask)).is_ok() {
    snapfire_fsr_runtime::before_paths(|paths| {
      Box::pin(async move {
        let (_, missing, folders) = sorted(&paths);
        if !missing.is_empty() {
          let _ = self::ask(Asked { folders, paths: missing, reason: None }).await;
        }
      })
    });
  }
}

/// Whether the application said how it asks the user.
pub(crate) fn can_ask() -> bool {
  ASKS.get().is_some()
}

/// `paths` sorted by whether this process can use each one after one `on_denied` refresh, with the folders to open for
/// the rest: each once and none inside another. A path not written yet can be used when the nearest folder above it is reached.
pub(crate) fn sorted(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>) {
  if let Some(refresh) = ON_DENIED.get() {
    refresh();
  }
  let (mut granted, mut missing, mut folders) = (Vec::new(), Vec::new(), Vec::new());
  for path in paths {
    match refused_at(path) {
      None => granted.push(path.clone()),
      Some(folder) => {
        missing.push(path.clone());
        if !folders.iter().any(|held: &PathBuf| folder.starts_with(held)) {
          folders.retain(|held| !held.starts_with(&folder));
          folders.push(folder);
        }
      }
    }
  }
  (granted, missing, folders)
}

/// Asks the user to open the folders of `asked`, as the application said it does.
pub(crate) async fn ask(asked: Asked) -> Result<(), String> {
  match ASKS.get() {
    Some(ask) => ask(asked).await,
    None => Err("this application cannot ask the user to open a folder".to_owned()),
  }
}

/// What the application reaches now, after one `on_denied` refresh so a folder the user just opened is listed. `None`
/// for a process that never said.
pub(crate) fn refreshed() -> Option<Reaches> {
  let list = REACHES.get()?;
  if let Some(refresh) = ON_DENIED.get() {
    refresh();
  }
  Some(list())
}

/// `paths` as a sentence lists them: `a`, `a` and `b` or `a`, `b` and `c`, each in backticks.
pub(crate) fn named(paths: &[PathBuf]) -> String {
  let quoted: Vec<String> = paths.iter().map(|path| format!("`{}`", path.display())).collect();
  match quoted.split_last() {
    Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
    _ => quoted.concat(),
  }
}

/// Every string in `arguments` that `schema` marks `"format": "path"`, through arrays and nested objects.
pub(crate) fn path_arguments(schema: &Json, arguments: &Json, out: &mut Vec<PathBuf>) {
  match arguments {
    Json::String(text) if schema.get("format").and_then(Json::as_str) == Some("path") => out.push(PathBuf::from(text)),
    Json::Array(items) => {
      if let Some(item) = schema.get("items") {
        for value in items {
          path_arguments(item, value, out);
        }
      }
    }
    Json::Object(fields) => {
      if let Some(properties) = schema.get("properties").and_then(Json::as_object) {
        for (key, value) in fields {
          if let Some(property) = properties.get(key) {
            path_arguments(property, value, out);
          }
        }
      }
    }
    _ => {}
  }
}

/// The refusal for the first of `paths` this process cannot reach, after one `on_denied` refresh. A desktop app's refusal
/// tells the user to open the folder in `app`'s window. An app that said what it reaches names those folders first, so
/// the client can work there.
pub(crate) fn refusal(paths: &[PathBuf], app: &str, window: bool) -> Option<String> {
  let refused = || paths.iter().find_map(|path| refused_at(path).map(|folder| (path, folder)));
  refused()?;
  if let Some(refresh) = ON_DENIED.get() {
    refresh();
  }
  let (path, folder) = refused()?;
  let open = REACHES.get().map(|list| list().folders).filter(|folders| window && !folders.is_empty());
  let how = match can_ask() {
    true => format!("call `{}` with it", super::FOLDERS_REQUEST_TOOL),
    false => format!("ask the user to open it in {app}'s window"),
  };
  if let Some(open) = open {
    return Some(format!("`{}` is outside the folders {app} can reach. It can reach {}. Work there. To use `{}` as well, {how}, then call the tool again.", path.display(), named(&open), folder.display()));
  }
  Some(match window {
    true if can_ask() => format!("`{}` is outside the folders {app} can reach. To use `{}`, {how}, then call the tool again.", path.display(), folder.display()),
    true => format!("`{}` is outside the folders {app} can reach. Open `{}` in {app}'s window, then call the tool again.", path.display(), folder.display()),
    false => format!("`{}` is outside the folders {app} can reach: `{}` cannot be read.", path.display(), folder.display()),
  })
}
