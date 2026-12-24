//! `fsr package` refuses a configuration it cannot package before it builds or compiles anything.

#![cfg(feature = "desktop")]

use std::path::PathBuf;

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::package::{self, PackageOptions};

fn project(tag: &str, desktop: &str) -> PathBuf {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-package-first-{}-{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap();
  std::fs::write(&config, format!("{text}\n{desktop}")).unwrap();
  root
}

/// The only test in this file that sets the environment, since a test binary shares it between threads.
#[test]
fn a_missing_identifier_is_refused_before_fsr_desktop_is_built() {
  let root = project("identifier", "[desktop]\nname = \"Shop\"\n");
  let cargo = root.join("cargo");
  std::fs::write(&cargo, format!("#!/bin/sh\ntouch {}\nexit 1\n", root.join("cargo-ran").display())).unwrap();
  #[cfg(unix)]
  std::fs::set_permissions(&cargo, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
  unsafe {
    std::env::remove_var("FSR_DESKTOP");
    std::env::set_var("XDG_CACHE_HOME", root.join("cache"));
    std::env::set_var("CARGO", &cargo);
  }
  let err = package::run(&root.join("app"), PackageOptions::default()).unwrap_err().to_string();
  assert!(err.contains("[desktop] identifier"), "{err}");
  assert!(!root.join("cargo-ran").exists(), "fsr-desktop was built before the configuration was checked");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn shortcuts_below_macos_13_are_refused_before_the_intents_compile() {
  let root = project("shortcuts", "[desktop]\nidentifier = \"com.example.shop\"\nshortcuts = true\nminimum_macos = \"12.0\"\n");
  std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2021\"\n").unwrap();
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  std::fs::write(root.join("app").join(snapfire_fsr_host::tools::TOOLS_FILE), r#"{"tools":[{"name":"shop_count","module":"shop","method":"count","inputSchema":{"type":"object","properties":{}}}]}"#).unwrap();
  let err = package::run(&root.join("app"), PackageOptions::default()).unwrap_err().to_string();
  assert!(err.contains("minimum_macos") && err.contains("13.0") && !err.contains("swiftc"), "{err}");
  assert!(!root.join("dist/macos/Intents").exists(), "nothing was compiled");
  std::fs::remove_dir_all(&root).unwrap();
}
