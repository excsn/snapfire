//! An artifact signed at pack and checked against the keys a shell trusts for that site and a site's process trusts for its shell.

use std::path::{Path, PathBuf};

use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;
use snapfire_fsr_sites::sign::Signer;

fn dir(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-signing-{name}-{}-{nanos}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

fn route(pattern: &str) -> String {
  let module = pattern.trim_matches('/').replace('/', "-");
  let module = if module.is_empty() { "index".to_owned() } else { module };
  format!("(route {pattern} (node 0 shell#document (slot content (node 1 routes/{module}/page.tsx#default))))")
}

/// A billing site's working tree at `root/billing-src`.
fn site(root: &Path) -> PathBuf {
  let at = root.join("billing-src");
  std::fs::create_dir_all(at.join("app/generated")).unwrap();
  let manifest = snapfire_fsr_plan::Manifest::from_text(&format!("(plan 2)\n{}\n", route("/"))).unwrap().namespaced("billing", "/billing", "shell#document");
  std::fs::write(at.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(at.join("fsr.common.toml"), "[app]\ndir = \"app\"\n[document]\ntitle = \"b\"\n[site]\nname = \"billing\"\nat = \"/billing\"\n").unwrap();
  at
}

/// A shell at `root/shell` mounting `billing@1.0.0` under `sites`, with `sites_keys` added to `[sites]` and `row_keys` to the row.
fn shell(root: &Path, sites_keys: &str, row_keys: &str) -> PathBuf {
  let at = root.join("shell");
  std::fs::create_dir_all(at.join("app/generated")).unwrap();
  let manifest = snapfire_fsr_plan::Manifest::from_text(&format!("(plan 2)\n{}\n", route("/"))).unwrap();
  std::fs::write(at.join("app/generated/plan.sexp"), manifest.to_sexpr()).unwrap();
  std::fs::write(at.join("fsr.common.toml"), format!("[app]\ndir = \"app\"\n[document]\ntitle = \"s\"\n[sites]\nroot = \"sites\"\n{sites_keys}\n[sites.billing]\nartifact = \"billing@1.0.0\"\n{row_keys}\n")).unwrap();
  at
}

/// Packs the site, signed by `signer` when given, and unpacks it into the shell's cache.
fn install(site: &Path, shell: &Path, signer: Option<&Signer>) {
  let archive = site.parent().unwrap().join("billing-1.0.0.tar.gz");
  snapfire_fsr_sites::pack_signed(site, "1.0.0", &archive, signer).unwrap_or_else(|e| panic!("{e}"));
  let into = shell.join("sites/billing/1.0.0");
  std::fs::create_dir_all(into.parent().unwrap()).unwrap();
  snapfire_fsr_sites::unpack(&archive, &into).unwrap();
}

fn mounted(shell: &Path) -> Result<Host, String> {
  let config = Config::load(shell).map_err(|e| e.to_string())?;
  snapfire_fsr_sites::mount_all(Host::from_config(config).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?.build().map_err(|e| e.to_string())
}

#[test]
fn a_site_signed_by_a_trusted_key_mounts_when_signatures_are_required() {
  let root = dir("trusted");
  let signer = Signer::generate().unwrap().1;
  let shell = shell(&root, "require_signed = true", &format!("trust = [\"{}\"]", signer.fingerprint()));
  install(&site(&root), &shell, Some(&signer));
  let host = mounted(&shell).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!(host.report().sites[0].name, "billing");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_unsigned_site_is_refused_when_signatures_are_required() {
  let root = dir("unsigned");
  let signer = Signer::generate().unwrap().1;
  let shell = shell(&root, "require_signed = true", &format!("trust = [\"{}\"]", signer.fingerprint()));
  install(&site(&root), &shell, None);
  let why = mounted(&shell).err().unwrap_or_default();
  assert!(why.contains("billing") && why.contains("1.0.0") && why.contains("unsigned"), "{why}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_site_signed_by_a_key_the_row_does_not_trust_is_refused_naming_the_key() {
  let root = dir("untrusted");
  let trusted = Signer::generate().unwrap().1;
  let other = Signer::generate().unwrap().1;
  let shell = shell(&root, "require_signed = true", &format!("trust = [\"{}\"]", trusted.fingerprint()));
  install(&site(&root), &shell, Some(&other));
  let why = mounted(&shell).err().unwrap_or_default();
  assert!(why.contains(other.fingerprint()), "{why}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_unsigned_site_mounts_when_signatures_are_not_required() {
  let root = dir("optional");
  let shell = shell(&root, "", "");
  install(&site(&root), &shell, None);
  mounted(&shell).unwrap_or_else(|e| panic!("{e}"));
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_signature_that_does_not_match_the_content_is_refused_even_when_not_required() {
  let root = dir("tampered");
  let signer = Signer::generate().unwrap().1;
  let shell = shell(&root, "", "");
  let site = site(&root);
  install(&site, &shell, Some(&signer));
  let manifest = shell.join("sites/billing/1.0.0/.snapfire-site.json");
  let text = std::fs::read_to_string(&manifest).unwrap().replace("\"version\": \"1.0.0\"", "\"version\": \"9.9.9\"");
  std::fs::write(&manifest, text).unwrap();
  let why = mounted(&shell).err().unwrap_or_default();
  assert!(why.contains("does not match"), "{why}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_signed_pack_is_deterministic_and_an_unsigned_one_is_unchanged() {
  let root = dir("bytes");
  let site = site(&root);
  let signer = Signer::generate().unwrap().1;
  snapfire_fsr_sites::pack(&site, "1.0.0", &root.join("a.tar.gz")).unwrap();
  snapfire_fsr_sites::pack_signed(&site, "1.0.0", &root.join("b.tar.gz"), None).unwrap();
  assert_eq!(std::fs::read(root.join("a.tar.gz")).unwrap(), std::fs::read(root.join("b.tar.gz")).unwrap());
  snapfire_fsr_sites::pack_signed(&site, "1.0.0", &root.join("c.tar.gz"), Some(&signer)).unwrap();
  snapfire_fsr_sites::pack_signed(&site, "1.0.0", &root.join("d.tar.gz"), Some(&signer)).unwrap();
  assert_eq!(std::fs::read(root.join("c.tar.gz")).unwrap(), std::fs::read(root.join("d.tar.gz")).unwrap());
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_key_round_trips_through_its_text_form() {
  let (text, signer) = Signer::generate().unwrap();
  let again = Signer::from_text(&text).unwrap();
  assert_eq!((again.public_key(), again.fingerprint()), (signer.public_key(), signer.fingerprint()));
  assert!(signer.public_key().starts_with("ed25519-mldsa65:") && signer.fingerprint().starts_with("sha256:"));
  assert!(Signer::from_text("ed25519-mldsa65-secret:not base64").is_err());
}
