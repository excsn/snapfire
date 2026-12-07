//! `file` in a host that names its roots: a relative path is the application's and nothing outside the roots is reached. Without roots, as in a terminal program, a path is the working directory's.

use std::sync::Arc;

use snapfire_fsr_core::ext::FileRoots;
use snapfire_fsr_core::Value;
use snapfire_fsr_ir::{Ambient, Extensions};
use snapfire_fsr_test_internal::Scratch;

fn call(ambient: &Ambient, name: &str, args: &[Value]) -> Result<Value, String> {
  Extensions::standard().call(name, ambient, args).map_err(|e| e.message)
}

fn app() -> (Scratch, Ambient) {
  let root = Scratch::new("files");
  root.write("app/content/a.md", "# A\n");
  root.write("app/secret.toml", "key = 1\n");
  let roots = FileRoots::new(root.join("app"), vec!["content".into(), "data".into()]);
  (root, Ambient::default().files(Some(Arc::new(roots))))
}

#[test]
fn a_relative_path_is_the_applications_and_a_root_is_read_and_written() {
  let (root, ambient) = app();
  assert_eq!(call(&ambient, "file.read", &[Value::str("content/a.md")]).unwrap(), Value::str("# A\n"));
  call(&ambient, "file.makeDir", &[Value::str("data/notes"), Value::Map([("recursive".to_owned(), Value::Bool(true))].into_iter().collect())]).unwrap();
  call(&ambient, "file.write", &[Value::str("data/notes/n.txt"), Value::str("hi")]).unwrap();
  assert_eq!(std::fs::read_to_string(root.join("app/data/notes/n.txt")).unwrap(), "hi");
  assert_eq!(call(&ambient, "file.list", &[Value::str("content")]).unwrap(), Value::seq(vec![Value::str("a.md")]));
  assert_eq!(call(&ambient, "file.exists", &[Value::str("content/missing.md")]).unwrap(), Value::Bool(false));
}

#[test]
fn a_path_outside_the_roots_is_refused_with_the_key_named() {
  let (root, ambient) = app();
  for path in ["secret.toml", "content/../secret.toml", "../app/secret.toml"] {
    let why = call(&ambient, "file.read", &[Value::str(path)]).unwrap_err();
    assert!(why.contains("[files] roots") && why.contains("content"), "{path}: {why}");
  }
  let absolute = root.join("app/secret.toml").to_string_lossy().into_owned();
  assert!(call(&ambient, "file.read", &[Value::str(&absolute)]).unwrap_err().contains("[files] roots"));
  assert!(call(&ambient, "file.write", &[Value::str("elsewhere.txt"), Value::str("x")]).unwrap_err().contains("[files] roots"));
  assert!(!root.join("app/elsewhere.txt").exists());
}

#[test]
fn a_link_inside_a_root_pointing_out_of_it_is_refused() {
  let (root, ambient) = app();
  std::os::unix::fs::symlink(root.join("app/secret.toml"), root.join("app/content/link.toml")).unwrap();
  assert!(call(&ambient, "file.read", &[Value::str("content/link.toml")]).unwrap_err().contains("[files] roots"));
}

#[test]
fn a_host_naming_no_roots_reads_nothing_and_says_which_key_to_set() {
  let root = Scratch::new("files-none");
  root.write("app/content/a.md", "# A\n");
  let ambient = Ambient::default().files(Some(Arc::new(FileRoots::new(root.join("app"), vec![]))));
  let why = call(&ambient, "file.read", &[Value::str("content/a.md")]).unwrap_err();
  assert!(why.contains("no `[files] roots`"), "{why}");
}

#[test]
fn a_granted_file_or_folder_is_reached_outside_the_roots_until_it_is_revoked() {
  let root = Scratch::new("granted");
  root.write("app/content/a.md", "# A\n");
  root.write("chosen/note.md", "picked\n");
  root.write("chosen/beside.md", "not picked\n");
  root.write("folder/in.md", "inside\n");
  let roots = FileRoots::new(root.join("app"), Vec::new());
  let grants = roots.grants().clone();
  let ambient = Ambient::default().files(Some(Arc::new(roots)));
  let path = |rel: &str| Value::str(root.join(rel).to_string_lossy().into_owned());
  let refused = call(&ambient, "file.read", &[path("chosen/note.md")]).unwrap_err();
  assert!(refused.contains("[files] roots"), "{refused}");

  grants.grant(&root.join("chosen/note.md"));
  assert_eq!(call(&ambient, "file.read", &[path("chosen/note.md")]).unwrap(), Value::str("picked\n"));
  assert!(call(&ambient, "file.read", &[path("chosen/beside.md")]).is_err(), "a granted file reaches nothing beside it");

  grants.grant(&root.join("folder"));
  assert_eq!(call(&ambient, "file.read", &[path("folder/in.md")]).unwrap(), Value::str("inside\n"));
  call(&ambient, "file.write", &[path("folder/new.md"), Value::str("made")]).unwrap();
  assert_eq!(std::fs::read_to_string(root.join("folder/new.md")).unwrap(), "made");
  assert!(call(&ambient, "file.read", &[path("folder/../chosen/beside.md")]).is_err(), "a granted folder reaches nothing outside it");

  grants.revoke(&root.join("folder"));
  assert!(call(&ambient, "file.read", &[path("folder/in.md")]).is_err(), "a revoked folder is refused again");
  assert_eq!(call(&ambient, "file.read", &[path("chosen/note.md")]).unwrap(), Value::str("picked\n"));
}

