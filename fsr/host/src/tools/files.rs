//! Writing a tool's files without replacing what is there: a free name numbered the way the application numbers, a
//! write that never replaces and the files a write would replace, for a tool that asks before replacing them.

use std::io::Write;
use std::path::{Path, PathBuf};

/// How a taken name is numbered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Numbering {
  /// `Jump 2.wav`, `Jump 3.wav` and on, from 2.
  Spaced,
  /// `hero-1.avif`, `hero-2.avif` and on, from 1.
  Dashed,
}

const MOST: u32 = 10_000;

fn numbered(path: &Path, numbering: Numbering, n: u32) -> PathBuf {
  let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
  let extension = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
  let name = match numbering {
    Numbering::Spaced => format!("{stem} {n}{extension}"),
    Numbering::Dashed => format!("{stem}-{n}{extension}"),
  };
  path.with_file_name(name)
}

fn candidates(path: &Path, numbering: Numbering) -> impl Iterator<Item = PathBuf> + '_ {
  let first = match numbering {
    Numbering::Spaced => 2,
    Numbering::Dashed => 1,
  };
  std::iter::once(path.to_path_buf()).chain((first..first + MOST).map(move |n| numbered(path, numbering, n)))
}

/// `path` when nothing is there, else the first numbered name that is free. A file or a folder counts as taken.
pub fn free_path(path: &Path, numbering: Numbering) -> PathBuf {
  candidates(path, numbering).find(|p| !p.exists()).unwrap_or_else(|| numbered(path, numbering, MOST))
}

/// Writes `bytes` at `path` or, when it is taken, at the first numbered name that is free, and answers where. Each
/// name is created only when nothing is there, so a file another writer makes between the check and the write is not
/// replaced. An error names the path it failed at.
pub fn write_new(path: &Path, bytes: &[u8], numbering: Numbering) -> Result<PathBuf, String> {
  for candidate in candidates(path, numbering) {
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
      Ok(mut file) => {
        file.write_all(bytes).map_err(|e| format!("{}: {e}", candidate.display()))?;
        return Ok(candidate);
      }
      Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
      Err(e) => return Err(format!("{}: {e}", candidate.display())),
    }
  }
  Err(format!("{} already holds {MOST} files named {}", path.parent().unwrap_or(path).display(), path.file_name().unwrap_or_default().to_string_lossy()))
}

/// The paths of `paths` something is already at, in their order: what a write of all of them would replace.
pub fn taken<P: AsRef<Path>>(paths: impl IntoIterator<Item = P>) -> Vec<PathBuf> {
  paths.into_iter().filter(|p| p.as_ref().exists()).map(|p| p.as_ref().to_path_buf()).collect()
}
