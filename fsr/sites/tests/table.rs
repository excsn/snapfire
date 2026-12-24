//! The deploy table lives apart from the shell's configuration, so moving a site to another version reads the table and the artifacts and nothing of the shell.

use std::path::{Path, PathBuf};

use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

fn dir(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-table-{name}-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

fn route(pattern: &str) -> String {
  let module = pattern.trim_matches('/').replace('/', "-");
  let module = if module.is_empty() { "index".to_owned() } else { module };
  format!("(route {pattern} (node 0 shell#document (slot content (node 1 routes/{module}/page.tsx#default))))")
}

fn shell(root: &Path, routes: &str, row: &str) {
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  let manifest = snapfire_fsr_plan::Manifest::from_text(&format!("(plan 2)\n{routes}\n")).unwrap();
  std::fs::write(root.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(root.join("fsr.common.toml"), format!("[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[sites]\nroot = \"sites\"\ntable = \"deploy.toml\"\n[sites.billing]\nartifact = \"{row}\"\n")).unwrap();
}

fn site(at: &Path, routes: &str) {
  std::fs::create_dir_all(at.join("app/generated")).unwrap();
  let manifest = snapfire_fsr_plan::Manifest::from_text(&format!("(plan 2)\n{routes}\n")).unwrap().namespaced("billing", "/billing", "shell#document");
  std::fs::write(at.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(at.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n").unwrap();
}

fn table(root: &Path, version: &str) {
  std::fs::write(root.join("deploy.toml"), format!("[billing]\nversion = \"{version}\"\n")).unwrap();
}

fn host(root: &Path) -> Host {
  let config = Config::load(root).unwrap();
  snapfire_fsr_sites::mountable(snapfire_fsr_sites::mount_all(Host::from_config(config).unwrap()).unwrap()).build().unwrap()
}

fn patterns(host: &Host) -> Vec<String> {
  host.report().app.routes.iter().map(|r| r.0.clone()).collect()
}

#[tokio::test]
async fn moving_a_site_in_the_table_reloads_it_and_leaves_the_shell_as_it_booted() {
  let root = dir("moved");
  shell(&root, &route("/"), "billing");
  site(&root.join("sites/billing/1.0.0"), &route("/"));
  table(&root, "1.0.0");
  let host = host(&root);
  let config = Config::load(&root).unwrap();
  assert_eq!(host.report().sites[0].version, "1.0.0");

  site(&root.join("sites/billing/1.1.0"), &format!("{}\n{}", route("/"), route("/invoices")));
  let edited = snapfire_fsr_plan::Manifest::from_text(&format!("(plan 2)\n{}\n{}\n", route("/"), route("/shell-edit"))).unwrap();
  std::fs::write(root.join("app/generated/plan.sexp"), edited.to_sexpr()).unwrap();
  table(&root, "1.1.0");

  snapfire_fsr_sites::reload(&host, &config).await.unwrap_or_else(|e| panic!("{e}"));
  let after = patterns(&host);
  assert_eq!(host.report().sites[0].version, "1.1.0");
  assert!(after.contains(&"/billing/invoices".to_owned()), "{after:?}");
  assert!(!after.contains(&"/shell-edit".to_owned()), "the shell's files were read: {after:?}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_version_pinned_in_the_row_wins_over_the_table() {
  let root = dir("pinned");
  shell(&root, &route("/"), "billing@1.0.0");
  site(&root.join("sites/billing/1.0.0"), &route("/"));
  site(&root.join("sites/billing/1.1.0"), &route("/"));
  table(&root, "1.1.0");
  assert_eq!(host(&root).report().sites[0].version, "1.0.0");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_bare_row_the_table_does_not_name_is_refused() {
  let root = dir("missing");
  shell(&root, &route("/"), "billing");
  site(&root.join("sites/billing/1.0.0"), &route("/"));
  std::fs::write(root.join("deploy.toml"), "[other]\nversion = \"1.0.0\"\n").unwrap();
  let config = Config::load(&root).unwrap();
  let why = snapfire_fsr_sites::mount_all(Host::from_config(config).unwrap()).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("billing") && why.contains("deploy.toml"), "{why}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn a_table_moved_right_after_the_watch_starts_is_still_taken() {
  let root = dir("early");
  shell(&root, &route("/"), "billing");
  site(&root.join("sites/billing/1.0.0"), &route("/"));
  table(&root, "1.0.0");
  let host = std::sync::Arc::new(host(&root));
  snapfire_fsr_sites::watch(host.clone(), root.clone(), Some(std::time::Duration::from_millis(50)));
  site(&root.join("sites/billing/1.1.0"), &format!("{}\n{}", route("/"), route("/invoices")));
  table(&root, "1.1.0");
  let mut took = false;
  for _ in 0..60 {
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    if host.report().sites[0].version == "1.1.0" {
      took = true;
      break;
    }
  }
  assert!(took, "{}", host.report().sites[0].version);
}