#[test]
fn a_listener_hears_each_new_grant_and_each_revoke_once() {
  let root = Scratch::new("heard");
  root.write("chosen/note.md", "picked\n");
  let grants = snapfire_fsr_core::ext::FileGrants::default();
  let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
  let into = heard.clone();
  grants.on_change(move |path, granted| into.lock().unwrap().push((path.file_name().unwrap().to_string_lossy().into_owned(), granted)));
  let note = root.join("chosen/note.md");
  grants.grant(&note);
  grants.grant(&note);
  grants.revoke(&note);
  grants.revoke(&note);
  assert_eq!(*heard.lock().unwrap(), [("note.md".to_owned(), true), ("note.md".to_owned(), false)]);
}

#[test]
fn a_file_is_read_as_bytes_removed_and_given_a_mode_inside_the_roots() {
  use std::os::unix::fs::PermissionsExt;
  let (root, ambient) = app();
  std::fs::write(root.join("app/content/blob.bin"), [0u8, 159, 146, 150, 255]).unwrap();
  assert_eq!(call(&ambient, "file.readBytes", &[Value::str("content/blob.bin")]).unwrap(), Value::Bytes(vec![0, 159, 146, 150, 255]), "bytes that are not UTF-8 stay as they are");
  call(&ambient, "file.chmod", &[Value::str("content/blob.bin"), Value::int(0o640)]).unwrap();
  assert_eq!(std::fs::metadata(root.join("app/content/blob.bin")).unwrap().permissions().mode() & 0o777, 0o640);
  let Value::Map(stat) = call(&ambient, "file.stat", &[Value::str("content/blob.bin")]).unwrap() else { panic!("stat is an object") };
  let mode = match stat.get("mode") {
    Some(Value::F64(mode)) => *mode as u32,
    Some(Value::Int(mode)) => *mode as u32,
    other => panic!("mode: {other:?}"),
  };
  assert_eq!(mode & 0o777, 0o640, "stat's mode carries the permissions as fs.stat's does");
  call(&ambient, "file.remove", &[Value::str("content/blob.bin")]).unwrap();
  assert!(!root.join("app/content/blob.bin").exists());
  let gone = call(&ambient, "file.remove", &[Value::str("content/blob.bin")]).unwrap_err();
  assert!(gone.contains("ENOENT") || gone.contains("no such file"), "removing what is not there fails as unlink does: {gone}");
  assert!(call(&ambient, "file.remove", &[Value::str("secret.toml")]).unwrap_err().contains("[files] roots"));
  assert!(call(&ambient, "file.chmod", &[Value::str("secret.toml"), Value::int(0o600)]).unwrap_err().contains("[files] roots"));
}

#[test]
fn a_file_is_hashed_in_chunks_to_the_digest_of_its_bytes() {
  let (root, ambient) = app();
  let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
  std::fs::write(root.join("app/content/big.bin"), &big).unwrap();
  let whole = call(&ambient, "crypto.digest", &[Value::str("sha256"), Value::str("hex"), Value::Bytes(big.clone())]).unwrap();
  assert_eq!(call(&ambient, "file.digest", &[Value::str("content/big.bin"), Value::str("sha256"), Value::str("hex")]).unwrap(), whole, "the file's digest is the digest of its bytes");
  let Value::Str(base64) = call(&ambient, "file.digest", &[Value::str("content/big.bin"), Value::str("sha256"), Value::str("base64")]).unwrap() else { panic!("a digest is text") };
  assert_eq!(base64.len(), 44);
  let refused = call(&ambient, "file.digest", &[Value::str("content/big.bin"), Value::str("whirlpool"), Value::str("hex")]).unwrap_err();
  assert!(refused.contains("whirlpool"), "{refused}");
}

