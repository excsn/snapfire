//! Asking the user to open folders for the app's tools: what the chooser is shown for, what it keeps and how a tools
//! process with no window reaches the one that is open.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use snapfire_fsr_desktop::{Folders, askable, choose_folders, request_of_window, watch_requests};

fn scratch(tag: &str) -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-desktop-ask-{tag}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

#[test]
fn a_whole_home_a_volume_or_the_root_is_never_asked_for() {
  let home = Path::new("/Users/ada");
  let asked = [home.to_path_buf(), home.join("Art"), PathBuf::from("/Volumes/Disk"), PathBuf::from("/Volumes/Disk/Sprites/walk"), PathBuf::from("/"), home.join("Art/hero")];
  assert_eq!(askable(&asked, Some(home)), [home.join("Art"), PathBuf::from("/Volumes/Disk/Sprites/walk")], "a folder under one already asked for is not asked for again");
}

#[test]
fn the_chooser_opens_at_each_folder_and_what_the_user_chooses_is_kept() {
  let dir = scratch("choose");
  let (art, music) = (dir.join("Art"), dir.join("Music"));
  std::fs::create_dir_all(&art).unwrap();
  std::fs::create_dir_all(&music).unwrap();
  let kept = Folders::at(&dir.join("data"));
  std::fs::create_dir_all(dir.join("data")).unwrap();
  let shown: Mutex<Vec<(String, PathBuf)>> = Mutex::new(Vec::new());
  choose_folders(&[art.clone(), music.clone()], Some("To export the hero"), &kept, |title, at| {
    shown.lock().unwrap().push((title.to_owned(), at.to_path_buf()));
    (at == art).then(|| at.to_path_buf())
  })
  .unwrap();
  assert_eq!(
    *shown.lock().unwrap(),
    [
      (format!("To export the hero. Choose {} to give access to it.", art.display()), art.clone()),
      (format!("To export the hero. Choose {} to give access to it.", music.display()), music.clone()),
    ],
  );
  assert_eq!(kept.paths(), [art], "the folder the user declined is not kept");
  std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_tools_process_with_no_window_reaches_the_open_window_s_chooser() {
  let dir = scratch("window");
  let asked: Arc<Mutex<Vec<(Vec<PathBuf>, Option<String>)>>> = Arc::default();
  let seen = asked.clone();
  let watching = watch_requests(&dir, move |folders, reason, answer| {
    seen.lock().unwrap().push((folders, reason));
    answer(Ok(()));
  })
  .unwrap();
  let folders = vec![PathBuf::from("/Users/ada/Art")];
  assert_eq!(request_of_window(&dir, "Shouter", &folders, Some("To export the hero")), Ok(()));
  assert_eq!(*asked.lock().unwrap(), [(folders.clone(), Some("To export the hero".to_owned()))]);
  let left: Vec<_> = std::fs::read_dir(dir.join("folder-requests")).unwrap().flatten().map(|entry| entry.file_name()).filter(|name| name != "window.lock").collect();
  assert!(left.is_empty(), "an answered request leaves nothing behind: {left:?}");

  drop(watching);
  assert_eq!(request_of_window(&dir, "Shouter", &folders, None), Err("Shouter is not open. Open Shouter, then call `folders_request` again.".to_owned()), "a closed window is not waited for");
  std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_the_window_could_not_do_reaches_the_tools_process_as_its_reason() {
  let dir = scratch("failed");
  let _watching = watch_requests(&dir, |_, _, answer| answer(Err("the folders the user chose could not be kept".to_owned()))).unwrap();
  assert_eq!(request_of_window(&dir, "Shouter", &[PathBuf::from("/Users/ada/Art")], None), Err("the folders the user chose could not be kept".to_owned()));
  std::fs::remove_dir_all(dir).unwrap();
}
