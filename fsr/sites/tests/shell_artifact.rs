//! A shell published as an artifact the way sites are, and a site's own process that takes it.

use std::path::{Path, PathBuf};

use snapfire_fsr_sites::artifact::ArtifactKind;

fn dir(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-shell-artifact-{name}-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

fn route(pattern: &str) -> String {
  let module = pattern.trim_matches('/').replace('/', "-");
  let module = if module.is_empty() { "index".to_owned() } else { module };
  format!("(route {pattern} (node 0 shell#document (slot content (node 1 routes/{module}/page.tsx#default))))")
}

/// A shell at `root/portal` whose document title is `title`.
fn shell(root: &Path, title: &str) -> PathBuf {
  let at = root.join("portal");
  std::fs::create_dir_all(at.join("app/generated")).unwrap();
  let manifest = snapfire_fsr_plan::Manifest::from_text(&format!("(plan 2)\n{}\n", route("/"))).unwrap();
  std::fs::write(at.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(at.join("app/generated/shell.json"), r#"{"version":1,"store":{},"frameworks":{}}"#).unwrap();
  std::fs::write(at.join("fsr.common.toml"), format!("[app]\ndir = \"app\"\nname = \"portal\"\n[document]\ntitle = \"{title}\"\n")).unwrap();
  at
}

/// A site at `root/billing` mounted at `/billing`.
fn site(root: &Path, shell_row: &str) -> PathBuf {
  let at = root.join("billing");
  std::fs::create_dir_all(at.join("app/generated")).unwrap();
  let manifest = snapfire_fsr_plan::Manifest::from_text(&format!("(plan 2)\n{}\n{}\n", route("/"), route("/invoices"))).unwrap().namespaced("billing", "/billing", "shell#document");
  std::fs::write(at.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(at.join("app/generated/shell.built.json"), r#"{"version":1,"store":{},"frameworks":{}}"#).unwrap();
  std::fs::write(at.join("fsr.common.toml"), format!("[app]\ndir = \"app\"\n[document]\ntitle = \"billing\"\n[server]\nlisten = \"127.0.0.1:0\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n{shell_row}")).unwrap();
  at
}

#[test]
fn a_shell_packs_as_an_artifact_of_kind_shell_and_a_site_as_kind_site() {
  let root = dir("pack");
  let shell_dir = shell(&root, "Portal");
  let packed = snapfire_fsr_sites::pack(&shell_dir, "1.0.0", &root.join("portal-1.0.0.tar.gz")).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!((packed.kind, packed.name.as_str(), packed.at.as_str()), (ArtifactKind::Shell, "portal", "/"));
  let site_dir = site(&root, "");
  let packed = snapfire_fsr_sites::pack(&site_dir, "1.0.0", &root.join("billing-1.0.0.tar.gz")).unwrap();
  assert_eq!((packed.kind, packed.name.as_str()), (ArtifactKind::Site, "billing"));
  std::fs::remove_dir_all(&root).unwrap();
}

/// Packs the shell at `shell_dir` as `version` and unpacks it into the site's cache of shells. An unpacked shell runs as production, so the session key comes from the environment, as it does where a site's process is deployed; nextest runs each test in a process of its own.
fn publish(shell_dir: &Path, version: &str, site_dir: &Path) {
  unsafe { std::env::set_var("C5_SESSION__KEY", "a-test-session-key-from-the-environment-0123456789") };
  let archive = shell_dir.parent().unwrap().join(format!("portal-{version}.tar.gz"));
  snapfire_fsr_sites::pack(shell_dir, version, &archive).unwrap();
  let into = site_dir.join("shells/portal").join(version);
  std::fs::create_dir_all(into.parent().unwrap()).unwrap();
  snapfire_fsr_sites::unpack(&archive, &into).unwrap();
}

fn patterns(host: &snapfire_fsr_host::Host) -> Vec<String> {
  host.report().app.routes.iter().map(|r| r.0.clone()).collect()
}

#[test]
fn a_site_s_own_process_serves_under_the_shell_its_shell_row_names() {
  let root = dir("under");
  let shell_dir = shell(&root, "Portal");
  let site_dir = site(&root, "[shell]\nartifact = \"portal@1.0.0\"\nroot = \"shells\"\n");
  publish(&shell_dir, "1.0.0", &site_dir);
  let host = snapfire_fsr_sites::under_shell(&site_dir).unwrap_or_else(|e| panic!("{e}")).build().unwrap_or_else(|e| panic!("{e}"));
  let routes = patterns(&host);
  assert!(routes.contains(&"/".to_owned()) && routes.contains(&"/billing/invoices".to_owned()), "{routes:?}");
  assert_eq!(host.report().sites[0].name, "billing");
  std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn a_table_move_swaps_the_shell_in_place_and_keeps_the_site() {
  let root = dir("swap");
  let shell_dir = shell(&root, "Portal");
  let site_dir = site(&root, "[shell]\nartifact = \"portal\"\nroot = \"shells\"\ntable = \"deploy.toml\"\n");
  publish(&shell_dir, "1.0.0", &site_dir);
  std::fs::write(site_dir.join("deploy.toml"), "[portal]\nversion = \"1.0.0\"\n").unwrap();
  let host = snapfire_fsr_sites::under_shell(&site_dir).unwrap().build().unwrap();
  assert!(!patterns(&host).contains(&"/news".to_owned()));

  let manifest = snapfire_fsr_plan::Manifest::from_text(&format!("(plan 2)\n{}\n{}\n", route("/"), route("/news"))).unwrap();
  std::fs::write(shell_dir.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  publish(&shell_dir, "1.1.0", &site_dir);
  std::fs::write(site_dir.join("deploy.toml"), "[portal]\nversion = \"1.1.0\"\n").unwrap();
  snapfire_fsr_sites::reload_shell(&host, &site_dir).await.unwrap_or_else(|e| panic!("{e}"));
  let routes = patterns(&host);
  assert!(routes.contains(&"/news".to_owned()) && routes.contains(&"/billing/invoices".to_owned()), "{routes:?}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_site_artifact_named_as_the_shell_is_refused() {
  let root = dir("kind");
  let other = root.join("other");
  std::fs::create_dir_all(&other).unwrap();
  let not_a_shell = site(&other, "");
  let site_dir = site(&root, "[shell]\nartifact = \"portal@1.0.0\"\nroot = \"shells\"\n");
  let archive = root.join("billing-1.0.0.tar.gz");
  snapfire_fsr_sites::pack(&not_a_shell, "1.0.0", &archive).unwrap();
  let into = site_dir.join("shells/portal/1.0.0");
  std::fs::create_dir_all(into.parent().unwrap()).unwrap();
  snapfire_fsr_sites::unpack(&archive, &into).unwrap();
  let why = snapfire_fsr_sites::under_shell(&site_dir).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("shell") && why.contains("site"), "{why}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_shell_without_an_app_name_is_refused_with_the_key_to_set() {
  let root = dir("unnamed");
  let shell_dir = shell(&root, "Portal");
  let text = std::fs::read_to_string(shell_dir.join("fsr.common.toml")).unwrap().replace("name = \"portal\"\n", "");
  std::fs::write(shell_dir.join("fsr.common.toml"), text).unwrap();
  let why = snapfire_fsr_sites::pack(&shell_dir, "1.0.0", &root.join("x.tar.gz")).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("[app] name"), "{why}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_fetched_shell_refuses_a_site_built_against_another_store_type() {
  let root = dir("contract");
  let shell_dir = shell(&root, "Portal");
  std::fs::write(shell_dir.join("app/generated/shell.json"), r#"{"version":1,"store":{"user":"number"},"frameworks":{}}"#).unwrap();
  let site_dir = site(&root, "[shell]\nartifact = \"portal@1.0.0\"\nroot = \"shells\"\n");
  std::fs::write(site_dir.join("app/generated/shell.built.json"), r#"{"version":1,"store":{"user":"string"},"frameworks":{}}"#).unwrap();
  publish(&shell_dir, "1.0.0", &site_dir);
  let why = snapfire_fsr_sites::under_shell(&site_dir).and_then(|b| b.build().map_err(Into::into)).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("store key `user`"), "{why}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_packed_site_carries_the_contract_it_was_built_against() {
  let root = dir("built");
  let site_dir = site(&root, "");
  let archive = root.join("billing-1.0.0.tar.gz");
  snapfire_fsr_sites::pack(&site_dir, "1.0.0", &archive).unwrap();
  let into = root.join("unpacked");
  snapfire_fsr_sites::unpack(&archive, &into).unwrap();
  assert!(into.join("app/generated/shell.built.json").is_file());
  std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn a_shell_table_move_is_taken_on_the_shell_poll() {
  let root = dir("poll");
  let shell_dir = shell(&root, "Portal");
  let site_dir = site(&root, "[shell]\nartifact = \"portal\"\nroot = \"shells\"\ntable = \"deploy.toml\"\npoll = \"50ms\"\n");
  publish(&shell_dir, "1.0.0", &site_dir);
  std::fs::write(site_dir.join("deploy.toml"), "[portal]\nversion = \"1.0.0\"\n").unwrap();
  let host = std::sync::Arc::new(snapfire_fsr_sites::under_shell(&site_dir).unwrap().build().unwrap());
  let config = snapfire_fsr_host::Config::load(&site_dir).unwrap();
  snapfire_fsr_sites::watch_shell(host.clone(), site_dir.clone(), snapfire_fsr_sites::shell_poll_of(&config));

  let manifest = snapfire_fsr_plan::Manifest::from_text(&format!("(plan 2)\n{}\n{}\n", route("/"), route("/news"))).unwrap();
  std::fs::write(shell_dir.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  publish(&shell_dir, "1.1.0", &site_dir);
  std::fs::write(site_dir.join("deploy.toml"), "[portal]\nversion = \"1.1.0\"\n").unwrap();
  let mut took = false;
  for _ in 0..60 {
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    if patterns(&host).contains(&"/news".to_owned()) {
      took = true;
      break;
    }
  }
  assert!(took, "{:?}", patterns(&host));
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_shell_the_cache_lacks_is_fetched_from_the_shell_store() {
  let root = dir("store");
  let shell_dir = shell(&root, "Portal");
  let site_dir = site(&root, "[shell]\nartifact = \"portal@1.0.0\"\nroot = \"shells\"\nstore = \"store\"\n");
  unsafe { std::env::set_var("C5_SESSION__KEY", "a-test-session-key-from-the-environment-0123456789") };
  std::fs::create_dir_all(site_dir.join("store")).unwrap();
  snapfire_fsr_sites::pack(&shell_dir, "1.0.0", &site_dir.join("store/portal-1.0.0.tar.gz")).unwrap();
  let host = snapfire_fsr_sites::under_shell(&site_dir).unwrap_or_else(|e| panic!("{e}")).build().unwrap_or_else(|e| panic!("{e}"));
  assert!(patterns(&host).contains(&"/billing/invoices".to_owned()));
  assert!(site_dir.join("shells/portal/1.0.0/app/generated/plan.sexp").is_file());
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn packing_refuses_a_secret_written_in_plain_text() {
  let root = dir("secret");
  let shell_dir = shell(&root, "Portal");
  std::fs::write(shell_dir.join("fsr.common.toml"), "[app]\ndir = \"app\"\nname = \"portal\"\n[document]\ntitle = \"p\"\n[session]\nkey = \"plain-signing-key\"\n[secrets.stripe]\nvalue = \"sk_live_plain\"\n").unwrap();
  let why = snapfire_fsr_sites::pack(&shell_dir, "1.0.0", &root.join("x.tar.gz")).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("session.key") && why.contains("secrets.stripe.value"), "{why}");
  assert!(!why.contains("plain-signing-key") && !why.contains("sk_live_plain"), "{why}");
  assert!(!root.join("x.tar.gz").exists());
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_development_key_and_an_encrypted_one_pack() {
  let root = dir("devkey");
  let shell_dir = shell(&root, "Portal");
  std::fs::write(shell_dir.join("fsr.common.toml"), "[app]\ndir = \"app\"\nname = \"portal\"\n[document]\ntitle = \"p\"\n").unwrap();
  std::fs::create_dir_all(shell_dir.join("config")).unwrap();
  std::fs::rename(shell_dir.join("fsr.common.toml"), shell_dir.join("config/fsr.common.toml")).unwrap();
  std::fs::write(shell_dir.join("config/fsr.development.toml"), "[session]\nkey = \"dev-only\"\n").unwrap();
  std::fs::write(shell_dir.join("config/fsr.production.toml"), "[session.key]\n\".c5encval\" = [\"ecies_x25519\", \"group\", \"AAAA\"]\n").unwrap();
  snapfire_fsr_sites::pack(&shell_dir, "1.0.0", &root.join("x.tar.gz")).unwrap_or_else(|e| panic!("{e}"));
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_site_s_process_requiring_signatures_takes_only_a_shell_signed_by_a_trusted_key() {
  let root = dir("signed");
  let shell_dir = shell(&root, "Portal");
  let signer = snapfire_fsr_sites::sign::Signer::generate().unwrap().1;
  let site_dir = site(&root, &format!("[shell]\nartifact = \"portal@1.0.0\"\nroot = \"shells\"\nrequire_signed = true\ntrust = [\"{}\"]\n", signer.fingerprint()));
  publish(&shell_dir, "1.0.0", &site_dir);
  let why = snapfire_fsr_sites::under_shell(&site_dir).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("portal 1.0.0 is unsigned"), "{why}");

  std::fs::remove_dir_all(site_dir.join("shells")).unwrap();
  let archive = root.join("portal-signed.tar.gz");
  snapfire_fsr_sites::pack_signed(&shell_dir, "1.0.0", &archive, Some(&signer)).unwrap();
  let into = site_dir.join("shells/portal/1.0.0");
  std::fs::create_dir_all(into.parent().unwrap()).unwrap();
  snapfire_fsr_sites::unpack(&archive, &into).unwrap();
  snapfire_fsr_sites::under_shell(&site_dir).unwrap_or_else(|e| panic!("{e}")).build().unwrap_or_else(|e| panic!("{e}"));
  std::fs::remove_dir_all(&root).unwrap();
}

/// `shell` with a bundle root at `/static/js/app` holding `files`, each a name and its text.
fn bundled(root: &Path, files: &[(&str, &str)]) -> PathBuf {
  let at = shell(root, "Portal");
  let text = std::fs::read_to_string(at.join("fsr.common.toml")).unwrap();
  std::fs::write(at.join("fsr.common.toml"), format!("{text}[[static]]\nroute = \"/static/js/app\"\ndir = \"bundle\"\n")).unwrap();
  let bundle = at.join("app/bundle");
  let _ = std::fs::remove_dir_all(&bundle);
  std::fs::create_dir_all(&bundle).unwrap();
  for (name, body) in files {
    std::fs::write(bundle.join(name), body).unwrap();
  }
  at
}

async fn get(host: &snapfire_fsr_host::Host, path: &str) -> (u16, String) {
  let response = host.handle(http::Request::get(path).body(bytes::Bytes::new()).unwrap()).await;
  let status = response.status().as_u16();
  let body = http_body_util::BodyExt::collect(response.into_body()).await.map(|b| String::from_utf8_lossy(&b.to_bytes()).into_owned()).unwrap_or_default();
  (status, body)
}

#[tokio::test]
async fn a_hashed_file_of_an_earlier_shell_version_the_cache_holds_is_still_served() {
  let root = dir("earlier");
  let site_dir = site(&root, "[shell]\nartifact = \"portal\"\nroot = \"shells\"\ntable = \"deploy.toml\"\n");
  let shell_dir = bundled(&root, &[("main.0000aaaa.js", "one"), ("old.js", "one")]);
  publish(&shell_dir, "1.0.0", &site_dir);
  std::fs::write(site_dir.join("deploy.toml"), "[portal]\nversion = \"1.0.0\"\n").unwrap();
  let host = snapfire_fsr_sites::under_shell(&site_dir).unwrap().build().unwrap();
  assert_eq!(get(&host, "/static/js/app/main.0000aaaa.js").await, (200, "one".to_owned()));

  bundled(&root, &[("main.1111bbbb.js", "two")]);
  publish(&shell_dir, "1.1.0", &site_dir);
  std::fs::write(site_dir.join("deploy.toml"), "[portal]\nversion = \"1.1.0\"\n").unwrap();
  snapfire_fsr_sites::reload_shell(&host, &site_dir).await.unwrap_or_else(|e| panic!("{e}"));
  assert_eq!(get(&host, "/static/js/app/main.1111bbbb.js").await, (200, "two".to_owned()));
  assert_eq!(get(&host, "/static/js/app/main.0000aaaa.js").await, (200, "one".to_owned()), "a page 1.0.0 rendered still loads its modules");
  assert_eq!(get(&host, "/static/js/app/old.js").await.0, 404, "only a hashed name is the same file in every version");

  let fresh = snapfire_fsr_sites::under_shell(&site_dir).unwrap().build().unwrap();
  assert_eq!(get(&fresh, "/static/js/app/main.0000aaaa.js").await, (200, "one".to_owned()), "a process started on 1.1.0 serves what 1.0.0 instances rendered");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn packing_refuses_a_static_root_whose_directory_is_missing() {
  let root = dir("static");
  let shell_dir = shell(&root, "Portal");
  std::fs::write(shell_dir.join("fsr.common.toml"), "[app]\ndir = \"app\"\nname = \"portal\"\n[document]\ntitle = \"p\"\n[[static]]\nroute = \"/static/docs\"\ndir = \"docs\"\n").unwrap();
  let why = snapfire_fsr_sites::pack(&shell_dir, "1.0.0", &root.join("x.tar.gz")).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("/static/docs") && why.contains("docs"), "{why}");
  assert!(!root.join("x.tar.gz").exists());
  std::fs::create_dir_all(shell_dir.join("app/docs")).unwrap();
  snapfire_fsr_sites::pack(&shell_dir, "1.0.0", &root.join("x.tar.gz")).unwrap_or_else(|e| panic!("an empty directory packs: {e}"));
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_site_s_own_process_opens_the_shells_sealed_values_with_the_key_in_its_own_configuration() {
  let root = dir("keys");
  let shell_dir = shell(&root, "Portal");
  let toml = std::fs::read_to_string(shell_dir.join("fsr.common.toml")).unwrap();
  std::fs::write(shell_dir.join("fsr.common.toml"), format!("{toml}[secrets.cms]\nvalue = {{ \".c5encval\" = [\"base64\", \"group\", \"ZnJvbS10aGUtZ3JvdXA=\"] }}\n")).unwrap();
  let site_dir = site(&root, "[shell]\nartifact = \"portal@1.0.0\"\nroot = \"shells\"\n");
  publish(&shell_dir, "1.0.0", &site_dir);

  let why = snapfire_fsr_sites::under_shell(&site_dir).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(why.contains("`secrets.cms.value`") && why.contains("`group`") && why.contains("C5_SECRETKEY_GROUP"), "names the key it could not open: {why}");

  let keys = snapfire_fsr_host::config::Config::read(&site_dir).unwrap().config_dir().join(snapfire_fsr_host::config::PRIVATE_KEYS);
  std::fs::create_dir_all(&keys).unwrap();
  std::fs::write(keys.join("group.txt"), "the-group-key").unwrap();
  let builder = snapfire_fsr_sites::under_shell(&site_dir).unwrap_or_else(|e| panic!("{e}"));
  let opened = builder.config().secrets.get("cms").and_then(|entry| entry.value.as_ref()).map(|value| value.expose().to_owned());
  assert_eq!(opened.as_deref(), Some("from-the-group"));
  std::fs::remove_dir_all(&root).unwrap();
}
