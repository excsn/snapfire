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
  std::fs::write(root.join("config/fsr.common.toml"), format!("[app]\ndir = \"app\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n{desktop}")).unwrap();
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
  std::fs::write(root.join("config/fsr.production.toml"), "[session]\nkey = \"replace-this-with-a-generated-key\"\n").unwrap();
  let machine = snapfire_fsr_desktop::machine_session(&root.join("data")).unwrap();
  let production = Deployment::default().release_env("production".to_owned());
  let shipped = Loader::at(&root).deployment(production.clone()).config().unwrap();
  assert_eq!(shipped.session.key.as_ref().map(snapfire_fsr_host::config::Secret::expose), Some("replace-this-with-a-generated-key"));
  let config = Loader::at(&root).deployment(production).extra(&machine.file).config().unwrap();
  assert_eq!(config.session.key.as_ref().map(snapfire_fsr_host::config::Secret::expose), Some(machine.key.as_str()));
}

#[test]
fn the_machine_file_keeps_an_mcp_token_beside_the_key_and_the_configuration_reads_it() {
  use snapfire_fsr_host::config::Loader;
  let root = project("tokens", "\n[tools]\nhttp = true\ntoken = \"shipped-token\"\n");
  let dir = root.join("data");
  std::fs::create_dir_all(&dir).unwrap();
  std::fs::write(dir.join("session.toml"), "[session]\nkey = \"kept-from-before\"\n").unwrap();
  let machine = snapfire_fsr_desktop::machine_session(&dir).unwrap();
  assert_eq!(machine.key, "kept-from-before", "a file written before tokens existed keeps its key");
  assert_eq!(machine.mcp_token.len(), 64, "{}", machine.mcp_token);
  assert_ne!(machine.mcp_token, machine.key);
  assert_eq!(snapfire_fsr_desktop::machine_session(&dir).unwrap().mcp_token, machine.mcp_token, "the token is made once");
  let config = Loader::at(&root).extra(&machine.file).config().unwrap();
  assert_eq!(config.tools.token.as_deref(), Some(machine.mcp_token.as_str()), "the machine's token replaces any the app shipped");
}

#[test]
fn a_window_serves_mcp_on_the_listen_address_only_when_http_is_on() {
  let on = Config::load(project("mcp-on", "\n[tools]\nhttp = true\ntoken = \"t\"\n")).unwrap();
  assert_eq!(Desktop::from_config(&on).mcp_listen(), Some("127.0.0.1:0"));
  let off = Config::load(project("mcp-off", "")).unwrap();
  assert_eq!(Desktop::from_config(&off).mcp_listen(), None);
}

#[test]
fn the_window_opens_at_the_configured_size_and_keeps_to_its_minimum() {
  use snapfire_fsr_desktop::{Length, WindowSize};
  let sized = Config::load(project("sized", "\n[desktop]\nwidth = 1300\nheight = 700\nmin_width = 1300\nmin_height = 700\n")).unwrap();
  assert_eq!(Desktop::from_config(&sized).window_size(), WindowSize { width: Length::Pixels(1300.0), height: Length::Pixels(700.0), min_width: Some(1300.0), min_height: Some(700.0), center: false, remember: true, background: None });
  let plain = Config::load(project("plain", "")).unwrap();
  assert_eq!(Desktop::from_config(&plain).window_size(), WindowSize::default());
  assert_eq!(WindowSize::default(), WindowSize { width: Length::Pixels(1280.0), height: Length::Pixels(800.0), min_width: None, min_height: None, center: false, remember: true, background: None });
}

#[test]
fn the_window_can_open_at_a_share_of_the_screen_centered_every_time() {
  use snapfire_fsr_desktop::{Length, WindowSize};
  let shared = Config::load(project("shared", "\n[desktop]\nwidth = \"90%\"\nheight = \"85%\"\ncenter = true\nremember = false\n")).unwrap();
  assert_eq!(Desktop::from_config(&shared).window_size(), WindowSize { width: Length::Percent(90.0), height: Length::Percent(85.0), min_width: None, min_height: None, center: true, remember: false, background: None });
}

#[test]
fn a_share_of_the_screen_is_a_percent_from_1_to_100() {
  for (name, width) in [("over", "\"120%\""), ("none", "\"0%\""), ("words", "\"wide\""), ("bare", "\"90\"")] {
    let refused = Config::load(project(name, &format!("\n[desktop]\nwidth = {width}\n"))).unwrap_err().to_string();
    assert!(refused.contains("width") && refused.contains("90%"), "{name}: {refused}");
  }
}

#[test]
fn the_window_takes_the_configured_background_color() {
  use snapfire_fsr_host::config::WindowColor;
  let dark = Config::load(project("dark", "\n[desktop]\nbackground = \"#16131C\"\n")).unwrap();
  assert_eq!(Desktop::from_config(&dark).window_size().background, Some(WindowColor { red: 0x16, green: 0x13, blue: 0x1c }));
  let plain = Config::load(project("uncolored", "")).unwrap();
  assert_eq!(Desktop::from_config(&plain).window_size().background, None);
}

#[test]
fn a_background_color_is_a_hash_and_six_hex_digits() {
  for (name, given) in [("word", "purple"), ("short", "#fff"), ("bare", "16131c"), ("alpha", "#16131cff"), ("letters", "#16131g")] {
    let refused = Config::load(project(name, &format!("\n[desktop]\nbackground = \"{given}\"\n"))).unwrap_err().to_string();
    assert!(refused.contains("background") && refused.contains(given) && refused.contains("#rrggbb"), "{name}: {refused}");
  }
}
