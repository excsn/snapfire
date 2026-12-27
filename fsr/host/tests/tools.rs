//! The native methods a build marked `#[tool]`, served over MCP at `/__fsr/mcp` and over stdio, as a command line and as AppleScript commands.

use std::path::PathBuf;
use std::sync::Arc;

use bytes::Bytes;
use http::{Request, StatusCode, header};
use serde_json::{Value as Json, json};
use snapfire_fsr_host::Host;
use snapfire_fsr_host::tools::TOOLS_FILE;
use snapfire_fsr_macros::{Record, native};
use snapfire_fsr_test_internal::body_of;

#[derive(Record)]
pub struct Shouted {
  pub text: String,
  pub error: String,
}

#[derive(Clone, Default)]
pub struct Words;

#[native]
impl Words {
  pub async fn shout(&self, word: String, times: f64) -> Shouted {
    Shouted { text: word.to_uppercase().repeat(times as usize), error: String::new() }
  }

  pub async fn refuse(&self) -> Shouted {
    Shouted { text: String::new(), error: "nothing to shout".to_owned() }
  }

  pub async fn unlisted(&self) -> String {
    "never reached".to_owned()
  }

  pub fn whisper(&self, word: String) -> Shouted {
    Shouted { text: word.to_lowercase(), error: String::new() }
  }

  pub async fn size(&self, file: String, into: Option<String>) -> Shouted {
    let _ = into;
    match std::fs::read(&file) {
      Ok(bytes) => Shouted { text: bytes.len().to_string(), error: String::new() },
      Err(e) => Shouted { text: String::new(), error: format!("{file}: {e}") },
    }
  }
}

const TOOLS: &str = r#"{"tools":[
  {"name":"words_shout","module":"words","method":"shout","description":"Shouts a word,\nas loud as it\ncan. Then stops.\n\nMore.",
   "inputSchema":{"type":"object","properties":{"word":{"type":"string"},"times":{"type":"number"}},"required":["word","times"]},
   "outputSchema":{"type":"object","properties":{"text":{"type":"string"},"error":{"type":"string"}},"required":["text","error"]},
   "annotations":{"readOnlyHint":true}},
  {"name":"words_refuse","module":"words","method":"refuse","description":"Fails.",
   "inputSchema":{"type":"object","properties":{}}}
]}"#;

fn app(config: &str) -> PathBuf {
  static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-tools-test-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(dir.join("generated")).unwrap();
  std::fs::write(dir.join("generated/plan.sexp"), "(plan 2)\n").unwrap();
  std::fs::write(dir.join(TOOLS_FILE), TOOLS).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"test-key\"\n\n[desktop]\nname = \"Shouter\"\n{config}")).unwrap();
  dir
}

fn host(config: &str) -> Arc<Host> {
  Arc::new(Host::from(app(config).join("fsr.common.toml")).unwrap().native("words", Arc::new(Words)).build().unwrap())
}

async fn ask(host: &Host, message: Json) -> Option<Json> {
  host.tools().answer(message).await
}

#[tokio::test]
async fn initialize_names_the_app_and_offers_tools() {
  let host = host("\n[tools]\ninstructions = \"Shout words.\"\n");
  let answer = ask(&host, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}})).await.unwrap();
  assert_eq!(answer["id"], 1);
  assert_eq!(answer["result"]["protocolVersion"], "2025-06-18");
  assert_eq!(answer["result"]["serverInfo"]["name"], "Shouter");
  assert_eq!(answer["result"]["serverInfo"]["version"], "0.0.0", "no [desktop] version is set");
  assert!(answer["result"]["capabilities"]["tools"].is_object(), "{answer}");
  assert_eq!(answer["result"]["instructions"], "Shout words.");

  let older = ask(&host, json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{}}})).await.unwrap();
  assert_eq!(older["result"]["protocolVersion"], "2024-11-05", "a version the server speaks is answered with itself");
  let unknown = ask(&host, json!({"jsonrpc":"2.0","id":3,"method":"initialize","params":{"protocolVersion":"1999-01-01","capabilities":{}}})).await.unwrap();
  assert_eq!(unknown["result"]["protocolVersion"], snapfire_fsr_host::tools::mcp::PROTOCOL_VERSIONS[0], "anything else gets the newest it speaks");
}