#[test]
fn remove_takes_a_directory_with_recursive_and_a_missing_path_with_force() {
  let (root, ambient) = app();
  let options = |pairs: &[(&str, bool)]| Value::Map(pairs.iter().map(|(k, v)| ((*k).to_owned(), Value::Bool(*v))).collect());
  call(&ambient, "file.remove", &[Value::str("content/gone.md"), options(&[("force", true)])]).unwrap();
  assert!(call(&ambient, "file.remove", &[Value::str("content/gone.md"), options(&[("force", false)])]).unwrap_err().contains("ENOENT"));
  root.write("app/data/tree/deep/n.txt", "n");
  let whole = call(&ambient, "file.remove", &[Value::str("data/tree")]).unwrap_err();
  assert!(root.join("app/data/tree/deep/n.txt").exists(), "a directory is not removed without `recursive`: {whole}");
  call(&ambient, "file.remove", &[Value::str("data/tree"), options(&[("recursive", true)])]).unwrap();
  assert!(!root.join("app/data/tree").exists());
  call(&ambient, "file.remove", &[Value::str("data/tree"), options(&[("recursive", true), ("force", true)])]).unwrap();
  assert!(call(&ambient, "file.remove", &[Value::str("secret.toml"), options(&[("force", true)])]).unwrap_err().contains("[files] roots"));
}

#[test]
fn a_file_is_copied_and_moved_inside_the_roots() {
  let (root, ambient) = app();
  std::fs::write(root.join("app/content/blob.bin"), [0u8, 159, 255]).unwrap();
  call(&ambient, "file.makeDir", &[Value::str("data")]).unwrap();
  call(&ambient, "file.copy", &[Value::str("content/blob.bin"), Value::str("data/copy.bin")]).unwrap();
  assert_eq!(std::fs::read(root.join("app/data/copy.bin")).unwrap(), [0u8, 159, 255]);
  assert!(root.join("app/content/blob.bin").exists());
  call(&ambient, "file.move", &[Value::str("data/copy.bin"), Value::str("data/moved.bin")]).unwrap();
  assert!(!root.join("app/data/copy.bin").exists());
  assert_eq!(std::fs::read(root.join("app/data/moved.bin")).unwrap(), [0u8, 159, 255]);
  assert!(call(&ambient, "file.copy", &[Value::str("content/missing.bin"), Value::str("data/x.bin")]).unwrap_err().contains("ENOENT"));
  for member in ["file.copy", "file.move"] {
    assert!(call(&ambient, member, &[Value::str("content/a.md"), Value::str("escaped.md")]).unwrap_err().contains("[files] roots"), "{member}: the target is placed too");
    assert!(call(&ambient, member, &[Value::str("secret.toml"), Value::str("data/s.toml")]).unwrap_err().contains("[files] roots"), "{member}: the source is placed too");
  }
}

#[test]
fn real_path_follows_links_and_a_temp_dir_is_made_under_its_prefix() {
  let (root, ambient) = app();
  std::os::unix::fs::symlink(root.join("app/content/a.md"), root.join("app/content/link.md")).unwrap();
  let real = call(&ambient, "file.realPath", &[Value::str("content/link.md")]).unwrap();
  assert_eq!(real, Value::str(root.join("app/content/a.md").canonicalize().unwrap().to_string_lossy().into_owned()));
  assert!(call(&ambient, "file.realPath", &[Value::str("content/missing.md")]).unwrap_err().contains("ENOENT"));
  let (Value::Str(first), Value::Str(second)) = (call(&ambient, "file.makeTempDir", &[Value::str("content/run-")]).unwrap(), call(&ambient, "file.makeTempDir", &[Value::str("content/run-")]).unwrap()) else { panic!("a path") };
  assert_ne!(first, second);
  for made in [&first, &second] {
    assert!(made.starts_with("content/run-") && made.len() == "content/run-".len() + 6, "{made}");
    assert!(root.join("app").join(made.as_str()).is_dir(), "{made}");
  }
}

#[test]
fn which_finds_a_program_on_the_path_or_answers_null() {
  let ambient = Ambient::default();
  let Value::Str(found) = call(&ambient, "system.which", &[Value::str("sh")]).unwrap() else { panic!("sh is on the path") };
  assert!(found.ends_with("/sh") && std::path::Path::new(found.as_str()).is_file(), "{found}");
  assert_eq!(call(&ambient, "system.which", &[Value::str("no-such-program-fsr")]).unwrap(), Value::Null);
}
