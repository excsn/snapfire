//! What a tool writes never replaces a file unless asked: a free name numbered as the app numbers, the files a write
//! would replace, and work run off the async thread.

use std::path::PathBuf;

use snapfire_fsr_host::tools::files::{Numbering, free_path, taken, write_new};

fn folder(name: &str) -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-tools-files-{name}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

#[test]
fn a_free_path_is_the_path_itself_until_it_is_taken() {
  let dir = folder("itself");
  assert_eq!(free_path(&dir.join("Jump.wav"), Numbering::Spaced), dir.join("Jump.wav"));
  assert_eq!(free_path(&dir.join("Jump.wav"), Numbering::Dashed), dir.join("Jump.wav"));
}

#[test]
fn spaced_numbering_starts_at_two_before_the_extension() {
  let dir = folder("spaced");
  std::fs::write(dir.join("Jump.wav"), b"1").unwrap();
  std::fs::write(dir.join("Jump 2.wav"), b"2").unwrap();
  assert_eq!(free_path(&dir.join("Jump.wav"), Numbering::Spaced), dir.join("Jump 3.wav"));
  std::fs::create_dir(dir.join("Pymizer export")).unwrap();
  assert_eq!(free_path(&dir.join("Pymizer export"), Numbering::Spaced), dir.join("Pymizer export 2"), "a name with no extension");
}

#[test]
fn dashed_numbering_starts_at_one_before_the_extension() {
  let dir = folder("dashed");
  std::fs::write(dir.join("hero.avif"), b"1").unwrap();
  assert_eq!(free_path(&dir.join("hero.avif"), Numbering::Dashed), dir.join("hero-1.avif"));
  std::fs::write(dir.join("hero-1.avif"), b"2").unwrap();
  assert_eq!(free_path(&dir.join("hero.avif"), Numbering::Dashed), dir.join("hero-2.avif"));
}

#[test]
fn write_new_writes_under_a_free_name_and_leaves_the_taken_file_alone() {
  let dir = folder("write");
  let first = write_new(&dir.join("hero.avif"), b"first", Numbering::Dashed).unwrap();
  assert_eq!(first, dir.join("hero.avif"));
  let second = write_new(&dir.join("hero.avif"), b"second", Numbering::Dashed).unwrap();
  assert_eq!(second, dir.join("hero-1.avif"));
  assert_eq!(std::fs::read(&first).unwrap(), b"first", "the taken file is not replaced");
  assert_eq!(std::fs::read(&second).unwrap(), b"second");
}

#[test]
fn write_new_into_a_missing_folder_is_an_error_naming_the_path() {
  let dir = folder("missing");
  let err = write_new(&dir.join("nowhere/hero.avif"), b"x", Numbering::Spaced).unwrap_err();
  assert!(err.contains("nowhere"), "{err}");
}

#[test]
fn taken_names_the_paths_already_there_in_order() {
  let dir = folder("taken");
  std::fs::write(dir.join("sheet.png"), b"1").unwrap();
  std::fs::write(dir.join("sheet.json"), b"1").unwrap();
  let paths = [dir.join("sheet.json"), dir.join("other.png"), dir.join("sheet.png")];
  assert_eq!(taken(&paths), vec![dir.join("sheet.json"), dir.join("sheet.png")]);
  assert!(taken(&[dir.join("free.png")]).is_empty());
}

#[tokio::test]
async fn blocking_answers_the_work_and_a_panic_as_an_error() {
  assert_eq!(snapfire_fsr_host::tools::blocking(|| 2 + 2).await, Ok(4));
  let failed = snapfire_fsr_host::tools::blocking(|| -> u32 { panic!("the encoder fell over") }).await.unwrap_err();
  assert!(failed.contains("panic"), "{failed}");
}
