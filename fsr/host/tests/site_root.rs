//! A site's root is `<at>/`. Its bare `at` redirects there for good, keeping the query, and its deeper routes are as written.

use std::path::{Path, PathBuf};

use bytes::Bytes;
use http::Request;
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

const PLAN: &str = "(plan 2)\n(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))\n(route /invoices (node 0 shell#document (slot content (node 1 routes/invoices/page.tsx#default))))\n";

fn site(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-site-root-{name}-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  let manifest = snapfire_fsr_plan::Manifest::from_text(PLAN).unwrap().namespaced("billing", "/billing", "shell#document");
  std::fs::write(root.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(root.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n").unwrap();
  root
}

async fn get(host: &Host, path: &str) -> (u16, Option<String>) {
  let response = host.handle(Request::get(path).body(Bytes::new()).unwrap()).await;
  (response.status().as_u16(), response.headers().get(http::header::LOCATION).map(|v| v.to_str().unwrap().to_owned()))
}

fn alone(root: &Path) -> Host {
  Host::from_config(Config::load(root).unwrap()).unwrap().build().unwrap()
}

#[test]
fn a_sites_root_route_is_its_at_with_a_slash() {
  let manifest = snapfire_fsr_plan::Manifest::from_text(PLAN).unwrap().namespaced("billing", "/billing", "shell#document");
  let patterns: Vec<&str> = manifest.routes.iter().map(|route| route.pattern.as_str()).collect();
  assert_eq!(patterns, ["/billing/", "/billing/invoices"]);
}

#[tokio::test]
async fn a_site_running_alone_serves_its_root_at_its_at_with_a_slash() {
  let root = site("alone");
  let host = alone(&root);
  assert_eq!(get(&host, "/billing/").await, (200, None));
  assert_eq!(get(&host, "/billing").await, (308, Some("/billing/".to_owned())));
  assert_eq!(get(&host, "/billing?tab=open&n=2").await, (308, Some("/billing/?tab=open&n=2".to_owned())), "the redirect keeps the query");
  assert_eq!(get(&host, "/billing/invoices").await.0, 200, "a deeper route is as written");
  assert_eq!(get(&host, "/billingx").await.0, 404, "only the bare at redirects");
  std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn rendering_a_site_running_alone_by_its_bare_at_renders_its_root() {
  let root = site("render");
  let host = alone(&root);
  let bare = host.render_to_string("/billing", snapfire_fsr_host::RenderMode::Html, snapfire_fsr_runtime::SessionCell::default()).await.expect("the bare at renders the root");
  let canonical = host.render_to_string("/billing/", snapfire_fsr_host::RenderMode::Html, snapfire_fsr_runtime::SessionCell::default()).await.unwrap();
  assert!(bare.contains(r#"<meta name="sf-route" content="/billing/">"#), "{bare}");
  assert_eq!(bare, canonical);
  std::fs::remove_dir_all(&root).unwrap();
}