#[tokio::test]
async fn tools_list_answers_the_marked_methods_only() {
  let host = host("");
  let answer = ask(&host, json!({"jsonrpc":"2.0","id":"a","method":"tools/list"})).await.unwrap();
  let tools = answer["result"]["tools"].as_array().unwrap();
  let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
  assert_eq!(names, ["words_shout", "words_refuse"]);
  assert_eq!(tools[0]["description"], "Shouts a word,\nas loud as it\ncan. Then stops.\n\nMore.");
  assert_eq!(tools[0]["inputSchema"]["required"], json!(["word", "times"]));
  assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
  assert!(tools[0].get("module").is_none() && tools[0].get("method").is_none(), "where a tool is answered from stays in the host: {}", tools[0]);
}

#[tokio::test]
async fn a_call_answers_the_record_as_structured_content_and_as_text() {
  let host = host("");
  let answer = ask(&host, json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"words_shout","arguments":{"word":"hey","times":2}}})).await.unwrap();
  let result = &answer["result"];
  assert_eq!(result["structuredContent"], json!({"text":"HEYHEY","error":""}));
  assert_eq!(result["isError"], false);
  let text: Json = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
  assert_eq!(text, result["structuredContent"]);
}

#[tokio::test]
async fn a_record_with_an_error_a_wrong_argument_and_an_unknown_tool_each_fail() {
  let host = host("");
  let refused = ask(&host, json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"words_refuse","arguments":{}}})).await.unwrap();
  assert_eq!(refused["result"]["isError"], true, "a non-empty `error` field is a failed call: {refused}");

  let wrong = ask(&host, json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"words_shout","arguments":{"word":3,"times":1}}})).await.unwrap();
  assert_eq!(wrong["result"]["isError"], true, "{wrong}");
  assert!(wrong["result"]["content"][0]["text"].as_str().unwrap().contains("word"), "{wrong}");

  let unknown = ask(&host, json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"words_unlisted","arguments":{}}})).await.unwrap();
  assert_eq!(unknown["error"]["code"], -32602, "an unmarked method is not a tool: {unknown}");

  let method = ask(&host, json!({"jsonrpc":"2.0","id":4,"method":"resources/list"})).await.unwrap();
  assert_eq!(method["error"]["code"], -32601);
}

#[tokio::test]
async fn a_notification_gets_no_answer_and_ping_gets_an_empty_one() {
  let host = host("");
  assert_eq!(ask(&host, json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await, None);
  assert_eq!(ask(&host, json!({"jsonrpc":"2.0","id":9,"method":"ping"})).await.unwrap()["result"], json!({}));
}

#[tokio::test]
async fn stdio_answers_one_line_per_request() {
  let host = host("");
  let input = concat!(
    r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#, "\n",
    r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, "\n",
    "not json\n",
    r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"words_shout","arguments":{"word":"a","times":3}}}"#, "\n",
  );
  let mut out = Vec::new();
  snapfire_fsr_host::tools::mcp::serve_lines(host.tools(), tokio::io::BufReader::new(input.as_bytes()), &mut out).await.unwrap();
  let lines: Vec<Json> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
  assert_eq!(lines.len(), 3, "{lines:?}");
  assert_eq!(lines[0]["id"], 1);
  assert_eq!(lines[1]["error"]["code"], -32700, "a line that is not JSON is a parse error");
  assert_eq!(lines[2]["result"]["structuredContent"]["text"], "AAA");
}

fn post(body: &str, token: Option<&str>, origin: Option<&str>) -> Request<Bytes> {
  let mut request = Request::post("/__fsr/mcp").header(header::CONTENT_TYPE, "application/json").header(header::ACCEPT, "application/json, text/event-stream");
  if let Some(token) = token {
    request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
  }
  if let Some(origin) = origin {
    request = request.header(header::ORIGIN, origin);
  }
  request.body(Bytes::from(body.to_owned())).unwrap()
}

const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

