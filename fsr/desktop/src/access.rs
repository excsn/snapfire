//! Access to a list of paths an application needs, such as the sprites a project names. It finds those this process
//! cannot read and the folders to ask the user for so it can.

use std::path::{Component, Path, PathBuf};

use snapfire_fsr_host::config::DesktopFolder;
use snapfire_fsr_host::tools::{Reach, Reaches, folder_needed, reach};

/// A list of paths sorted by what this process can do with each, every list in the order the paths were given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Access {
  pub granted: Vec<PathBuf>,
  /// Refused to this process, whether or not something is there.
  pub missing: Vec<PathBuf>,
  /// Nothing is at the path.
  pub absent: Vec<PathBuf>,
}

/// Sorts `paths` by whether this process can read each one.
pub fn sort_paths(paths: &[PathBuf]) -> Access {
  let mut access = Access::default();
  for path in paths {
    match reach(path) {
      Reach::Reachable => access.granted.push(path.clone()),
      Reach::Denied => access.missing.push(path.clone()),
      Reach::Absent => access.absent.push(path.clone()),
    }
  }
  access
}

/// The folders to ask the user for so `paths` can be read, one for the paths under each folder of `home`, of a volume or
/// of the root, in the order the paths first name them. Each is the deepest folder holding all of its paths. Home, a
/// volume and the root themselves are never asked for, so a path directly in one of them is left out.
pub fn folders_to_ask(paths: &[PathBuf], home: Option<&Path>) -> Vec<PathBuf> {
  let mut groups: Vec<(PathBuf, PathBuf)> = Vec::new();
  for path in paths {
    let Some(parent) = path.parent() else { continue };
    let Some(top) = top_folder(parent, home) else { continue };
    match groups.iter_mut().find(|(held, _)| *held == top) {
      Some((_, common)) => *common = common_ancestor(common, parent),
      None => groups.push((top, parent.to_path_buf())),
    }
  }
  groups.into_iter().map(|(_, common)| common).collect()
}

/// Whether `folder` is one the user is asked for: not a whole home, a volume or the root.
pub(crate) fn asked_for(folder: &Path, home: Option<&Path>) -> bool {
  top_folder(folder, home).is_some()
}

/// The folder directly under `home`, a volume or the root that holds `folder`; `None` when `folder` is one of those.
fn top_folder(folder: &Path, home: Option<&Path>) -> Option<PathBuf> {
  let base = match home.filter(|home| folder.starts_with(home)) {
    Some(home) => home.to_path_buf(),
    None => match folder.strip_prefix("/Volumes") {
      Ok(rest) => Path::new("/Volumes").join(rest.components().next()?.as_os_str()),
      Err(_) => PathBuf::from("/"),
    },
  };
  let next = folder.strip_prefix(&base).ok()?.components().next()?;
  matches!(next, Component::Normal(_)).then(|| base.join(next.as_os_str()))
}

fn common_ancestor(a: &Path, b: &Path) -> PathBuf {
  a.components().zip(b.components()).take_while(|(x, y)| x == y).map(|(x, _)| x.as_os_str()).collect()
}

/// What a sandboxed app reaches beyond its container, for the `folders` tool: the standard folders under `home` this
/// process can read, which are the ones `[desktop] folders` opened, then the folders and files `kept` still reaches.
pub fn reached(home: Option<&Path>, kept: &crate::Folders) -> Reaches {
  let open = |path: &PathBuf| reach(path) == Reach::Reachable;
  let standard = [DesktopFolder::Downloads, DesktopFolder::Pictures, DesktopFolder::Music, DesktopFolder::Movies];
  let mut folders: Vec<PathBuf> = home.map(|home| standard.iter().map(|folder| home.join(folder.name())).filter(open).collect()).unwrap_or_default();
  for folder in kept.paths().into_iter().filter(open) {
    if !folders.contains(&folder) {
      folders.push(folder);
    }
  }
  Reaches { folders, files: kept.files().into_iter().filter(open).collect() }
}

/// Whether this process can use one path and the folder the user would be asked for when it cannot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PathAccess {
  pub usable: bool,
  /// `None` for a usable path and for one whose folder is never asked for: a whole home, a volume or the root.
  pub folder: Option<PathBuf>,
}

/// What `path_with_access` would do for `path`, with nothing asked.
pub fn path_access(path: &Path, home: Option<&Path>) -> PathAccess {
  match folder_needed(path) {
    None => PathAccess { usable: true, folder: None },
    Some(folder) => PathAccess { usable: false, folder: asked_for(&folder, home).then_some(folder) },
  }
}

/// The path to use for `path` once the user chose the folder `chosen` for it: the path itself when the folder holds
/// it, else the same file name inside the folder.
pub fn path_in(path: &Path, chosen: &Path) -> PathBuf {
  match path.file_name() {
    Some(name) if !path.starts_with(chosen) => chosen.join(name),
    _ => path.to_path_buf(),
  }
}

/// The path to use for `path`. One this process can use is answered as it is with nothing asked. For any other, `pick`
/// is handed the chooser's message and the folder to open at. The folder it answers is kept in `kept` and decides the
/// path: see [`path_in`]. `None` when `pick` answers none. `Err` when the folder is one the user is never asked for.
pub fn path_with_access(app: &str, path: &Path, reason: Option<&str>, home: Option<&Path>, kept: &crate::Folders, pick: impl Fn(&str, &Path) -> Option<PathBuf>) -> Result<Option<PathBuf>, String> {
  let Some(folder) = folder_needed(path) else { return Ok(Some(path.to_path_buf())) };
  if !asked_for(&folder, home) {
    return Err(format!("{app} cannot use `{}`: `{}` is a whole home folder, a volume or the disk, which {app} never asks for. Choose a path in a folder inside it.", path.display(), folder.display()));
  }
  let message = crate::chooser_message(app, &folder, &[path.to_path_buf()], reason);
  let Some(chosen) = pick(&message, &folder) else { return Ok(None) };
  kept.remember(&chosen).map_err(|e| e.0)?;
  Ok(Some(path_in(path, &chosen)))
}
