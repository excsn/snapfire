//! `Desktop`: the window an application's own `main` opens over its host.

use snapfire_fsr_desktop::Desktop;
use snapfire_fsr_host::config::Config;

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn project(name: &str, desktop: &str) -> std::path::PathBuf {
  let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-desktop-app-{}-{next}", std::process::id())).join(name);
  let _ = std::fs::remove_dir_all(&root);
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::create_dir_all(root.join("app")).unwrap();
  std::fs::write(root.join("config/app.toml"), format!("[app]\ndir = \"app\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n{desktop}")).unwrap();
  root
}

#[test]
fn the_window_takes_the_configured_name_else_the_project_directorys() {
  let named = Config::load(project("storefront", "\n[desktop]\nname = \"Uploads\"\n")).unwrap();
  assert_eq!(Desktop::from_config(&named).app_name(), "Uploads");
  let unnamed = Config::load(project("storefront", "")).unwrap();
  assert_eq!(Desktop::from_config(&unnamed).app_name(), "storefront");
  assert_eq!(Desktop::from_config(&unnamed).name("Shop").app_name(), "Shop");
}

#[test]
fn a_machine_keeps_one_session_key_per_app_readable_by_its_owner_alone() {
  use std::os::unix::fs::PermissionsExt;
  let dir = project("keys", "").join("data");
  let first = snapfire_fsr_desktop::machine_session(&dir).unwrap();
  assert_eq!(first.key.len(), 64, "{}", first.key);
  assert!(first.key.chars().all(|c| c.is_ascii_hexdigit()), "{}", first.key);
  assert_eq!(std::fs::metadata(&first.file).unwrap().permissions().mode() & 0o777, 0o600);
  let again = snapfire_fsr_desktop::machine_session(&dir).unwrap();
  assert_eq!(again.key, first.key, "the key is made once");
}

#[test]
fn the_machine_session_key_replaces_a_placeholder_the_app_shipped() {
  use snapfire_fsr_host::config::{Deployment, Loader};
  let root = project("shipped", "");
  std::fs::write(root.join("config/production.toml"), "[session]\nkey = \"replace-this-with-a-generated-key\"\n").unwrap();
  let machine = snapfire_fsr_desktop::machine_session(&root.join("data")).unwrap();
  let production = Deployment::default().release_env("production".to_owned());
  let shipped = Loader::at(&root).deployment(production.clone()).config().unwrap();
  assert_eq!(shipped.session.key.as_deref(), Some("replace-this-with-a-generated-key"));
  let config = Loader::at(&root).deployment(production).extra(&machine.file).config().unwrap();
  assert_eq!(config.session.key.as_deref(), Some(machine.key.as_str()));
}