#[tokio::test]
async fn http_is_off_unless_the_configuration_turns_it_on() {
  let host = host("");
  assert_eq!(host.handle(post(PING, Some("t"), None)).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn http_needs_the_token_and_refuses_a_page_from_another_origin() {
  let host = host("\n[tools]\nhttp = true\ntoken = \"secret-token\"\n");
  assert_eq!(host.handle(post(PING, None, None)).await.status(), StatusCode::UNAUTHORIZED);
  assert_eq!(host.handle(post(PING, Some("wrong"), None)).await.status(), StatusCode::UNAUTHORIZED);
  assert_eq!(host.handle(post(PING, Some("secret-token"), Some("https://evil.example"))).await.status(), StatusCode::FORBIDDEN);

  let ok = host.handle(post(PING, Some("secret-token"), Some("http://localhost:5173"))).await;
  assert_eq!(ok.status(), StatusCode::OK);
  assert_eq!(ok.headers().get(header::CONTENT_TYPE).unwrap(), "application/json");
  let body: Json = serde_json::from_str(&body_of(ok).await).unwrap();
  assert_eq!(body["result"], json!({}));

  let note = host.handle(post(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, Some("secret-token"), None)).await;
  assert_eq!(note.status(), StatusCode::ACCEPTED);
  let get = host.handle(Request::get("/__fsr/mcp").header(header::AUTHORIZATION, "Bearer secret-token").body(Bytes::new()).unwrap()).await;
  assert_eq!(get.status(), StatusCode::METHOD_NOT_ALLOWED, "no server-sent stream is offered");
}

#[tokio::test]
async fn http_without_a_token_leaves_stdio_and_the_command_line_working() {
  let host = host("\n[tools]\nhttp = true\n");
  let listed = snapfire_fsr_host::tools::command(&host.tools(), &words(&["tools"])).await.unwrap();
  assert!(listed.contains("words_shout"), "{listed}");
  let answered = ask(&host, json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})).await.unwrap();
  assert!(answered["result"]["tools"].as_array().is_some_and(|tools| !tools.is_empty()), "{answered}");
}

#[tokio::test]
async fn http_without_a_token_is_refused_by_every_mode_that_serves_http() {
  for token in ["", "token = \"  \"\n"] {
    let host = host(&format!("\n[tools]\nhttp = true\n{token}"));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let err = host.clone().serve_until(listener, std::future::pending()).await.unwrap_err();
    assert!(err.to_string().contains("tools.token"), "{err}");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let err = host.clone().serve_mcp_listener(listener).await.unwrap_err();
    assert!(err.to_string().contains("tools.token"), "{err}");
    let nested = host.handle(post(PING, Some("anything"), None)).await;
    assert_eq!(nested.status(), StatusCode::SERVICE_UNAVAILABLE, "a host nested in another server answers the route with the reason");
    assert!(body_of(nested).await.contains("tools.token"));
  }
}

async fn over_tcp(at: std::net::SocketAddr, request: &str) -> String {
  use tokio::io::{AsyncReadExt, AsyncWriteExt};
  let mut stream = tokio::net::TcpStream::connect(at).await.unwrap();
  stream.write_all(request.as_bytes()).await.unwrap();
  let mut answer = String::new();
  stream.read_to_string(&mut answer).await.unwrap();
  answer
}

