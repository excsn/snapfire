//! Asking the user to open folders for the app's tools: what the chooser is shown for, what it keeps and how a tools
//! process with no window reaches the one that is open.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use snapfire_fsr_desktop::{FolderRequest, Folders, askable, choose_folders, chooser_message, request_of_window, watch_requests};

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
  let request = FolderRequest { folders: vec![art.clone(), music.clone()], paths: vec![art.join("hero.png")], reason: Some("To export the hero".to_owned()) };
  let chosen = choose_folders("Shouter", &request, &kept, |title, at| {
    shown.lock().unwrap().push((title.to_owned(), at.to_path_buf()));
    (at == art).then(|| at.to_path_buf())
  })
  .unwrap();
  assert_eq!(chosen, [art.clone()], "what was chosen is answered, for the page to be told");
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
  let asked: Arc<Mutex<Vec<FolderRequest>>> = Arc::default();
  let seen = asked.clone();
  let watching = watch_requests(&dir, move |request, answer| {
    seen.lock().unwrap().push(request);
    answer(Ok(()));
  })
  .unwrap();
  let request = FolderRequest { folders: vec![PathBuf::from("/Users/ada/Art")], paths: vec![PathBuf::from("/Users/ada/Art/hero.png")], reason: Some("To export the hero".to_owned()) };
  assert_eq!(request_of_window(&dir, "Shouter", &request), Ok(()));
  assert_eq!(*asked.lock().unwrap(), [request.clone()], "the paths reach the window beside the folders");
  let left: Vec<_> = std::fs::read_dir(dir.join("folder-requests")).unwrap().flatten().map(|entry| entry.file_name()).filter(|name| name != "window.lock").collect();
  assert!(left.is_empty(), "an answered request leaves nothing behind: {left:?}");

  drop(watching);
  assert_eq!(request_of_window(&dir, "Shouter", &request), Err("Shouter is not open. Open Shouter, then call `folders_request` again.".to_owned()), "a closed window is not waited for");
  std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_the_window_could_not_do_reaches_the_tools_process_as_its_reason() {
  let dir = scratch("failed");
  let _watching = watch_requests(&dir, |_, answer| answer(Err("the folders the user chose could not be kept".to_owned()))).unwrap();
  let request = FolderRequest { folders: vec![PathBuf::from("/Users/ada/Art")], ..FolderRequest::default() };
  assert_eq!(request_of_window(&dir, "Shouter", &request), Err("the folders the user chose could not be kept".to_owned()));
  std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_chooser_nobody_gave_a_reason_for_says_which_application_cannot_use_which_path() {
  let dist = Path::new("/Users/ada/projects/sprix/dist");
  let one = [dist.join("Untitled 1.png")];
  assert_eq!(
    chooser_message("Sprix FSR", dist, &one, None),
    "Sprix FSR cannot use /Users/ada/projects/sprix/dist/Untitled 1.png until you allow its folder. Choose dist to give access to it.",
    "the wording fits a file that is read and one that is written",
  );
  let several = [dist.join("walk.png"), PathBuf::from("/Users/ada/Art/hero.png"), dist.join("frames/run.png"), dist.join("idle.png")];
  assert_eq!(
    chooser_message("Sprix FSR", dist, &several, None),
    "Sprix FSR cannot use /Users/ada/projects/sprix/dist/walk.png and 2 more until you allow their folder. Choose dist to give access to it.",
    "only the paths under the folder are counted",
  );
  assert_eq!(chooser_message("Sprix FSR", dist, &[dist.to_path_buf()], None), "Sprix FSR cannot use /Users/ada/projects/sprix/dist until you allow it. Choose dist to give access to it.", "a path that is the folder");
  assert_eq!(chooser_message("Sprix FSR", dist, &[], None), "Choose /Users/ada/projects/sprix/dist to give access to it.", "an asker that named no path");
  assert_eq!(chooser_message("Sprix FSR", dist, &one, Some("To export the hero")), "To export the hero. Choose /Users/ada/projects/sprix/dist to give access to it.", "a reason is shown as it was given");
}

#[test]
fn the_chooser_shows_that_message_at_each_folder() {
  let dir = scratch("message");
  let art = dir.join("Art");
  std::fs::create_dir_all(&art).unwrap();
  std::fs::create_dir_all(dir.join("data")).unwrap();
  let kept = Folders::at(&dir.join("data"));
  let request = FolderRequest { folders: vec![art.clone()], paths: vec![art.join("hero.png")], reason: None };
  let shown: Mutex<Vec<String>> = Mutex::new(Vec::new());
  choose_folders("Shouter", &request, &kept, |title, _| {
    shown.lock().unwrap().push(title.to_owned());
    None
  })
  .unwrap();
  assert_eq!(*shown.lock().unwrap(), [format!("Shouter cannot use {} until you allow its folder. Choose Art to give access to it.", art.join("hero.png").display())]);
  std::fs::remove_dir_all(dir).unwrap();
}
