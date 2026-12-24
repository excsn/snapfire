//! A file with a hashed name stays served after its version is swapped out, from whichever version the cache still holds.

use std::path::{Path, PathBuf};

use bytes::Bytes;
use http::Request;
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

fn dir(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-site-earlier-{name}-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

/// A billing site at `at` whose bundle root holds `files`.
fn site(at: &Path, files: &[(&str, &str)]) {
  std::fs::create_dir_all(at.join("app/generated")).unwrap();
  std::fs::create_dir_all(at.join("app/bundle")).unwrap();
  let plan = "(plan 2)\n(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))\n";
  let manifest = snapfire_fsr_plan::Manifest::from_text(plan).unwrap().namespaced("billing", "/billing", "shell#document");
  std::fs::write(at.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(at.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n[[static]]\nroute = \"/billing/static/js/app\"\ndir = \"bundle\"\n").unwrap();
  for (name, body) in files {
    std::fs::write(at.join("app/bundle").join(name), body).unwrap();
  }
}

fn shell(root: &Path, version: &str) {
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  std::fs::write(root.join("app/generated/plan.sexp"), snapfire_fsr_plan::Manifest::from_text("(plan 2)\n(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))\n").unwrap().to_sexpr()).unwrap();
  std::fs::write(root.join("fsr.common.toml"), format!("[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[sites]\nroot = \"sites\"\n[sites.billing]\nartifact = \"billing@{version}\"\n")).unwrap();
}

async fn get(host: &Host, path: &str) -> (u16, String) {
  let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
  let status = response.status().as_u16();
  let body = http_body_util::BodyExt::collect(response.into_body()).await.map(|b| String::from_utf8_lossy(&b.to_bytes()).into_owned()).unwrap_or_default();
  (status, body)
}

#[tokio::test]
async fn a_site_s_hashed_file_from_a_version_the_cache_still_holds_is_served_after_a_deploy() {
  let root = dir("site");
  site(&root.join("sites/billing/1.0.0"), &[("main.0000aaaa.js", "one"), ("old.js", "one")]);
  site(&root.join("sites/billing/1.1.0"), &[("main.1111bbbb.js", "two")]);
  shell(&root, "1.1.0");
  let host = snapfire_fsr_sites::mount_all(Host::from_config(Config::load(&root).unwrap()).unwrap()).unwrap().build().unwrap();
  assert_eq!(get(&host, "/billing/static/js/app/main.1111bbbb.js").await, (200, "two".to_owned()));
  assert_eq!(get(&host, "/billing/static/js/app/main.0000aaaa.js").await, (200, "one".to_owned()));
  assert_eq!(get(&host, "/billing/static/js/app/old.js").await.0, 404);
  std::fs::remove_dir_all(&root).unwrap();
}