#[tokio::test]
async fn an_mcp_listener_answers_the_tools_and_nothing_else() {
  let host = host("\n[tools]\nhttp = true\ntoken = \"t0ken\"\n");
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let at = listener.local_addr().unwrap();
  tokio::spawn(host.clone().serve_mcp_listener(listener));
  let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
  let answer = over_tcp(at, &format!("POST /__fsr/mcp HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer t0ken\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())).await;
  assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
  assert!(answer.contains("words_shout"), "{answer}");
  let page = over_tcp(at, "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").await;
  assert!(page.starts_with("HTTP/1.1 404"), "the pages stay off the port: {page}");
}

#[tokio::test]
async fn an_mcp_listener_needs_http_turned_on() {
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let err = host("").serve_mcp_listener(listener).await.unwrap_err();
  assert!(err.to_string().contains("[tools] http"), "{err}");
}

fn words(args: &[&str]) -> Vec<String> {
  args.iter().map(|a| (*a).to_owned()).collect()
}

#[tokio::test]
async fn the_command_line_lists_the_tools_with_their_arguments() {
  let host = host("");
  let listed = snapfire_fsr_host::tools::command(&host.tools(), &words(&["tools"])).await.unwrap();
  assert!(listed.contains("words_shout  Shouts a word, as loud as it can.\n"), "the first sentence on one line: {listed}");
  assert!(listed.contains("  word=<string>"), "{listed}");
  assert!(listed.contains("  times=<number>"), "{listed}");
  assert!(listed.contains("words_refuse  Fails."), "{listed}");
}

#[tokio::test]
async fn the_command_line_calls_a_tool_with_each_value_read_as_its_schema_says() {
  let host = host("");
  let answered = snapfire_fsr_host::tools::command(&host.tools(), &words(&["call", "words_shout", "word=ab", "times=2"])).await.unwrap();
  let json: Json = serde_json::from_str(&answered).unwrap();
  assert_eq!(json, json!({"text": "ABAB", "error": ""}));
}

#[tokio::test]
async fn the_command_line_refuses_what_the_tool_would_not_take() {
  let server = host("").tools();
  let run = |args: &[&str]| {
    let (server, args) = (server.clone(), words(args));
    async move { snapfire_fsr_host::tools::command(&server, &args).await.unwrap_err() }
  };
  assert!(run(&["call", "words_shout", "word=ab"]).await.contains("needs times"), "a required argument");
  assert!(run(&["call", "words_shout", "word=ab", "times=two"]).await.contains("times is a number"));
  assert!(run(&["call", "words_shout", "word=ab", "times=1", "loud=yes"]).await.contains("takes word and times"));
  assert!(run(&["call", "words_shout", "word"]).await.contains("key=value"));
  assert!(run(&["call", "nope"]).await.contains("no tool `nope`"));
  assert_eq!(run(&["call", "words_refuse"]).await, r#"{"text":"","error":"nothing to shout"}"#, "a failed call is an error carrying the record");
  assert!(run(&["frob"]).await.contains("tools") , "the usage names both commands");
}

fn tool(name: &str, properties: Json, required: Json) -> snapfire_fsr_host::tools::Tool {
  serde_json::from_value(json!({"name": name, "module": "m", "method": "x", "description": "Does <things> & more.", "inputSchema": {"type": "object", "properties": properties, "required": required}})).unwrap()
}

#[test]
fn each_tool_is_an_applescript_command_named_by_its_method_with_a_labelled_parameter_per_argument() {
  use snapfire_fsr_host::tools::script::{ScriptKind, script_commands};
  let tools = vec![
    tool("images_measure", json!({"path": {"type": "string"}, "decodingSpeed": {"type": "number"}, "strict": {"type": "boolean"}, "tags": {"type": "array"}}), json!(["path"])),
    tool("images_replace_all", json!({"path": {"type": "string"}}), json!(["path"])),
  ];
  let commands = script_commands(&tools);
  assert_eq!(commands.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["measure", "replace all"]);
  assert_eq!(commands[0].tool, "images_measure");
  let params: Vec<(&str, &str, ScriptKind, bool)> = commands[0].parameters.iter().map(|p| (p.name.as_str(), p.key.as_str(), p.kind, p.optional)).collect();
  assert_eq!(params, [("path", "path", ScriptKind::Text, false), ("decoding speed", "decodingSpeed", ScriptKind::Real, true), ("strict", "strict", ScriptKind::Boolean, true), ("tags", "tags", ScriptKind::Json, true)]);
  assert_eq!(commands[0].parameters[0].code, commands[1].parameters[0].code, "one name, one code, across the dictionary");
}

#[test]
fn two_tools_with_one_method_name_keep_their_module_in_the_command() {
  let tools = vec![tool("images_list", json!({}), json!([])), tool("folders_list", json!({}), json!([]))];
  let names: Vec<String> = snapfire_fsr_host::tools::script::script_commands(&tools).into_iter().map(|c| c.name).collect();
  assert_eq!(names, ["images list", "folders list"]);
}

#[test]
fn the_scripting_definition_is_one_suite_answering_through_the_desktop_command_class() {
  let tools = vec![tool("images_measure", json!({"path": {"type": "string"}}), json!(["path"]))];
  let sdef = snapfire_fsr_host::tools::script::scripting_definition("Notes & Co", &tools);
  assert!(sdef.starts_with("<?xml"), "{sdef}");
  assert!(sdef.contains("<suite name=\"Notes &amp; Co Suite\" code=\"FSRt\""), "{sdef}");
  assert!(sdef.contains("<command name=\"measure\" code=\"FSRtC001\" description=\"Does &lt;things&gt; &amp; more.\">"), "{sdef}");
  assert!(sdef.contains(&format!("<cocoa class=\"{}\"/>", snapfire_fsr_host::tools::script::SCRIPT_COMMAND_CLASS)), "{sdef}");
  assert!(sdef.contains("<parameter name=\"path\" code=\"P001\" type=\"text\" optional=\"no\" description=\"path\"><cocoa key=\"path\"/></parameter>"), "{sdef}");
  assert!(sdef.contains("<result type=\"text\" description=\"the answer as JSON\"/>"), "{sdef}");
}

#[tokio::test]
async fn a_tool_the_build_read_as_fn_is_answered_like_an_async_one() {
  let dir = app("");
  std::fs::write(
    dir.join(TOOLS_FILE),
    r#"{"tools":[{"name":"words_whisper","module":"words","method":"whisper","description":"Whispers a word.","inputSchema":{"type":"object","properties":{"word":{"type":"string"}},"required":["word"]}}]}"#,
  )
  .unwrap();
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().native("words", Arc::new(Words)).build().unwrap();
  let answer = host.tools().call_tool("words_whisper", json!({"word":"HEY"})).await.unwrap();
  assert_eq!(answer["isError"], false, "{answer}");
  assert_eq!(answer["structuredContent"], json!({"text":"hey","error":""}));
  let printed = snapfire_fsr_host::tools::command(&host.tools(), &words(&["call", "words_whisper", "word=HEY"])).await.unwrap();
  assert!(printed.contains("\"hey\""), "{printed}");
}

const PATH_TOOLS: &str = r#"{"tools":[
  {"name":"words_size","module":"words","method":"size","description":"Measures a file.",
   "inputSchema":{"type":"object","properties":{"file":{"type":"string","format":"path"},"into":{"type":["string","null"],"format":"path"}},"required":["file"]}}
]}"#;

fn path_host(config: &str) -> Arc<Host> {
  let dir = app(config);
  std::fs::write(dir.join(TOOLS_FILE), PATH_TOOLS).unwrap();
  Arc::new(Host::from(dir.join("fsr.common.toml")).unwrap().native("words", Arc::new(Words)).build().unwrap())
}

fn shut_folder(name: &str) -> (PathBuf, PathBuf) {
  use std::os::unix::fs::PermissionsExt;
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-tools-reach-{name}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  let shut = dir.join("shut");
  std::fs::create_dir_all(&shut).unwrap();
  std::fs::write(shut.join("hero.png"), b"png").unwrap();
  std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
  (dir, shut)
}

fn open_again(shut: &std::path::Path) {
  use std::os::unix::fs::PermissionsExt;
  std::fs::set_permissions(shut, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test]
async fn a_path_argument_the_process_cannot_reach_is_refused_naming_the_folder_to_open_in_the_window() {
  let host = path_host("");
  let (_dir, shut) = shut_folder("refused");
  let file = shut.join("hero.png");
  let answer = ask(&host, json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"words_size","arguments":{"file":file.display().to_string()}}})).await.unwrap();
  open_again(&shut);
  let text = answer["result"]["content"][0]["text"].as_str().unwrap().to_owned();
  assert_eq!(answer["result"]["isError"], true, "{answer}");
  assert_eq!(
    text,
    format!("`{}` is outside the folders Shouter can reach. Open `{}` in Shouter's window, then call the tool again.", file.display(), shut.display()),
  );
}

