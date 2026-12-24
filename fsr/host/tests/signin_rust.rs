//! Sign-in methods written in config whose providers, passkey store and account mapping the application registers in Rust.
#![cfg(all(feature = "auth", feature = "passkey"))]

use std::path::PathBuf;
use std::sync::Arc;

use futures_util::future::{ready, BoxFuture};
use snapfire_fsr_auth::{AuthError, DevProvider, Resolve, Resolved, Resolver};
use snapfire_fsr_core::ValueMap;
use snapfire_fsr_host::{AuthFlow, Host, HostBuilder};
use snapfire_fsr_runtime::{Identity, SessionCell};

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn dir(auth: &str) -> PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-host-signin-rust-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(dir.join("generated/contracts")).unwrap();
  std::fs::write(dir.join("generated/plan.sexp"), snapfire_fsr_plan::Manifest::new(Vec::new()).to_sexpr()).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  let config = format!("[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[document]\ntitle = \"t\"\norigin = \"https://shop.example\"\n\n[session]\nkey = \"test-key\"\n\n{auth}");
  std::fs::write(dir.join("fsr.common.toml"), config).unwrap();
  dir
}

/// Every issuer subject is the account `acct-<subject>`.
struct Accounts;

impl Resolver for Accounts {
  fn resolve(&self, resolve: Resolve) -> BoxFuture<'_, Result<Resolved, AuthError>> {
    let method = resolve.method.unwrap_or_default();
    Box::pin(ready(Ok(Resolved::new(Identity::new(format!("acct-{}-via-{method}", resolve.completed.subject), ValueMap::default()), resolve.tokens))))
  }
}

fn built(builder: Result<HostBuilder, snapfire_fsr_host::HostError>) -> Result<Host, String> {
  builder.and_then(HostBuilder::build).map_err(|e| e.to_string())
}

async fn call(host: &Host, flow: &AuthFlow, session: &SessionCell, method: &str, path: &str, query: &str, body: &str) -> (u16, serde_json::Value) {
  let headers = vec![("accept".to_owned(), "application/json".to_owned()), ("content-type".to_owned(), "application/x-www-form-urlencoded".to_owned())];
  let (status, _, text) = host.auth_call(flow, method, path, query, body.as_bytes(), &headers, session.clone()).await.expect("an auth route");
  (status, serde_json::from_str(&text).unwrap_or(serde_json::Value::Null))
}

const RUST_PASSWORD: &str = "[auth]\nlogin = \"/login\"\n\n[[auth.methods]]\nname = \"password\"\nprovider = \"rust\"\n";

#[tokio::test]
async fn a_method_written_rust_signs_in_through_the_provider_registered_for_it_and_the_resolver() {
  let dir = dir(RUST_PASSWORD);
  let host = built(Host::from(dir.join("fsr.common.toml")).map(|b| b.identity_method("password", Arc::new(DevProvider::new().user("alice", "wonder"))).resolver(Arc::new(Accounts)))).unwrap();
  assert!(host.report().to_string().contains("auth      rust"), "{}", host.report());
  let (flow, session) = (AuthFlow::new(), SessionCell::default());
  let (_, step) = call(&host, &flow, &session, "GET", "/auth/login", "return_to=/account", "").await;
  assert_eq!(step["kind"], "form", "{step}");
  let (_, step) = call(&host, &flow, &session, "POST", "/auth/callback", "", "user=alice&password=wonder").await;
  assert_eq!(step["next"], "complete", "{step}");
  assert_eq!(session.identity().unwrap().subject, "acct-alice-via-", "one method needs no choice, so none is named");
  let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn the_resolver_hears_which_configured_method_completed() {
  let auth = format!("{RUST_PASSWORD}\n[[auth.methods]]\nname = \"staff\"\nprovider = \"rust\"\n");
  let dir = dir(&auth);
  let host = built(Host::from(dir.join("fsr.common.toml")).map(|b| {
    b.identity_method("password", Arc::new(DevProvider::new().user("alice", "wonder"))).identity_method("staff", Arc::new(DevProvider::new().user("sam", "keys"))).resolver(Arc::new(Accounts))
  }))
  .unwrap();
  let (flow, session) = (AuthFlow::new(), SessionCell::default());
  let (_, step) = call(&host, &flow, &session, "GET", "/auth/login", "return_to=/", "").await;
  assert_eq!(step["kind"], "choose", "{step}");
  call(&host, &flow, &session, "POST", "/auth/callback", "", "method=staff&user=sam&password=keys").await;
  assert_eq!(session.identity().unwrap().subject, "acct-sam-via-staff");
  let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_method_written_rust_with_nothing_registered_for_it_is_refused_by_name() {
  let dir = dir(RUST_PASSWORD);
  let refused = built(Host::from(dir.join("fsr.common.toml"))).err().unwrap_or_default();
  assert!(refused.contains("auth.methods `password`: provider = \"rust\" needs HostBuilder::identity_method(\"password\", ...)"), "{refused}");
  let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_passkey_store_written_rust_is_the_one_the_builder_was_given() {
  let auth = format!("{RUST_PASSWORD}\n[[auth.methods]]\nname = \"passkey\"\nprovider = \"passkey\"\nstore = \"rust\"\n");
  let dir = dir(&auth);
  let password = || Arc::new(DevProvider::new().user("alice", "wonder"));
  let refused = built(Host::from(dir.join("fsr.common.toml")).map(|b| b.identity_method("password", password()))).err().unwrap_or_default();
  assert!(refused.contains("store = \"rust\" needs HostBuilder::passkey_store(...)"), "{refused}");
  let host = built(Host::from(dir.join("fsr.common.toml")).map(|b| b.identity_method("password", password()).passkey_store(Arc::new(snapfire_fsr_passkey::MemoryPasskeys::default())))).unwrap();
  let (flow, session) = (AuthFlow::new(), SessionCell::default());
  let (_, step) = call(&host, &flow, &session, "GET", "/auth/login", "method=passkey", "").await;
  assert_eq!(step["kind"], "webauthn.get", "{step}");
  assert!(!dir.join("rust").exists(), "nothing is written under a directory named rust");
  let _ = std::fs::remove_dir_all(&dir);
}
