//! A shell mounts a site only while the site still fits the shell contract it was built against: every store key it reads with the same type and every framework at the same version.

use std::path::{Path, PathBuf};

use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn dir(name: &str) -> PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-contract-{name}-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

const ROUTE: &str = "(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))";

fn shell(root: &Path, contract: &str) {
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  let manifest = snapfire_fsr_plan::Manifest::from_text(&format!("(plan 2)\n{ROUTE}\n")).unwrap();
  std::fs::write(root.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(root.join("app/generated/shell.json"), contract).unwrap();
  std::fs::write(root.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[sites]\nroot = \"sites\"\n[sites.billing]\nartifact = \"billing@1.0.0\"\n").unwrap();
}

fn site(root: &Path, built_against: Option<&str>) {
  let at = root.join("sites/billing/1.0.0");
  std::fs::create_dir_all(at.join("app/generated")).unwrap();
  let manifest = snapfire_fsr_plan::Manifest::from_text(&format!("(plan 2)\n{ROUTE}\n")).unwrap().namespaced("billing", "/billing", "shell#document");
  std::fs::write(at.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  if let Some(contract) = built_against {
    std::fs::write(at.join("app").join(snapfire_fsr_host::SHELL_BUILT_FILE), contract).unwrap();
  }
  std::fs::write(at.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n").unwrap();
}

fn mounted(shell_contract: &str, built_against: Option<&str>) -> Result<Host, String> {
  let root = dir("mount");
  shell(&root, shell_contract);
  site(&root, built_against);
  let config = Config::load(&root).unwrap();
  let built = snapfire_fsr_sites::mount_all(Host::from_config(config).unwrap()).map_err(|e| e.to_string()).and_then(|builder| builder.build().map_err(|e| e.to_string()));
  std::fs::remove_dir_all(&root).unwrap();
  built
}

const SHELL: &str = r#"{"version":1,"store":{"cart":"number","user":"string"},"frameworks":{"react":"19.3.1","react-dom":"19.3.1"}}"#;

#[test]
fn a_site_built_against_the_shell_it_runs_in_mounts() {
  let host = mounted(SHELL, Some(SHELL)).unwrap();
  assert!(!host.report().sites[0].contract_unchecked);
}

#[test]
fn a_site_built_against_an_older_shell_whose_keys_it_reads_are_unchanged_mounts() {
  let older = r#"{"version":1,"store":{"cart":"number"},"frameworks":{"react":"19.3.1","react-dom":"19.3.1"}}"#;
  mounted(SHELL, Some(older)).unwrap();
}

#[test]
fn a_site_built_against_another_framework_version_is_refused_by_name() {
  let other = r#"{"version":1,"store":{"cart":"number"},"frameworks":{"react":"19.2.0","react-dom":"19.2.0"}}"#;
  let why = mounted(SHELL, Some(other)).err().unwrap_or_default();
  assert!(why.contains("billing") && why.contains("react") && why.contains("19.2.0") && why.contains("19.3.1"), "{why}");
}

#[test]
fn a_site_reading_a_store_key_the_shell_retyped_or_dropped_is_refused_by_name() {
  let retyped = r#"{"version":1,"store":{"cart":"string"},"frameworks":{"react":"19.3.1","react-dom":"19.3.1"}}"#;
  let why = mounted(SHELL, Some(retyped)).err().unwrap_or_default();
  assert!(why.contains("`cart`") && why.contains("string") && why.contains("number"), "{why}");
  let dropped = r#"{"version":1,"store":{"basket":"number"},"frameworks":{"react":"19.3.1","react-dom":"19.3.1"}}"#;
  let why = mounted(SHELL, Some(dropped)).err().unwrap_or_default();
  assert!(why.contains("`basket`"), "{why}");
}

#[test]
fn a_site_built_by_an_fsr_that_recorded_no_contract_mounts_and_says_so() {
  let host = mounted(SHELL, None).unwrap();
  assert!(host.report().sites[0].contract_unchecked);
  assert!(host.report().brief().to_string().contains("billing"), "{}", host.report().brief());
}
