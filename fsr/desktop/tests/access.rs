//! Asking for a list of paths: which of them the process cannot read, and the folder to ask the user for so it can.

use std::path::{Path, PathBuf};

use snapfire_fsr_desktop::{Folders, folders_to_ask, reached, sort_paths};

fn paths(list: &[&str]) -> Vec<PathBuf> {
  list.iter().map(PathBuf::from).collect()
}

#[test]
fn the_folder_to_ask_for_is_the_common_parent_of_the_paths_under_one_folder_of_home() {
  let home = Path::new("/Users/ada");
  let asked = folders_to_ask(&paths(&["/Users/ada/Art/hero/a.png", "/Users/ada/Art/hero/b.png", "/Users/ada/Art/enemy/c.png"]), Some(home));
  assert_eq!(asked, paths(&["/Users/ada/Art"]));
  let one = folders_to_ask(&paths(&["/Users/ada/Art/hero/a.png", "/Users/ada/Art/hero/b.png"]), Some(home));
  assert_eq!(one, paths(&["/Users/ada/Art/hero"]));
}

#[test]
fn paths_in_two_folders_of_home_or_on_two_volumes_are_asked_for_separately() {
  let home = Path::new("/Users/ada");
  let asked = folders_to_ask(&paths(&["/Users/ada/Art/hero/a.png", "/Users/ada/Music/theme.ogg", "/Users/ada/Art/hero/b.png"]), Some(home));
  assert_eq!(asked, paths(&["/Users/ada/Art/hero", "/Users/ada/Music"]), "in the order the paths first name them");
  let volumes = folders_to_ask(&paths(&["/Volumes/Disk/Proj/s/a.png", "/Volumes/Disk/Proj/t/b.png", "/Volumes/Other/x/c.png"]), Some(home));
  assert_eq!(volumes, paths(&["/Volumes/Disk/Proj", "/Volumes/Other/x"]));
}

#[test]
fn home_a_volume_and_the_root_are_never_asked_for() {
  let home = Path::new("/Users/ada");
  assert!(folders_to_ask(&paths(&["/Users/ada/notes.txt"]), Some(home)).is_empty(), "a file directly in home");
  assert!(folders_to_ask(&paths(&["/top.png"]), Some(home)).is_empty(), "a file directly in the root");
  assert!(folders_to_ask(&paths(&["/Volumes/Disk/top.png"]), Some(home)).is_empty(), "a file directly on a volume");
  assert_eq!(folders_to_ask(&paths(&["/opt/art/a.png", "/opt/art/b.png"]), Some(home)), paths(&["/opt/art"]));
}

#[test]
fn sorting_paths_tells_the_readable_from_the_denied_and_the_absent() {
  use std::os::unix::fs::PermissionsExt;
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-access-sort-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  let (open, shut) = (dir.join("open"), dir.join("shut"));
  std::fs::create_dir_all(&open).unwrap();
  std::fs::create_dir_all(&shut).unwrap();
  std::fs::write(open.join("a.png"), b"png").unwrap();
  std::fs::write(shut.join("b.png"), b"png").unwrap();
  std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
  let sorted = sort_paths(&[open.join("a.png"), shut.join("b.png"), open.join("gone.png"), open.clone()]);
  std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755)).unwrap();
  assert_eq!(sorted.granted, vec![open.join("a.png"), open.clone()]);
  assert_eq!(sorted.missing, vec![shut.join("b.png")]);
  assert_eq!(sorted.absent, vec![open.join("gone.png")]);
}

#[test]
fn a_sandboxed_app_reaches_the_standard_folders_it_can_read_and_what_the_user_kept() {
  use std::os::unix::fs::PermissionsExt;
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-access-reached-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  let home = dir.join("home");
  for name in ["Pictures", "Music", "Art"] {
    std::fs::create_dir_all(home.join(name)).unwrap();
  }
  std::fs::write(home.join("Art/hero.png"), b"png").unwrap();
  std::fs::set_permissions(home.join("Music"), std::fs::Permissions::from_mode(0o000)).unwrap();
  let kept = Folders::at(&dir.join("data"));
  std::fs::create_dir_all(dir.join("data")).unwrap();
  kept.remember(&home.join("Art")).unwrap();

  let reaches = reached(Some(&home), &kept);
  std::fs::set_permissions(home.join("Music"), std::fs::Permissions::from_mode(0o755)).unwrap();
  assert_eq!(reaches.folders, [home.join("Pictures"), home.join("Art")], "Downloads and Movies are absent and Music cannot be read");
  assert!(reaches.files.is_empty());

  assert_eq!(reached(None, &kept).folders, [home.join("Art")], "with no home only what was kept is listed");
}

