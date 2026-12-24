//! `fsr package` end to end over an application whose crate is a small binary: the app it leaves and the binary inside it.

#![cfg(feature = "desktop")]

use std::path::{Path, PathBuf};
use std::process::Command;

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::package::{self, PackageOptions};
use snapfire_fsr_cli::{build, write, Options};

const MAIN: &str = r#"use std::ffi::{c_char, CString};

#[no_mangle]
pub extern "C" fn fsr_intent_call(_tool: *const c_char, _arguments: *const c_char) -> *mut c_char {
  CString::new("{}").unwrap().into_raw()
}

#[no_mangle]
pub extern "C" fn fsr_intent_free(text: *mut c_char) {
  if !text.is_null() {
    drop(unsafe { CString::from_raw(text) });
  }
}

fn main() {}
"#;

/// A built application named `shop` with a crate of its own and `[desktop]` holding `desktop`.
fn project(tag: &str, desktop: &str) -> PathBuf {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-package-run-{}-{tag}", std::process::id())).join("shop");
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap();
  std::fs::write(&config, format!("{text}\n[desktop]\nname = \"Shop\"\nidentifier = \"com.example.shop\"\n{desktop}")).unwrap();
  std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n").unwrap();
  std::fs::create_dir_all(root.join("src")).unwrap();
  std::fs::write(root.join("src/main.rs"), MAIN).unwrap();
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  root
}

fn remove(root: &Path) {
  std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn a_signing_identity_the_keychain_lacks_leaves_no_app() {
  let root = project("unsigned", "");
  let err = package::run(&root.join("app"), PackageOptions::default().sign(Some("fsr test identity that no keychain holds".to_owned()))).unwrap_err().to_string();
  assert!(err.contains("codesign"), "{err}");
  assert!(!root.join("dist/macos/Shop.app").exists(), "an unsigned app was left where the signed one goes");

  let packaged = package::run(&root.join("app"), PackageOptions::default()).unwrap_or_else(|e| panic!("{e}"));
  assert!(packaged.app.join("Contents/MacOS/shop").is_file(), "an ad hoc signature still packages");
  remove(&root);
}

/// Needs Xcode, as `[desktop] shortcuts` does.
#[test]
fn the_binary_is_built_for_the_apps_minimum_macos() {
  let root = project("minimum", "shortcuts = true\nminimum_macos = \"13.0\"\n");
  std::fs::write(root.join("app").join(snapfire_fsr_host::tools::TOOLS_FILE), r#"{"tools":[{"name":"shop_count","module":"shop","method":"count","inputSchema":{"type":"object","properties":{}}}]}"#).unwrap();
  let packaged = package::run(&root.join("app"), PackageOptions::default()).unwrap_or_else(|e| panic!("{e}"));
  let shown = Command::new("vtool").args(["-show-build"]).arg(packaged.app.join("Contents/MacOS/shop")).output().unwrap();
  let shown = String::from_utf8_lossy(&shown.stdout);
  let minos = shown.lines().find_map(|line| line.trim().strip_prefix("minos ")).map(str::trim);
  assert_eq!(minos, Some("13.0"), "{shown}");
  remove(&root);
}
