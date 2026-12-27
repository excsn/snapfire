//! The port an AI client reaches the open window's tools on.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;

use snapfire_fsr_desktop::{AgentPort, Method, bridge_call};
use snapfire_fsr_host::Host;

const PLAN: &str = "(plan 2)\n(route /\n  (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))\n";

fn app() -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-desktop-port-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(dir.join("generated/contracts")).unwrap();
  std::fs::write(dir.join("generated/plan.sexp"), PLAN).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), "[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[tools]\nhttp = true\ntoken = \"t0ken\"\n").unwrap();
  dir
}

/// The status `/__fsr/mcp` at `url` answers a tool listing with, `None` when nothing listens there.
fn status(url: &str) -> Option<u16> {
  let address = url.strip_prefix("http://")?.strip_suffix("/__fsr/mcp")?;
  let mut stream = TcpStream::connect(address).ok()?;
  let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
  stream.write_all(format!("POST /__fsr/mcp HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer t0ken\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).ok()?;
  let mut answer = String::new();
  stream.read_to_string(&mut answer).ok()?;
  answer.split_whitespace().nth(1)?.parse().ok()
}

#[test]
fn the_port_answers_ai_clients_until_the_user_closes_it_and_the_choice_is_kept() {
  let runtime = tokio::runtime::Runtime::new().unwrap();
  let dir = app();
  let host: Arc<Host> = Arc::new(Host::from(dir.join("fsr.common.toml")).unwrap().build().unwrap());
  let kept = dir.join("agent-port.toml");

  let port = AgentPort::new("127.0.0.1:0", "t0ken", Some(kept.clone()));
  port.start(host.clone(), runtime.handle().clone()).unwrap();
  let open = port.state();
  assert!(open.on);
  assert!(open.url.starts_with("http://127.0.0.1:") && open.url.ends_with("/__fsr/mcp") && !open.url.contains(":0/"), "the url names the port that was bound: {}", open.url);
  assert_eq!(open.token, "t0ken");
  assert_eq!(status(&open.url), Some(200));

  let closed = port.set(false).unwrap();
  assert!(!closed.on);
  assert_eq!(status(&open.url), None, "nothing listens once the port is closed");

  let later = AgentPort::new("127.0.0.1:0", "t0ken", Some(kept));
  later.start(host, runtime.handle().clone()).unwrap();
  assert!(!later.state().on, "a later launch leaves a closed port closed");
  let reopened = later.set(true).unwrap();
  assert!(reopened.on);
  assert_eq!(status(&reopened.url), Some(200));
}

#[test]
fn the_window_reads_the_port_and_sets_it_with_a_boolean() {
  assert_eq!(bridge_call(r#"{"id":1,"method":"agentPort","args":{}}"#).unwrap().method, Method::AgentPort);
  assert_eq!(bridge_call(r#"{"id":2,"method":"setAgentPort","args":{"on":false}}"#).unwrap().method, Method::SetAgentPort { on: false });
  let (id, why) = bridge_call(r#"{"id":3,"method":"setAgentPort","args":{}}"#).unwrap_err();
  assert_eq!(id, Some(3));
  assert!(why.contains("desktop.setAgentPort needs on"), "{why}");
}