#[tokio::test]
async fn a_path_still_to_be_written_is_reached_through_the_folder_it_goes_in() {
  let host = path_host("");
  let (dir, shut) = shut_folder("unwritten");
  std::fs::write(dir.join("here.png"), b"png!").unwrap();
  let fine = ask(&host, json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"words_size","arguments":{"file":dir.join("here.png").display().to_string(),"into":dir.join("new/out.png").display().to_string()}}})).await.unwrap();
  let refused = ask(&host, json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"words_size","arguments":{"file":dir.join("here.png").display().to_string(),"into":shut.join("out.png").display().to_string()}}})).await.unwrap();
  open_again(&shut);
  assert_eq!(fine["result"]["structuredContent"], json!({"text":"4","error":""}), "{fine}");
  assert_eq!(refused["result"]["isError"], true, "{refused}");
  assert!(refused["result"]["content"][0]["text"].as_str().unwrap().contains(&format!("Open `{}`", shut.display())), "{refused}");
}

#[tokio::test]
async fn a_refused_path_is_tried_again_once_the_process_restores_its_folders() {
  let host = path_host("");
  let (_dir, shut) = shut_folder("restored");
  let reopen = shut.clone();
  snapfire_fsr_host::tools::on_denied(move || open_again(&reopen));
  let answer = ask(&host, json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"words_size","arguments":{"file":shut.join("hero.png").display().to_string()}}})).await.unwrap();
  open_again(&shut);
  assert_eq!(answer["result"]["structuredContent"], json!({"text":"3","error":""}), "{answer}");
}

