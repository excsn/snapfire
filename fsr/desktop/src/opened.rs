//! The files the system opens with the application: named at launch, chosen
//! with Open With, dropped on the Dock icon or double-clicked in Finder.

use std::ffi::OsString;
use std::path::PathBuf;

/// What the window runs in the page when files arrive, so a page listening
/// with `onOpenFiles` takes them.
pub const OPENED_SCRIPT: &str = "window.__sfDesktop&&window.__sfDesktop.opened()";

/// The files no page has taken yet, in the order they arrived.
#[derive(Debug, Clone, Default)]
pub struct Opened {
  waiting: Vec<String>,
}

impl Opened {
  /// Adds `paths`. Returns whether any arrived, which is when the page is told.
  pub fn push(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> bool {
    let before = self.waiting.len();
    self.waiting.extend(paths.into_iter().map(|path| path.display().to_string()));
    self.waiting.len() > before
  }

  /// Every waiting path, handed over once.
  pub fn take(&mut self) -> Vec<String> {
    std::mem::take(&mut self.waiting)
  }
}

/// The files a launch's arguments name, made absolute. A flag is skipped, as
/// is a path that names nothing. The `-psn_` argument an older macOS adds is
/// a flag.
pub fn launch_files(args: impl IntoIterator<Item = OsString>) -> Vec<PathBuf> {
  args.into_iter().filter(|arg| !arg.to_string_lossy().starts_with('-')).map(PathBuf::from).filter_map(|path| path.canonicalize().ok()).collect()
}
