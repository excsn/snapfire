//! The `folders` tool: what an application that says what it reaches tells an AI client. One test, since what the
//! process reaches is the process's own.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Value as Json, json};
use snapfire_fsr_host::Host;
use snapfire_fsr_host::tools::{Reaches, TOOLS_FILE, reaches};
use snapfire_fsr_macros::{Record, native};

#[derive(Record)]
pub struct Sized {
  pub text: String,
  pub error: String,
}

#[derive(Clone, Default)]
pub struct Words;

#[native]
impl Words {
  pub async fn size(&self, file: String) -> Sized {
    match std::fs::read(&file) {
      Ok(bytes) => Sized { text: bytes.len().to_string(), error: String::new() },
      Err(e) => Sized { text: String::new(), error: format!("{file}: {e}") },
    }
  }
}

const TOOLS: &str = r#"{"tools":[
  {"name":"words_size","module":"words","method":"size","description":"Measures a file.",
   "inputSchema":{"type":"object","properties":{"file":{"type":"string","format":"path"}},"required":["file"]}}
]}"#;

static REACHED: Mutex<Reaches> = Mutex::new(Reaches { folders: Vec::new(), files: Vec::new() });

fn scratch() -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-tools-folders-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(dir.join("app/generated")).unwrap();
  std::fs::write(dir.join("app/generated/plan.sexp"), "(plan 2)\n").unwrap();
  std::fs::write(dir.join("app").join(TOOLS_FILE), TOOLS).unwrap();
  std::fs::write(dir.join("app/fsr.common.toml"), "[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"test-key\"\n\n[desktop]\nname = \"Shouter\"\n\n[tools]\ninstructions = \"Measure files.\"\n").unwrap();
  dir
}

async fn call(host: &Host, tool: &str, arguments: Json) -> Json {
  host.tools().answer(json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":tool,"arguments":arguments}})).await.unwrap()["result"].clone()
}

#[tokio::test]
async fn an_app_that_says_what_it_reaches_offers_folders_and_names_them_when_it_refuses_a_path() {
  use std::os::unix::fs::PermissionsExt;
  let dir = scratch();
  let host = Arc::new(Host::from(dir.join("app/fsr.common.toml")).unwrap().native("words", Arc::new(Words)).build().unwrap());
  reaches(|| REACHED.lock().unwrap().clone());

  let listed = host.tools().answer(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})).await.unwrap();
  let offered = listed["result"]["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == "folders").cloned().expect("folders is offered");
  assert_eq!(offered["annotations"]["readOnlyHint"], true);
  let hello = host.tools().answer(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{}}})).await.unwrap();
  assert_eq!(hello["result"]["instructions"], "Measure files.\n\n`folders` lists the folders and files Shouter can read and write. Work in them unless the user opens another folder in Shouter's window.");

  let none = call(&host, "folders", json!({})).await;
  assert_eq!(none["isError"], false, "{none}");
  assert_eq!(none["structuredContent"], json!({ "folders": [], "files": [], "note": "Shouter cannot reach any folder yet. Ask the user to open one in Shouter's window." }));

  let open = dir.join("open");
  let kept = dir.join("kept.png");
  std::fs::create_dir_all(&open).unwrap();
  *REACHED.lock().unwrap() = Reaches { folders: vec![open.clone()], files: vec![kept.clone()] };
  let some = call(&host, "folders", json!({})).await;
  assert_eq!(
    some["structuredContent"],
    json!({ "folders": [open.display().to_string()], "files": [kept.display().to_string()], "note": "Work in these. To use another folder, ask the user to open it in Shouter's window." }),
  );

  let shut = dir.join("shut");
  std::fs::create_dir_all(&shut).unwrap();
  std::fs::write(shut.join("hero.png"), b"png").unwrap();
  std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
  let file = shut.join("hero.png");
  let refused = call(&host, "words_size", json!({ "file": file.display().to_string() })).await;
  std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755)).unwrap();
  assert_eq!(refused["isError"], true, "{refused}");
  assert_eq!(
    refused["content"][0]["text"],
    format!("`{}` is outside the folders Shouter can reach. It can reach `{}`. Work there. To use `{}` as well, ask the user to open it in Shouter's window, then call the tool again.", file.display(), open.display(), shut.display()),
  );
}
