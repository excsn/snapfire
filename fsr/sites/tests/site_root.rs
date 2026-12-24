//! A mounted site's root is `<at>/`. Its bare `at` redirects there for good, keeping the query, and the shell's own routes are untouched.

use std::path::{Path, PathBuf};

use bytes::Bytes;
use http::Request;
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

fn dir() -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-site-root-mounted-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

fn shell(root: &Path) {
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  let plan = "(plan 2)\n(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))\n";
  std::fs::write(root.join("app/generated/plan.sexp"), snapfire_fsr_plan::Manifest::from_text(plan).unwrap().to_sexpr()).unwrap();
  std::fs::write(root.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[sites]\nroot = \"sites\"\n[sites.billing]\nartifact = \"billing@1.0.0\"\n").unwrap();
}

fn site(at: &Path) {
  std::fs::create_dir_all(at.join("app/generated")).unwrap();
  let plan = "(plan 2)\n(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))\n(route /invoices (node 0 shell#document (slot content (node 1 routes/invoices/page.tsx#default))))\n";
  let manifest = snapfire_fsr_plan::Manifest::from_text(plan).unwrap().namespaced("billing", "/billing", "shell#document");
  std::fs::write(at.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(at.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n").unwrap();
}

async fn get(host: &Host, path: &str) -> (u16, Option<String>) {
  let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
  (response.status().as_u16(), response.headers().get(http::header::LOCATION).map(|v| v.to_str().unwrap().to_owned()))
}

#[tokio::test]
async fn a_mounted_site_serves_its_root_at_its_at_with_a_slash() {
  let root = dir();
  shell(&root);
  site(&root.join("sites/billing/1.0.0"));
  let host = snapfire_fsr_sites::mount_all(Host::from_config(Config::load(&root).unwrap()).unwrap()).unwrap().build().unwrap();
  assert_eq!(get(&host, "/billing/").await, (200, None));
  assert_eq!(get(&host, "/billing").await, (308, Some("/billing/".to_owned())));
  assert_eq!(get(&host, "/billing?tab=open").await, (308, Some("/billing/?tab=open".to_owned())), "the redirect keeps the query");
  assert_eq!(get(&host, "/billing/invoices").await.0, 200, "a deeper route is as written");
  assert_eq!(get(&host, "/").await, (200, None), "the shell's own root is untouched");
  std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn rendering_a_mounted_site_by_its_bare_at_renders_its_root() {
  let root = dir();
  shell(&root);
  site(&root.join("sites/billing/1.0.0"));
  let host = snapfire_fsr_sites::mount_all(Host::from_config(Config::load(&root).unwrap()).unwrap()).unwrap().build().unwrap();
  let bare = host.render_to_string("/billing", snapfire_fsr_host::RenderMode::Html, snapfire_fsr_runtime::SessionCell::default()).await.expect("the bare at renders the root");
  assert!(bare.contains(r#"<meta name="sf-route" content="/billing/">"#), "{bare}");
  std::fs::remove_dir_all(&root).unwrap();
}
