//! A mounted site with `[pwa]` is an app of its own on the shell's origin: its manifest under its prefix, its pages linking it, its identity its own and its looks the shell's where it sets none.

use std::path::{Path, PathBuf};

use bytes::Bytes;
use http::Request;
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::{Host, RenderMode};
use snapfire_fsr_runtime::SessionCell;

fn dir(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-site-pwa-{name}-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

const SHELL_PLAN: &str = "(plan 2)\n(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default (source index)))))\n(source index lowered (module routes/index/page.loader.ts) (body (ret (obj (apps (ext content installable))))))\n";

fn shell(root: &Path) {
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  std::fs::create_dir_all(root.join("app/icons")).unwrap();
  std::fs::write(root.join("app/icons/android-chrome-192x192.png"), [0x89, 0x50, 0x4e, 0x47]).unwrap();
  std::fs::write(root.join("app/generated/plan.sexp"), snapfire_fsr_plan::Manifest::from_text(SHELL_PLAN).unwrap().to_sexpr()).unwrap();
  std::fs::write(root.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[pwa]\nname = \"Portal\"\ntheme_color = \"#123456\"\n[sites]\nroot = \"sites\"\n[sites.billing]\nartifact = \"billing@1.0.0\"\n").unwrap();
}

fn site(at: &Path) {
  std::fs::create_dir_all(at.join("app/generated")).unwrap();
  let plan = "(plan 2)\n(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))\n";
  let manifest = snapfire_fsr_plan::Manifest::from_text(plan).unwrap().namespaced("billing", "/billing", "shell#document");
  std::fs::write(at.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(at.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n[pwa]\nname = \"Billing\"\nshort_name = \"Bills\"\n").unwrap();
}

fn host(root: &Path) -> Host {
  let config = Config::load(root).unwrap();
  snapfire_fsr_sites::mount_all(Host::from_config(config).unwrap()).unwrap().build().unwrap()
}

async fn get(host: &Host, path: &str) -> (u16, String) {
  let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
  let status = response.status().as_u16();
  let body = http_body_util::BodyExt::collect(response.into_body()).await.map(|b| String::from_utf8_lossy(&b.to_bytes()).into_owned()).unwrap_or_default();
  (status, body)
}

#[tokio::test]
async fn a_site_with_pwa_is_an_app_of_its_own_under_its_prefix() {
  let root = dir("own");
  shell(&root);
  site(&root.join("sites/billing/1.0.0"));
  let host = host(&root);

  let (status, body) = get(&host, "/billing/manifest.webmanifest").await;
  assert_eq!(status, 200, "{body}");
  let manifest: serde_json::Value = serde_json::from_str(&body).unwrap();
  assert_eq!(manifest["name"], "Billing");
  assert_eq!(manifest["short_name"], "Bills");
  assert_eq!(manifest["start_url"], "/billing/");
  assert_eq!(manifest["scope"], "/billing/");
  assert_eq!(manifest["id"], "/billing/");
  assert_eq!(manifest["theme_color"], "#123456", "a look the site leaves out is the shell's");
  assert_eq!(manifest["icons"][0]["src"], "/static/icons/android-chrome-192x192.png", "so are its icons");

  let (_, shell_manifest) = get(&host, "/manifest.webmanifest").await;
  let shell_manifest: serde_json::Value = serde_json::from_str(&shell_manifest).unwrap();
  assert_eq!(shell_manifest["name"], "Portal");

  let (_, page) = get(&host, "/billing/").await;
  assert!(page.contains(r#"<link rel="manifest" href="/billing/manifest.webmanifest">"#), "{page}");
  assert!(!page.contains(r#"href="/manifest.webmanifest""#), "{page}");
  let (_, home) = get(&host, "/").await;
  assert!(home.contains(r#"<link rel="manifest" href="/manifest.webmanifest">"#), "{home}");

  let data = host.render_to_string("/", RenderMode::Payload, SessionCell::default()).await.unwrap();
  assert!(data.contains("/billing/manifest.webmanifest") && data.contains("Billing"), "content.installable lists the site: {data}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn a_sites_reported_pwa_id_is_the_one_its_mounted_manifest_carries() {
  for (extra, id) in [("", "/billing/"), ("start_url = \"/billing/home\"\n", "/billing/home"), ("id = \"billing\"\n", "billing")] {
    let root = dir("reported");
    shell(&root);
    let at = root.join("sites/billing/1.0.0");
    site(&at);
    let toml = std::fs::read_to_string(at.join("fsr.common.toml")).unwrap();
    std::fs::write(at.join("fsr.common.toml"), format!("{toml}{extra}")).unwrap();
    let config = Config::load(&at).unwrap();
    let reported = snapfire_fsr_host::PwaReport::of(&config, config.pwa.as_ref().unwrap());
    let (_, body) = get(&host(&root), "/billing/manifest.webmanifest").await;
    let manifest: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(manifest["id"], id, "{body}");
    assert_eq!(reported.id, id, "the site's build reports the id the shell serves");
    assert_eq!(reported.id_derived, extra.is_empty() || extra.starts_with("start_url"));
  }
}
