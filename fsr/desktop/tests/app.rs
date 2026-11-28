//! `Desktop`: the window an application's own `main` opens over its host.

use snapfire_fsr_desktop::Desktop;
use snapfire_fsr_host::config::Config;

fn project(name: &str, desktop: &str) -> std::path::PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-desktop-app-{}-{nanos}", std::process::id())).join(name);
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
