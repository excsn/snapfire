//! The `folders` tool: what an application that says what it reaches tells an AI client. One test, since what the
//! process reaches is the process's own.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Value as Json, json};
use snapfire_fsr_host::Host;
use snapfire_fsr_host::tools::{Asked, Reaches, TOOLS_FILE, asks, reaches};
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
  pub async fn size(&self, file: PathBuf) -> Sized {
    match std::fs::read(&file) {
      Ok(bytes) => Sized { text: bytes.len().to_string(), error: String::new() },
      Err(e) => Sized { text: String::new(), error: format!("{}: {e}", file.display()) },
    }
  }
}

const TOOLS: &str = r#"{"tools":[
  {"name":"words_size","module":"words","method":"size","description":"Measures a file.",
   "inputSchema":{"type":"object","properties":{"file":{"type":"string","format":"path"}},"required":["file"]}}
]}"#;

static REACHED: Mutex<Reaches> = Mutex::new(Reaches { folders: Vec::new(), files: Vec::new() });

/// Each time the user was asked: the folders and the reason.
static ASKED: Mutex<Vec<Asked>> = Mutex::new(Vec::new());

/// What the user does when asked: `open` opens every folder asked for, `shut` opens none and `gone` is an application that could not ask.
static USER: Mutex<&str> = Mutex::new("open");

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
  let unoffered = host.tools().answer(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})).await.unwrap();
  assert!(!unoffered["result"]["tools"].as_array().unwrap().iter().any(|tool| tool["name"] == "folders_request"), "an application that cannot ask the user offers no folders_request");

  asks(|asked| {
    Box::pin(async move {
      ASKED.lock().unwrap().push(asked.clone());
      match *USER.lock().unwrap() {
        "gone" => return Err("Shouter is not open. Open Shouter, then call `folders_request` again.".to_owned()),
        "open" => asked.folders.iter().for_each(|folder| std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap()),
        _ => {}
      }
      Ok(())
    })
  });
  let listed = host.tools().answer(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})).await.unwrap();
  let offered = listed["result"]["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == "folders_request").cloned().expect("folders_request is offered");
  assert_eq!(offered["inputSchema"]["required"], json!(["paths"]));
  assert!(offered["annotations"]["readOnlyHint"] != true, "asking the user changes what the application reaches");
  let hello = host.tools().answer(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{}}})).await.unwrap();
  assert_eq!(
    hello["result"]["instructions"],
    "Measure files.\n\n`folders` lists the folders and files Shouter can read and write. To work anywhere else, call `folders_request` with the paths you need: Shouter asks the user to open their folders.",
  );
  let some = call(&host, "folders", json!({})).await;
  assert_eq!(some["structuredContent"]["note"], "Work in these. To use another folder, call `folders_request` with the paths you need.");

  let shut_dir = || std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
  shut_dir();
  let refused = call(&host, "words_size", json!({ "file": file.display().to_string() })).await;
  assert_eq!(
    refused["content"][0]["text"],
    format!("`{}` is outside the folders Shouter can reach. It can reach `{}`. Work there. To use `{}` as well, call `folders_request` with it, then call the tool again.", file.display(), open.display(), shut.display()),
  );

  let inside = open.join("made/later.png");
  let reached = call(&host, "folders_request", json!({ "paths": [open.display().to_string(), inside.display().to_string()] })).await;
  assert_eq!(reached["structuredContent"]["granted"], json!([open.display().to_string(), inside.display().to_string()]), "a path not written yet under a reached folder can be used: {reached}");
  assert!(ASKED.lock().unwrap().is_empty(), "the user is not asked for what is already reached");

  let other = shut.join("sprites/walk.png");
  let asked = call(&host, "folders_request", json!({ "paths": [file.display().to_string(), other.display().to_string(), open.display().to_string()], "reason": "To measure the hero" })).await;
  assert_eq!(
    *ASKED.lock().unwrap(),
    [Asked { folders: vec![shut.clone()], paths: vec![file.clone(), other.clone()], reason: Some("To measure the hero".to_owned()) }],
    "one question for the one folder that two of the paths need, with the paths that need it",
  );
  assert_eq!(asked["isError"], false, "{asked}");
  assert_eq!(
    asked["structuredContent"],
    json!({ "granted": [file.display().to_string(), other.display().to_string(), open.display().to_string()], "missing": [], "note": "Shouter can use every one of these now." }),
  );
  let sized = call(&host, "words_size", json!({ "file": file.display().to_string() })).await;
  assert_eq!(sized["structuredContent"]["text"], "3", "the tool that was refused now runs: {sized}");

  shut_dir();
  *USER.lock().unwrap() = "shut";
  let declined = call(&host, "folders_request", json!({ "paths": [file.display().to_string()] })).await;
  assert_eq!(declined["isError"], false, "{declined}");
  assert_eq!(
    declined["structuredContent"],
    json!({ "granted": [], "missing": [file.display().to_string()], "note": format!("The user did not open `{}`. Work in what `folders` lists or ask them why.", shut.display()) }),
  );

  *USER.lock().unwrap() = "gone";
  let gone = call(&host, "folders_request", json!({ "paths": [file.display().to_string()] })).await;
  std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755)).unwrap();
  assert_eq!(gone["isError"], true, "{gone}");
  assert_eq!(gone["content"][0]["text"], "Shouter is not open. Open Shouter, then call `folders_request` again.");

  shut_dir();
  *USER.lock().unwrap() = "open";
  ASKED.lock().unwrap().clear();
  let mut natives = snapfire_fsr_runtime::Natives::new();
  natives.register("words", Arc::new(Words));
  let handle = snapfire_fsr_runtime::NativeHandle::new(Arc::new(natives));
  let passed: snapfire_fsr_core::ValueMap = [("file".to_owned(), snapfire_fsr_core::Value::from(file.display().to_string()))].into_iter().collect();
  let sized = handle.call("words", "size", passed.clone()).await.unwrap();
  assert_eq!(
    *ASKED.lock().unwrap(),
    [Asked { folders: vec![shut.clone()], paths: vec![file.clone()], reason: None }],
    "a body that calls a native with a path the process cannot reach has the user asked first, with the path and no reason",
  );
  assert!(format!("{sized:?}").contains("\"3\""), "the method then runs with the folder open: {sized:?}");
  handle.call("words", "size", passed).await.unwrap();
  assert_eq!(ASKED.lock().unwrap().len(), 1, "a path it reaches asks nothing");

  let empty = call(&host, "folders_request", json!({ "paths": [] })).await;
  assert_eq!(empty["isError"], true, "{empty}");
  assert_eq!(empty["content"][0]["text"], "`paths` lists at least one file or folder to ask for");
}
