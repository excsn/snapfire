//! Each app `content.installable()` lists names the root its link should open, `<at>/`, beside its prefix.

use std::path::{Path, PathBuf};

use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::{Host, RenderMode};
use snapfire_fsr_runtime::SessionCell;

fn dir() -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-installable-root-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

const SHELL_PLAN: &str = "(plan 2)\n(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default (source index)))))\n(source index lowered (module routes/index/page.loader.ts) (body (ret (obj (apps (ext content installable))))))\n";

fn shell(root: &Path) {
  std::fs::create_dir_all(root.join("app/generated")).unwrap();
  std::fs::write(root.join("app/generated/plan.sexp"), snapfire_fsr_plan::Manifest::from_text(SHELL_PLAN).unwrap().to_sexpr()).unwrap();
  std::fs::write(root.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[sites]\nroot = \"sites\"\n[sites.billing]\nartifact = \"billing@1.0.0\"\n").unwrap();
}

fn site(at: &Path) {
  std::fs::create_dir_all(at.join("app/generated")).unwrap();
  let plan = "(plan 2)\n(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))\n";
  let manifest = snapfire_fsr_plan::Manifest::from_text(plan).unwrap().namespaced("billing", "/billing", "shell#document");
  std::fs::write(at.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(at.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"t\"\n[session]\nkey = \"k\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n[pwa]\nname = \"Billing\"\n").unwrap();
}

#[tokio::test]
async fn an_installable_app_names_its_root_with_a_slash() {
  let root = dir();
  shell(&root);
  site(&root.join("sites/billing/1.0.0"));
  let host = snapfire_fsr_sites::mount_all(Host::from_config(Config::load(&root).unwrap()).unwrap()).unwrap().build().unwrap();
  let data = host.render_to_string("/", RenderMode::Payload, SessionCell::default()).await.unwrap();
  assert!(data.contains(r#""root":"/billing/""#), "{data}");
  assert!(data.contains(r#""at":"/billing""#), "the prefix stays as configured: {data}");
  std::fs::remove_dir_all(&root).unwrap();
}
