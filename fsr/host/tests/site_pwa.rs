//! A site with `[pwa]` running alone serves its pages under its `[site] at`, so the manifest it serves names that path and the build report names the same id.

use std::path::{Path, PathBuf};

use bytes::Bytes;
use http::Request;
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::{Host, PwaReport};

fn dir(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-site-pwa-alone-{name}-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

fn site(root: &Path, pwa: &str) {
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  std::fs::create_dir_all(root.join("app/icons")).unwrap();
  std::fs::write(root.join("app/icons/android-chrome-192x192.png"), [0x89, 0x50, 0x4e, 0x47]).unwrap();
  let plan = "(plan 2)\n(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))\n";
  let manifest = snapfire_fsr_plan::Manifest::from_text(plan).unwrap().namespaced("billing", "/billing", "shell#document");
  std::fs::write(root.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(root.join("fsr.common.toml"), format!("[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n[pwa]\nname = \"Billing\"\n{pwa}")).unwrap();
}

async fn get(host: &Host, path: &str) -> (u16, String) {
  let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
  let status = response.status().as_u16();
  let body = http_body_util::BodyExt::collect(response.into_body()).await.map(|b| String::from_utf8_lossy(&b.to_bytes()).into_owned()).unwrap_or_default();
  (status, body)
}

#[tokio::test]
async fn a_site_running_alone_serves_a_manifest_under_its_at_and_reports_its_id() {
  for (pwa, start_url, id, derived) in [("", "/billing/", "/billing/", true), ("start_url = \"/billing/home\"\n", "/billing/home", "/billing/home", true), ("id = \"billing\"\n", "/billing/", "billing", false)] {
    let root = dir("alone");
    site(&root, pwa);
    let config = Config::load(&root).unwrap();
    let reported = PwaReport::of(&config, config.pwa.as_ref().unwrap());
    let host = Host::from_config(config).unwrap().build().unwrap();

    let (status, page) = get(&host, "/billing/").await;
    assert_eq!(status, 200, "the site's pages are served under its at: {page}");
    let (status, _) = get(&host, "/").await;
    assert_ne!(status, 200, "nothing of the site is served at the root");

    let (status, body) = get(&host, "/billing/manifest.webmanifest").await;
    assert_eq!(status, 200, "{body}");
    let manifest: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(manifest["start_url"], start_url, "{body}");
    assert_eq!(manifest["scope"], "/billing/", "{body}");
    assert_eq!(manifest["id"], id, "{body}");
    assert_eq!(reported.id, id, "the build reports the id the site serves");
    assert_eq!(reported.id_derived, derived);
    assert!(reported.problems.is_empty(), "{:?}", reported.problems);
    std::fs::remove_dir_all(&root).unwrap();
  }
}

#[test]
fn a_sites_installability_hint_names_the_id_its_manifest_falls_back_to() {
  let root = dir("hint");
  site(&root, "");
  let toml = std::fs::read_to_string(root.join("fsr.common.toml")).unwrap();
  std::fs::write(root.join("fsr.common.toml"), toml.replace("name = \"Billing\"\n", "file = \"own.webmanifest\"\n")).unwrap();
  std::fs::write(root.join("app/own.webmanifest"), r#"{"name":"Billing","icons":[{"src":"/billing/static/icons/a.svg","sizes":"any"}]}"#).unwrap();
  let config = Config::load(&root).unwrap();
  let reported = PwaReport::of(&config, config.pwa.as_ref().unwrap());
  assert_eq!(reported.id, "/billing/");
  assert_eq!(reported.problems.len(), 1, "{:?}", reported.problems);
  assert!(reported.problems[0].contains(r#"add "id": "/billing/""#), "{:?}", reported.problems);
  std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn a_site_running_alone_serves_its_manifest_and_worker_under_its_at() {
  let root = dir("routes");
  site(&root, "");
  let toml = std::fs::read_to_string(root.join("fsr.common.toml")).unwrap();
  std::fs::write(root.join("fsr.common.toml"), format!("[server]\ndev = false\n{toml}")).unwrap();
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();

  let (_, page) = get(&host, "/billing/").await;
  assert!(page.contains(r#"<link rel="manifest" href="/billing/manifest.webmanifest">"#), "{page}");
  assert!(page.contains(r#"<meta name="sf:worker" content="/billing/sw.js">"#), "{page}");
  assert!(!page.contains(r#""/manifest.webmanifest""#) && !page.contains(r#""/sw.js""#), "{page}");

  let (status, body) = get(&host, "/billing/manifest.webmanifest").await;
  assert_eq!(status, 200, "{body}");
  assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap()["scope"], "/billing/");
  let (status, worker) = get(&host, "/billing/sw.js").await;
  assert_eq!(status, 200, "{worker}");
  assert!(worker.contains(r#""/billing/manifest.webmanifest""#), "the worker warms the manifest it serves: {worker}");
  assert!(worker.contains(r#"const WORKER = "/billing/sw.js";"#) && worker.contains("url.pathname === WORKER"), "the worker leaves its own script to the network: {worker}");
  assert_ne!(get(&host, "/manifest.webmanifest").await.0, 200, "nothing of the site is served at the root");
  assert_ne!(get(&host, "/sw.js").await.0, 200, "nothing of the site is served at the root");
  std::fs::remove_dir_all(&root).unwrap();
}
