//! The folders and files the user chose to keep. On macOS each is a security-scoped bookmark, so an app in the App Sandbox can read
//! it again on a later launch and so can the same binary when an AI client starts it. Elsewhere the path itself is kept.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Error;

/// The file under the application's data directory the folders are kept in.
pub const FOLDERS_FILE: &str = "folders.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Kept {
  folders: Vec<Entry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
  path: String,
  /// The bookmark in hex; empty where the platform has none.
  bookmark: String,
  /// A single file rather than a folder.
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  file: bool,
}

/// The kept folders in one data directory.
#[derive(Debug, Clone)]
pub struct Folders {
  file: PathBuf,
}

impl Folders {
  pub fn at(dir: &Path) -> Self {
    Folders { file: dir.join(FOLDERS_FILE) }
  }

  /// The folders the application named `name` keeps on this machine.
  pub fn here(name: &str) -> Option<Self> {
    crate::data_dir_here(name).map(|dir| Folders::at(&dir))
  }

  fn read(&self) -> Kept {
    std::fs::read_to_string(&self.file).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
  }

  fn write(&self, kept: &Kept) -> Result<(), Error> {
    let failed = |e: std::io::Error| Error(format!("desktop: folders: {}: {e}", self.file.display()));
    if let Some(dir) = self.file.parent() {
      std::fs::create_dir_all(dir).map_err(failed)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let text = serde_json::to_string_pretty(kept).map_err(|e| Error(format!("desktop: folders: {e}")))?;
    std::io::Write::write_all(&mut options.open(&self.file).map_err(failed)?, text.as_bytes()).map_err(failed)
  }

  /// Keeps `folder`, which the user just chose, so later launches can read it. Keeping it again replaces its bookmark.
  pub fn remember(&self, folder: &Path) -> Result<(), Error> {
    if !folder.is_dir() {
      return Err(Error(format!("desktop: folders: {} is not a folder", folder.display())));
    }
    self.keep(folder, false)
  }

  /// Keeps `file`, which the user just chose or opened with the app, so later launches can read it.
  pub fn remember_file(&self, file: &Path) -> Result<(), Error> {
    if !file.is_file() {
      return Err(Error(format!("desktop: folders: {} is not a file", file.display())));
    }
    self.keep(file, true)
  }

  fn keep(&self, at: &Path, file: bool) -> Result<(), Error> {
    let bookmark = platform::bookmark(at).map_err(|why| Error(format!("desktop: folders: {}: {why}", at.display())))?;
    let path = at.display().to_string();
    let mut kept = self.read();
    kept.folders.retain(|entry| entry.path != path);
    kept.folders.push(Entry { path, bookmark: hex(&bookmark), file });
    self.write(&kept)
  }

  /// Stops keeping `folder` or a kept file; `false` when it was not kept.
  pub fn forget(&self, folder: &Path) -> Result<bool, Error> {
    let path = folder.display().to_string();
    let mut kept = self.read();
    let before = kept.folders.len();
    kept.folders.retain(|entry| entry.path != path);
    if kept.folders.len() == before {
      return Ok(false);
    }
    self.write(&kept).map(|()| true)
  }

  /// The kept folders, in the order they were chosen.
  pub fn paths(&self) -> Vec<PathBuf> {
    self.read().folders.into_iter().filter(|entry| !entry.file).map(|entry| PathBuf::from(entry.path)).collect()
  }

  /// The kept files, in the order they were chosen.
  pub fn files(&self) -> Vec<PathBuf> {
    self.read().folders.into_iter().filter(|entry| entry.file).map(|entry| PathBuf::from(entry.path)).collect()
  }

  /// Resolves every kept folder and file and opens it to this process for the rest of its life. One that no longer
  /// resolves is dropped from the file; one whose bookmark went stale, after a move or a rename, is kept again under its
  /// new path.
  pub fn restore(&self) -> Vec<PathBuf> {
    let kept = self.read();
    let mut restored = Vec::new();
    let mut entries = Vec::new();
    for entry in &kept.folders {
      let Some(bytes) = unhex(&entry.bookmark) else { continue };
      match platform::resolve(Path::new(&entry.path), &bytes) {
        Some((path, stale)) if if entry.file { path.is_file() } else { path.is_dir() } => {
          let bookmark = match stale {
            true => platform::bookmark(&path).map(|b| hex(&b)).unwrap_or_else(|_| entry.bookmark.clone()),
            false => entry.bookmark.clone(),
          };
          entries.push(Entry { path: path.display().to_string(), bookmark, file: entry.file });
          restored.push(path);
        }
        _ => {}
      }
    }
    let changed = entries.len() != kept.folders.len() || entries.iter().zip(&kept.folders).any(|(a, b)| a.path != b.path || a.bookmark != b.bookmark);
    if changed {
      let _ = self.write(&Kept { folders: entries });
    }
    restored
  }
}

fn hex(bytes: &[u8]) -> String {
  bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
  if text.len() % 2 != 0 {
    return None;
  }
  (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

#[cfg(target_os = "macos")]
mod platform {
  use std::path::{Path, PathBuf};

  use objc2::runtime::Bool;
  use objc2_foundation::{NSData, NSString, NSURL, NSURLBookmarkCreationOptions, NSURLBookmarkResolutionOptions};

  pub(super) fn bookmark(at: &Path) -> Result<Vec<u8>, String> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&at.display().to_string()));
    url
      .bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(NSURLBookmarkCreationOptions::WithSecurityScope, None, None)
      .map(|data| data.to_vec())
      .map_err(|e| e.localizedDescription().to_string())
  }

  /// The folder or file `data` points at now and whether the bookmark is stale, with access started. `None` when it does not resolve.
  pub(super) fn resolve(_kept: &Path, data: &[u8]) -> Option<(PathBuf, bool)> {
    let data = NSData::with_bytes(data);
    let mut stale = Bool::NO;
    // SAFETY: `stale` is a valid pointer for the call.
    let url = unsafe { NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(&data, NSURLBookmarkResolutionOptions::WithSecurityScope, None, &mut stale) }.ok()?;
    // SAFETY: a file URL from a resolved bookmark. Access lasts the process, so it is never stopped.
    unsafe { url.startAccessingSecurityScopedResource() };
    let path = url.path()?.to_string();
    Some((PathBuf::from(path), stale.as_bool()))
  }
}

#[cfg(not(target_os = "macos"))]
mod platform {
  use std::path::{Path, PathBuf};

  pub(super) fn bookmark(_at: &Path) -> Result<Vec<u8>, String> {
    Ok(Vec::new())
  }

  pub(super) fn resolve(kept: &Path, _data: &[u8]) -> Option<(PathBuf, bool)> {
    Some((kept.to_path_buf(), false))
  }
}
