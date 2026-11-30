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

/// Runs `refresh` once before a tool's path argument is refused, then tries the path again. A desktop app restores its
/// kept folders here, so one the user opened in the window after this process started is reached. The first call wins.
pub fn on_denied(refresh: impl Fn() + Send + Sync + 'static) {
  let _ = ON_DENIED.set(Box::new(refresh));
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
/// tells the user to open the folder in `app`'s window.
pub(crate) fn refusal(paths: &[PathBuf], app: &str, window: bool) -> Option<String> {
  let refused = || paths.iter().find_map(|path| refused_at(path).map(|folder| (path, folder)));
  refused()?;
  if let Some(refresh) = ON_DENIED.get() {
    refresh();
  }
  let (path, folder) = refused()?;
  Some(match window {
    true => format!("`{}` is outside the folders {app} can reach. Open `{}` in {app}'s window, then call the tool again.", path.display(), folder.display()),
    false => format!("`{}` is outside the folders {app} can reach: `{}` cannot be read.", path.display(), folder.display()),
  })
}
