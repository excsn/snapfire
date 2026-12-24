//! `fsr secrets`: a group key and values sealed to it, which a host holding the key reads.

use std::path::PathBuf;

use snapfire_fsr_cli::secrets;

fn root(tag: &str) -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-secrets-{}-{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

#[test]
fn keygen_writes_the_opening_key_private_and_the_sealing_key_beside_it() {
  let dir = root("keygen");
  let made = secrets::keygen(&dir.join("group.key")).unwrap();
  let key = std::fs::read_to_string(dir.join("group.key")).unwrap();
  assert!(key.starts_with("x25519-mlkem768-secret:"), "{key}");
  assert!(std::fs::read_to_string(dir.join("group.key.pub")).unwrap().starts_with("x25519-mlkem768:"));
  assert_eq!(made.public, dir.join("group.key.pub"));
  assert!(made.fingerprint.starts_with("sha256:"));
  #[cfg(unix)]
  assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.join("group.key")).unwrap().permissions()) & 0o777, 0o600);
  let again = secrets::keygen(&dir.join("group.key")).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(again.contains("exists"), "{again}");
}

#[test]
fn a_sealed_value_written_into_a_configuration_opens_with_the_group_key() {
  let dir = root("seal");
  secrets::keygen(&dir.join("group.key")).unwrap();
  let toml = secrets::seal(&dir.join("group.key.pub"), "group", "session.key", b"from-the-group").unwrap();
  assert!(toml.starts_with("[session]\nkey = { \".c5encval\" = [\"x25519_mlkem768\", \"group\", \""), "{toml}");
  let app = dir.join("app");
  std::fs::create_dir_all(app.join("config/private_keys")).unwrap();
  std::fs::create_dir_all(app.join("app")).unwrap();
  std::fs::write(app.join("config/fsr.common.toml"), format!("[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n{toml}")).unwrap();
  std::fs::copy(dir.join("group.key"), app.join("config/private_keys/group.txt")).unwrap();
  let config = snapfire_fsr_host::config::Config::load(&app).unwrap();
  assert_eq!(config.session.key.as_ref().map(snapfire_fsr_host::config::Secret::expose), Some("from-the-group"));
}

#[test]
fn a_sealed_value_without_its_key_names_the_key_it_could_not_open() {
  let dir = root("unopened");
  secrets::keygen(&dir.join("group.key")).unwrap();
  let toml = secrets::seal(&dir.join("group.key.pub"), "group", "session.key", b"from-the-group").unwrap();
  let app = dir.join("app");
  std::fs::create_dir_all(app.join("app")).unwrap();
  std::fs::create_dir_all(app.join("config")).unwrap();
  std::fs::write(app.join("config/fsr.common.toml"), format!("[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n{toml}")).unwrap();
  let why = snapfire_fsr_host::config::Config::load(&app).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("`session.key` does not decrypt: it is sealed for the key `group`") && why.contains("C5_SECRETKEY_GROUP") && why.contains("config/private_keys/group.txt"), "{why}");
}

#[test]
fn a_path_with_no_table_or_a_public_key_that_is_not_one_is_refused() {
  let dir = root("refused");
  secrets::keygen(&dir.join("group.key")).unwrap();
  let why = secrets::seal(&dir.join("group.key.pub"), "group", "key", b"v").err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("table"), "{why}");
  let why = secrets::seal(&dir.join("group.key"), "group", "session.key", b"v").err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("sealing key"), "{why}");
}

#[test]
fn sealing_into_a_file_replaces_the_key_under_its_table_and_keeps_the_rest() {
  let dir = root("into");
  secrets::keygen(&dir.join("group.key")).unwrap();
  let file = dir.join("fsr.production.toml");
  std::fs::write(&file, "[server]\ndev = false\n\n[session]\nsecure = true\nkey = \"placeholder\"\n").unwrap();
  secrets::seal_into(&dir.join("group.key.pub"), "group", "session.key", b"v", &file).unwrap();
  let text = std::fs::read_to_string(&file).unwrap();
  assert!(text.starts_with("[server]\ndev = false\n\n[session]\nsecure = true\nkey = { \".c5encval\" = [\"x25519_mlkem768\", \"group\", \""), "{text}");
  assert!(!text.contains("placeholder"), "{text}");
  secrets::seal_into(&dir.join("group.key.pub"), "group", "secrets.cms.value", b"w", &file).unwrap();
  let table: toml::Table = std::fs::read_to_string(&file).unwrap().parse().unwrap();
  assert!(table["secrets"]["cms"]["value"][".c5encval"].is_array(), "{table:?}");
}

#[test]
fn a_project_holding_a_sealed_value_builds_and_packs_where_the_key_is_not() {
  let dir = root("build");
  secrets::keygen(&dir.join("group.key")).unwrap();
  let shell = dir.join("portal");
  snapfire_fsr_cli::new::create(&shell, snapfire_fsr_cli::new::NewOptions::default().fetch(false).shell(true)).unwrap();
  secrets::seal_into(&dir.join("group.key.pub"), "group", "session.key", b"sealed", &shell.join("config/fsr.common.toml")).unwrap();
  snapfire_fsr_cli::build(&shell.join("app"), &snapfire_fsr_cli::Options::beside(&shell.join("app"))).unwrap_or_else(|e| panic!("{e}"));
  let packed = snapfire_fsr_cli::sites::pack(&shell, "1.0.0", Some(&dir)).unwrap_or_else(|e| panic!("{e}"));
  assert!(packed.out.is_file());
}