const GUIDED_TOOLS: &str = r#"{"tools":[
  {"name":"words_refuse","module":"words","method":"refuse","description":"Fails.",
   "inputSchema":{"type":"object","properties":{}}}
],
"guide":[
  {"title":"Quick Start","text":"Shout a word."},
  {"title":"Shouting Louder","text":"Give `times`.\n\n```sh\nshouter call words_shout word=hey times=3\n```"}
]}"#;

fn guided_host(config: &str) -> Arc<Host> {
  let dir = app(config);
  std::fs::write(dir.join(TOOLS_FILE), GUIDED_TOOLS).unwrap();
  Arc::new(Host::from(dir.join("fsr.common.toml")).unwrap().native("words", Arc::new(Words)).build().unwrap())
}

#[tokio::test]
async fn a_build_that_wrote_a_guide_offers_it_as_a_read_only_guide_tool() {
  let host = guided_host("");
  let answer = ask(&host, json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})).await.unwrap();
  let tools = answer["result"]["tools"].as_array().unwrap();
  let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
  assert_eq!(names, ["words_refuse", "guide"], "{answer}");
  let guide = &tools[1];
  assert_eq!(guide["annotations"]["readOnlyHint"], true);
  assert_eq!(guide["inputSchema"]["properties"]["chapter"]["type"], "string");
  assert!(guide["inputSchema"].get("required").is_none_or(|r| r.as_array().is_some_and(Vec::is_empty)), "chapter is optional: {guide}");
  assert!(guide["description"].as_str().is_some_and(|d| !d.is_empty()), "{guide}");

  let plain = crate::host("");
  let answer = ask(&plain, json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).await.unwrap();
  assert!(!answer["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "guide"), "no guide in the build, no guide tool: {answer}");
}

#[tokio::test]
async fn the_guide_answers_its_chapter_titles_then_a_chapter_by_title_ignoring_case() {
  let host = guided_host("");
  let call = |arguments: Json| ask(&host, json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"guide","arguments":arguments}}));
  let titles = call(json!({})).await.unwrap();
  assert_eq!(titles["result"]["isError"], false, "{titles}");
  assert_eq!(titles["result"]["structuredContent"], json!({"chapters": ["Quick Start", "Shouting Louder", "Tools"]}));

  let chapter = call(json!({"chapter": "shouting louder"})).await.unwrap();
  assert_eq!(chapter["result"]["isError"], false, "{chapter}");
  assert_eq!(chapter["result"]["structuredContent"], json!({"chapter": "Shouting Louder", "text": "Give `times`.\n\n```sh\nshouter call words_shout word=hey times=3\n```"}));

  let unknown = call(json!({"chapter": "Whispering"})).await.unwrap();
  assert_eq!(unknown["result"]["isError"], true, "{unknown}");
  let text = unknown["result"]["content"][0]["text"].as_str().unwrap();
  assert!(text.contains("Whispering") && text.contains("Quick Start") && text.contains("Shouting Louder"), "names the chapters there are: {text}");
}

#[tokio::test]
async fn the_instructions_tell_the_client_the_guide_is_there() {
  let host = guided_host("\n[tools]\ninstructions = \"Shout words.\"\n");
  let answer = ask(&host, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{}}})).await.unwrap();
  let instructions = answer["result"]["instructions"].as_str().unwrap();
  assert!(instructions.starts_with("Shout words."), "{instructions}");
  assert!(instructions.contains("`guide`"), "{instructions}");

  let unset = guided_host("");
  let answer = ask(&unset, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{}}})).await.unwrap();
  assert!(answer["result"]["instructions"].as_str().is_some_and(|i| i.contains("`guide`")), "a guide alone still gets a line: {answer}");

  let plain = crate::host("\n[tools]\ninstructions = \"Shout words.\"\n");
  let answer = ask(&plain, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{}}})).await.unwrap();
  assert_eq!(answer["result"]["instructions"], "Shout words.", "without a guide the instructions are as written");
}

