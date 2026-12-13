//! A `#[native]` module's name: the struct's own in snake case unless `#[native(name = "...")]` gives one, the same name the build writes into `generated/native.d.ts`.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value as Json, json};
use snapfire_fsr_host::Host;
use snapfire_fsr_host::tools::TOOLS_FILE;
use snapfire_fsr_macros::native;
use snapfire_fsr_runtime::Native;

#[derive(Clone, Default)]
pub struct SizeCatalog;

#[native(name = "catalog")]
impl SizeCatalog {
  #[snapfire_fsr_macros::tool(read_only)]
  pub async fn list(&self) -> String {
    "sizes".to_owned()
  }
}

#[derive(Clone, Default)]
pub struct WordList;

#[native]
impl WordList {
  #[snapfire_fsr_macros::tool(read_only)]
  pub fn count(&self) -> f64 {
    3.0
  }
}

const TOOLS: &str = r#"{"tools":[
  {"name":"catalog_list","module":"catalog","method":"list","description":"Lists the sizes.",
   "inputSchema":{"type":"object","properties":{}},"annotations":{"readOnlyHint":true}},
  {"name":"word_list_count","module":"word_list","method":"count","description":"Counts the words.",
   "inputSchema":{"type":"object","properties":{}},"annotations":{"readOnlyHint":true}}
]}"#;

fn app() -> PathBuf {
  static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-native-names-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(dir.join("generated")).unwrap();
  std::fs::write(dir.join("generated/plan.sexp"), "(plan 2)\n").unwrap();
  std::fs::write(dir.join(TOOLS_FILE), TOOLS).unwrap();
  std::fs::write(dir.join("app.toml"), "[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"test-key\"\n").unwrap();
  dir
}

#[test]
fn a_native_module_answers_the_name_the_build_declares() {
  assert_eq!(SizeCatalog.name(), Some("catalog"));
  assert_eq!(WordList.name(), Some("word_list"));
}

#[test]
fn a_native_module_answers_the_methods_a_body_may_call() {
  assert_eq!(SizeCatalog.methods(), Some(&["list"][..]));
  assert_eq!(WordList.methods(), Some(&["count"][..]));
}

#[tokio::test]
async fn a_module_registered_without_a_name_answers_under_the_one_it_declares() {
  let host = Host::from(app().join("app.toml")).unwrap().native_module(Arc::new(SizeCatalog)).native_module(Arc::new(WordList)).build().unwrap();
  let answer = host.tools().answer(json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"catalog_list","arguments":{}}})).await.unwrap();
  assert_eq!(answer["result"]["content"][0]["text"], Json::from("\"sizes\""), "{answer}");
  let answer = host.tools().answer(json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"word_list_count","arguments":{}}})).await.unwrap();
  assert_eq!(answer["result"]["content"][0]["text"], Json::from("3"), "{answer}");
}

#[test]
fn a_module_registered_under_a_name_it_does_not_declare_is_refused() {
  let why = match Host::from(app().join("app.toml")).unwrap().native("size_catalog", Arc::new(SizeCatalog)).build() {
    Ok(_) => panic!("built"),
    Err(e) => e.to_string(),
  };
  assert!(why.contains("`catalog`") && why.contains("`size_catalog`"), "{why}");
  Host::from(app().join("app.toml")).unwrap().native("catalog", Arc::new(SizeCatalog)).build().unwrap();
}
