//! `Folders`: the folders the user chose to keep, as bookmarks a later launch, or the binary an AI client starts, resolves.

use std::path::PathBuf;

use snapfire_fsr_desktop::Folders;

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
  let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-folders-{name}-{}-{next}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  dir.canonicalize().unwrap()
}

#[test]
fn a_remembered_folder_is_restored_by_a_later_launch_and_forgotten_on_request() {
  let data = scratch("data");
  let photos = scratch("photos");
  let folders = Folders::at(&data);
  folders.remember(&photos).unwrap();
  folders.remember(&photos).unwrap();
  assert_eq!(folders.paths(), vec![photos.clone()], "a folder is kept once");

  let later = Folders::at(&data);
  assert_eq!(later.restore(), vec![photos.clone()], "a new process resolves what the last one kept");

  assert!(later.forget(&photos).unwrap());
  assert!(!later.forget(&photos).unwrap(), "forgetting twice finds nothing the second time");
  assert!(Folders::at(&data).paths().is_empty());
}

#[test]
fn the_kept_file_is_readable_by_its_owner_alone() {
  use std::os::unix::fs::PermissionsExt;
  let data = scratch("mode");
  Folders::at(&data).remember(&scratch("kept")).unwrap();
  assert_eq!(std::fs::metadata(data.join(snapfire_fsr_desktop::FOLDERS_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_folder_that_is_gone_is_dropped_when_the_others_are_restored() {
  let data = scratch("gone");
  let (kept, removed) = (scratch("stays"), scratch("goes"));
  let folders = Folders::at(&data);
  folders.remember(&kept).unwrap();
  folders.remember(&removed).unwrap();
  std::fs::remove_dir_all(&removed).unwrap();
  assert_eq!(Folders::at(&data).restore(), vec![kept.clone()]);
  assert_eq!(Folders::at(&data).paths(), vec![kept], "the dropped one is not tried again");
}

#[test]
fn only_a_folder_is_remembered() {
  let data = scratch("file");
  let file = scratch("holder").join("photo.png");
  std::fs::write(&file, b"png").unwrap();
  let err = Folders::at(&data).remember(&file).unwrap_err().to_string();
  assert!(err.contains("not a folder"), "{err}");
}

#[test]
fn a_remembered_file_is_restored_by_a_later_launch_and_listed_apart_from_the_folders() {
  let data = scratch("files");
  let project = scratch("project").join("hero.ftpp");
  std::fs::write(&project, b"{}").unwrap();
  let photos = scratch("photos-beside");
  let folders = Folders::at(&data);
  folders.remember(&photos).unwrap();
  folders.remember_file(&project).unwrap();
  folders.remember_file(&project).unwrap();
  assert_eq!(folders.paths(), vec![photos.clone()], "a kept file is not a folder");
  assert_eq!(folders.files(), vec![project.clone()], "a file is kept once");

  let later = Folders::at(&data);
  assert_eq!(later.restore(), vec![photos, project.clone()], "a new process resolves the folders and the files");
  assert!(later.forget(&project).unwrap());
  assert!(Folders::at(&data).files().is_empty());
}

#[test]
fn a_file_that_is_gone_is_dropped_when_the_others_are_restored() {
  let data = scratch("file-gone");
  let holder = scratch("file-holder");
  let (kept, removed) = (holder.join("kept.ftpp"), holder.join("removed.ftpp"));
  std::fs::write(&kept, b"{}").unwrap();
  std::fs::write(&removed, b"{}").unwrap();
  let folders = Folders::at(&data);
  folders.remember_file(&kept).unwrap();
  folders.remember_file(&removed).unwrap();
  std::fs::remove_file(&removed).unwrap();
  assert_eq!(Folders::at(&data).restore(), vec![kept.clone()]);
  assert_eq!(Folders::at(&data).files(), vec![kept]);
}

#[test]
fn only_a_file_is_remembered_as_a_file() {
  let data = scratch("not-file");
  let err = Folders::at(&data).remember_file(&scratch("a-folder")).unwrap_err().to_string();
  assert!(err.contains("not a file"), "{err}");
  let missing = scratch("missing-holder").join("never-written.ftpp");
  let err = Folders::at(&data).remember_file(&missing).unwrap_err().to_string();
  assert!(err.contains("not a file"), "{err}");
}
