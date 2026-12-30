//! Asking the user to open folders for the app's tools: what the chooser is shown for, what it keeps and how a tools
//! process with no window reaches the one that is open.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use snapfire_fsr_desktop::{FolderRequest, Folders, Watching, askable, choose_folders, chooser_message, request_of_window, request_opening, watch_requests};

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

const CLOSED: &str = "Shouter is not open. Open Shouter, then call `folders_request` again.";

/// An application that is closed until it is launched. Launching it again while it runs opens no second window.
#[derive(Default)]
struct Closed {
  launched: AtomicBool,
  windows: AtomicUsize,
  asked: Mutex<Vec<PathBuf>>,
  open: Mutex<Option<Watching>>,
}

impl Closed {
  fn launch(self: &Arc<Self>, dir: &Path) -> bool {
    if self.launched.swap(true, Ordering::SeqCst) {
      return true;
    }
    let (app, dir) = (self.clone(), dir.to_path_buf());
    std::thread::spawn(move || {
      std::thread::sleep(Duration::from_millis(300));
      let seen = app.clone();
      let watching = watch_requests(&dir, move |request, answer| {
        seen.asked.lock().unwrap().extend(request.folders);
        answer(Ok(()));
      });
      *app.open.lock().unwrap() = Some(watching.unwrap());
      app.windows.fetch_add(1, Ordering::SeqCst);
    });
    true
  }
}

fn for_folder(folder: &str) -> FolderRequest {
  FolderRequest { folders: vec![PathBuf::from(folder)], ..FolderRequest::default() }
}

#[test]
fn a_closed_application_is_opened_and_its_window_is_asked() {
  let dir = scratch("opened");
  let app = Arc::new(Closed::default());
  assert_eq!(request_opening(&dir, "Shouter", &for_folder("/Users/ada/Art"), Duration::from_secs(10), || app.launch(&dir)), Ok(()));
  assert_eq!(*app.asked.lock().unwrap(), [PathBuf::from("/Users/ada/Art")]);

  let again = request_opening(&dir, "Shouter", &for_folder("/Users/ada/Music"), Duration::from_secs(10), || panic!("an open application is not opened again"));
  assert_eq!(again, Ok(()));
  std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tools_processes_asking_at_once_share_one_window_and_are_all_answered() {
  let dir = scratch("at-once");
  let app = Arc::new(Closed::default());
  let folders = ["/Users/ada/Art", "/Users/ada/Books", "/Users/ada/Music", "/Users/ada/Video"];
  let answers: Vec<_> = std::thread::scope(|scope| {
    let asking: Vec<_> = folders.map(|folder| scope.spawn(|| request_opening(&dir, "Shouter", &for_folder(folder), Duration::from_secs(10), || app.launch(&dir)))).into_iter().collect();
    asking.into_iter().map(|one| one.join().unwrap()).collect()
  });
  assert_eq!(answers, vec![Ok(()); folders.len()]);
  assert_eq!(app.windows.load(Ordering::SeqCst), 1);
  let mut asked = app.asked.lock().unwrap().clone();
  asked.sort();
  assert_eq!(asked, folders.map(PathBuf::from));
  std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_application_that_does_not_open_is_said_to_be_closed() {
  let dir = scratch("unopened");
  let tried = AtomicUsize::new(0);
  let refused = request_opening(&dir, "Shouter", &for_folder("/Users/ada/Art"), Duration::from_secs(10), || {
    tried.fetch_add(1, Ordering::SeqCst);
    false
  });
  assert_eq!(refused, Err(CLOSED.to_owned()));

  let since = Instant::now();
  let late = request_opening(&dir, "Shouter", &for_folder("/Users/ada/Art"), Duration::from_millis(400), || {
    tried.fetch_add(1, Ordering::SeqCst);
    true
  });
  assert_eq!(late, Err(CLOSED.to_owned()));
  assert!(since.elapsed() >= Duration::from_millis(400) && since.elapsed() < Duration::from_secs(5), "the wait for the window has its own limit: {:?}", since.elapsed());
  assert_eq!(tried.load(Ordering::SeqCst), 2);
  let left: Vec<_> = std::fs::read_dir(dir.join("folder-requests")).into_iter().flatten().flatten().map(|entry| entry.file_name()).filter(|name| name != "window.lock").collect();
  assert!(left.is_empty(), "no request waits for a window that opens later: {left:?}");
  std::fs::remove_dir_all(dir).unwrap();
}

/// Runs `body` while four threads look for a window under `dir` as fast as they can. `false` when one of them was still
/// waiting on a window five seconds after `body` ended.
fn while_looked_for(dir: &Path, body: impl FnOnce()) -> bool {
  let stop = Arc::new(AtomicBool::new(false));
  let (ended, all_ended) = std::sync::mpsc::channel();
  for _ in 0..4 {
    let (dir, stop, ended) = (dir.to_path_buf(), stop.clone(), ended.clone());
    std::thread::spawn(move || {
      while !stop.load(Ordering::Relaxed) {
        let _ = request_of_window(&dir, "Shouter", &for_folder("/Users/ada/Art"));
      }
      let _ = ended.send(());
    });
  }
  body();
  stop.store(true, Ordering::Relaxed);
  let by = Instant::now() + Duration::from_secs(5);
  (0..4).all(|_| all_ended.recv_timeout(by.saturating_duration_since(Instant::now())).is_ok())
}

#[test]
fn a_tools_process_looking_for_the_window_is_not_taken_for_it() {
  let dir = scratch("mistaken");
  drop(watch_requests(&dir, |_, answer| answer(Ok(()))).unwrap());
  assert!(while_looked_for(&dir, || std::thread::sleep(Duration::from_millis(500))), "a process waits on a window that is not there");
  let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_window_opens_for_requests_while_tools_processes_look_for_it() {
  let dir = scratch("contended");
  drop(watch_requests(&dir, |_, answer| answer(Ok(()))).unwrap());
  let mut refused = 0;
  for _ in 0..20 {
    let mut open = None;
    while_looked_for(&dir, || {
      std::thread::sleep(Duration::from_millis(5));
      open = watch_requests(&dir, |_, answer| answer(Ok(()))).ok();
    });
    refused += usize::from(open.is_none());
    if refused > 0 {
      break;
    }
  }
  assert_eq!(refused, 0, "a window could not take its lock");
  let _ = std::fs::remove_dir_all(dir);
}