#[tokio::test]
async fn the_command_line_lists_and_calls_the_guide() {
  let host = guided_host("");
  let listed = snapfire_fsr_host::tools::command(&host.tools(), &words(&["tools"])).await.unwrap();
  assert!(listed.contains("\nguide  ") && listed.contains("  chapter=<string>  (optional)"), "{listed}");
  let answered = snapfire_fsr_host::tools::command(&host.tools(), &words(&["call", "guide", "chapter=Quick Start"])).await.unwrap();
  let json: Json = serde_json::from_str(&answered).unwrap();
  assert_eq!(json, json!({"chapter": "Quick Start", "text": "Shout a word."}));
}

#[test]
fn the_guide_is_not_an_applescript_command() {
  let dir = app("");
  std::fs::write(dir.join(TOOLS_FILE), GUIDED_TOOLS).unwrap();
  let tools = snapfire_fsr_host::tools::read_tools(&dir).unwrap();
  let commands = snapfire_fsr_host::tools::script::script_commands(&tools);
  assert!(commands.iter().all(|c| !c.name.contains("guide")), "{:?}", commands.iter().map(|c| &c.name).collect::<Vec<_>>());
}

#[test]
fn guide_chapters_split_a_guide_at_its_second_and_third_level_headings() {
  let markdown = "# Shouter\n\nIntro.\n\n## Quick Start\n\nShout a word.\n\n### Shouting Louder\n\nGive `times`.\n\n```sh\n## not a heading\n```\n\n## Errors\n\nNone.\n";
  let chapters = snapfire_fsr_host::tools::guide_chapters(markdown);
  let titles: Vec<&str> = chapters.iter().map(|c| c.title.as_str()).collect();
  assert_eq!(titles, ["Quick Start", "Shouting Louder", "Errors"], "a heading inside a fence stays text and the title before the first chapter is left out");
  assert_eq!(chapters[1].text, "Give `times`.\n\n```sh\n## not a heading\n```");
  assert_eq!(chapters[2].text, "None.");
}

#[tokio::test]
async fn the_guide_ends_with_a_tools_chapter_listing_what_is_offered() {
  let host = guided_host("");
  let call = |arguments: Json| ask(&host, json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"guide","arguments":arguments}}));
  let titles = call(json!({})).await.unwrap();
  assert_eq!(titles["result"]["structuredContent"]["chapters"], json!(["Quick Start", "Shouting Louder", "Tools"]));
  let tools = call(json!({"chapter": "tools"})).await.unwrap();
  let text = tools["result"]["structuredContent"]["text"].as_str().unwrap();
  assert!(text.contains("words_refuse  Fails."), "{text}");
  assert!(text.contains("guide  The usage guide.") && text.contains("chapter=<string>  (optional)"), "{text}");
}

#[tokio::test]
async fn a_guide_with_its_own_tools_chapter_keeps_it() {
  let dir = app("");
  std::fs::write(dir.join(TOOLS_FILE), r#"{"tools":[],"guide":[{"title":"Tools","text":"Our own."}]}"#).unwrap();
  let host = Arc::new(Host::from(dir.join("fsr.common.toml")).unwrap().native("words", Arc::new(Words)).build().unwrap());
  let answer = ask(&host, json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"guide","arguments":{"chapter":"Tools"}}})).await.unwrap();
  assert_eq!(answer["result"]["structuredContent"], json!({"chapter": "Tools", "text": "Our own."}));
  let titles = ask(&host, json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"guide","arguments":{}}})).await.unwrap();
  assert_eq!(titles["result"]["structuredContent"]["chapters"], json!(["Tools"]));
}

#[tokio::test]
async fn blocking_answers_the_work_and_a_panic_as_an_error() {
  assert_eq!(snapfire_fsr_host::tools::blocking(|| 2 + 2).await, Ok(4));
  let failed = snapfire_fsr_host::tools::blocking(|| -> u32 { panic!("the encoder fell over") }).await.unwrap_err();
  assert!(failed.contains("panic"), "{failed}");
}

#[tokio::test]
async fn an_app_that_does_not_say_what_it_reaches_offers_no_folders_tool() {
  let host = host("");
  let listed = ask(&host, json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})).await.unwrap();
  assert!(!listed["result"]["tools"].as_array().unwrap().iter().any(|tool| tool["name"] == "folders"), "{listed}");
}
