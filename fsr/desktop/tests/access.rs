//! Asking for a list of paths: which of them the process cannot read, and the folder to ask the user for so it can.

use std::path::{Path, PathBuf};

use snapfire_fsr_desktop::{Folders, Method, PathAccess, bridge_call, folders_to_ask, path_access, path_in, path_with_access, reached, sort_paths};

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


/// A folder this process cannot read with a file in it, a folder it can read and somewhere to keep what is chosen.
fn shut_and_open(tag: &str) -> (PathBuf, PathBuf, PathBuf, Folders) {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-desktop-path-access-{tag}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  let (shut, open, data) = (dir.join("dist"), dir.join("Exports"), dir.join("data"));
  for folder in [&shut, &open, &data] {
    std::fs::create_dir_all(folder).unwrap();
  }
  (dir, shut, open, Folders::at(&data))
}

fn lock(folder: &Path, shut: bool) {
  use std::os::unix::fs::PermissionsExt;
  std::fs::set_permissions(folder, std::fs::Permissions::from_mode(if shut { 0o000 } else { 0o755 })).unwrap();
}

#[test]
fn a_path_the_process_reaches_is_answered_as_it_is_with_nothing_asked() {
  let (dir, _, open, kept) = shut_and_open("reached");
  let path = open.join("made/later.png");
  assert_eq!(path_access(&path, None), PathAccess { usable: true, folder: None }, "a path not written yet under a folder that is reached");
  let answered = path_with_access("Shouter", &path, None, None, &kept, |_, _| panic!("nothing is asked for a path the process can use"));
  assert_eq!(answered, Ok(Some(path)));
  assert!(kept.paths().is_empty());
  std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_folder_the_person_chooses_decides_the_path_to_use() {
  let (dir, shut, open, kept) = shut_and_open("chosen");
  let path = shut.join("Untitled 1.png");
  lock(&shut, true);
  assert_eq!(path_access(&path, None), PathAccess { usable: false, folder: Some(shut.clone()) }, "the check asks nothing and names the folder that would be asked for");

  let shown = std::cell::RefCell::new(Vec::new());
  let closed = path_with_access("Shouter", &path, None, None, &kept, |message, at| {
    shown.borrow_mut().push((message.to_owned(), at.to_path_buf()));
    None
  });
  assert_eq!(closed, Ok(None), "a chooser the person closed answers no path");
  assert_eq!(*shown.borrow(), [(format!("Shouter cannot use {} until you allow its folder. Choose dist to give access to it.", path.display()), shut.clone())]);
  assert!(kept.paths().is_empty());

  let elsewhere = path_with_access("Shouter", &path, Some("To export the hero"), None, &kept, |message, _| {
    assert_eq!(message, format!("To export the hero. Choose {} to give access to it.", shut.display()));
    Some(open.clone())
  });
  assert_eq!(elsewhere, Ok(Some(open.join("Untitled 1.png"))), "another folder takes the same file name");
  assert_eq!(kept.paths(), [open.clone()], "the folder chosen is kept");

  let its_own = path_with_access("Shouter", &path, None, None, &kept, |_, at| {
    lock(&shut, false);
    Some(at.to_path_buf())
  });
  assert_eq!(its_own, Ok(Some(path.clone())), "its own folder leaves the path as it was typed");
  lock(&shut, true);
  let above = path_with_access("Shouter", &path, None, None, &kept, |_, _| Some(dir.clone()));
  lock(&shut, false);
  assert_eq!(above, Ok(Some(path)), "so does a folder above it");
  std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_path_directly_in_a_home_a_volume_or_the_root_is_refused_with_the_reason() {
  let (dir, home, _, kept) = shut_and_open("home");
  let path = home.join("hero.png");
  lock(&home, true);
  assert_eq!(path_access(&path, Some(&home)), PathAccess { usable: false, folder: None }, "no folder would be asked for");
  let refused = path_with_access("Shouter", &path, None, Some(&home), &kept, |_, _| panic!("a whole home folder is never asked for"));
  lock(&home, false);
  assert_eq!(refused, Err(format!("Shouter cannot use `{}`: `{}` is a whole home folder, a volume or the disk, which Shouter never asks for. Choose a path in a folder inside it.", path.display(), home.display())));
  std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_same_file_name_goes_inside_another_folder() {
  assert_eq!(path_in(Path::new("/Users/ada/sprix/dist/hero.png"), Path::new("/Users/ada/Exports")), PathBuf::from("/Users/ada/Exports/hero.png"));
  assert_eq!(path_in(Path::new("/Users/ada/sprix/dist/hero.png"), Path::new("/Users/ada/sprix")), PathBuf::from("/Users/ada/sprix/dist/hero.png"));
  assert_eq!(path_in(Path::new("/Users/ada/sprix/dist"), Path::new("/Users/ada/Exports")), PathBuf::from("/Users/ada/Exports/dist"), "a folder is carried by its name too");
}

#[test]
fn a_page_s_two_calls_reach_the_window_with_their_path() {
  let call = |body: &str| bridge_call(body).map(|call| call.method);
  assert_eq!(call(r#"{"id":1,"method":"pathAccess","args":{"path":"/a/b.png"}}"#), Ok(Method::PathAccess { path: "/a/b.png".to_owned() }));
  assert_eq!(
    call(r#"{"id":2,"method":"pathWithAccess","args":{"path":"/a/b.png","reason":"To export"}}"#),
    Ok(Method::PathWithAccess { path: "/a/b.png".to_owned(), reason: Some("To export".to_owned()) }),
  );
  assert_eq!(call(r#"{"id":3,"method":"pathWithAccess","args":{}}"#), Err((Some(3), "desktop.pathWithAccess needs a path".to_owned())));
  assert_eq!(call(r#"{"id":4,"method":"pathAccess","args":{}}"#), Err((Some(4), "desktop.pathAccess needs a path".to_owned())));
}
