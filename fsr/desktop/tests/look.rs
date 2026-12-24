//! Looking at the window: what the application asks for and how the window answers, in one process and, as
//! `fsr dev --desktop` runs them, across two. One test, since the window a process has is the process's own.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use snapfire_fsr_host::window::{Attended, Look, capture_here, look};
use snapfire_fsr_host::Host;

const PLAN: &str = "(plan 2)\n(route /\n  (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))\n";

fn app() -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-desktop-look-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(dir.join("generated/contracts")).unwrap();
  std::fs::write(dir.join("generated/plan.sexp"), PLAN).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), "[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"test-key\"\nttl = \"10m\"\nstore = \"cookie\"\n").unwrap();
  dir
}

/// A host listening as the server `fsr dev` starts for a window in another process.
fn attended(runtime: &tokio::runtime::Runtime) -> (Attended, std::net::SocketAddr) {
  let dir = app();
  let told = Attended::new(None, false);
  let host: Arc<Host> = Arc::new(Host::from(dir.join("fsr.common.toml")).unwrap().attended(told.clone()).build().unwrap());
  let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
  let address = listener.local_addr().unwrap();
  runtime.spawn(host.serve_until(listener, std::future::pending::<()>()));
  (told, address)
}

/// A request to the host as the window makes it, with its token, answered with its status.
fn post(address: std::net::SocketAddr, token: &str, path: &str, body: &[u8]) -> u16 {
  let mut stream = TcpStream::connect(address).unwrap();
  stream.write_all(format!("POST {path} HTTP/1.1\r\nHost: localhost\r\nx-fsr-window: {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes()).unwrap();
  stream.write_all(body).unwrap();
  let mut answer = String::new();
  let _ = stream.read_to_string(&mut answer);
  answer.split_whitespace().nth(1).and_then(|status| status.parse().ok()).unwrap_or(0)
}

#[test]
fn the_window_is_looked_at_in_its_own_process_and_from_the_host_dev_starts_for_it() {
  let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();

  let nothing = runtime.block_on(look(None)).unwrap_err();
  assert!(nothing.contains("no window"), "with no window there is nothing to look at: {nothing}");

  let captured = Arc::new(AtomicUsize::new(0));
  let fake = |captured: Arc<AtomicUsize>| {
    move |script: Option<String>, reply: snapfire_fsr_host::window::Reply| {
      captured.fetch_add(1, Ordering::SeqCst);
      reply(Ok(Look { picture: vec![7, 7], width: 320.0, height: 200.0, page: script.unwrap_or_default() }));
    }
  };
  let here = capture_here(fake(captured.clone()));
  let seen = runtime.block_on(look(Some("document.title"))).unwrap();
  assert_eq!(seen, Look { picture: vec![7, 7], width: 320.0, height: 200.0, page: "document.title".into() }, "the window in this process answers");
  assert_eq!(captured.load(Ordering::SeqCst), 1);
  drop(here);
  assert!(runtime.block_on(look(None)).unwrap_err().contains("no window"), "a closed window is not looked at");

  let (told, address) = attended(&runtime);
  let mut scripts = TcpStream::connect(address).unwrap();
  scripts.write_all(format!("GET /__fsr/window/scripts HTTP/1.1\r\nHost: localhost\r\nx-fsr-window: {}\r\nConnection: close\r\n\r\n", told.token).as_bytes()).unwrap();
  scripts.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
  let mut scripts = BufReader::new(scripts);
  let mut header = String::new();
  while header != "\r\n" {
    header.clear();
    scripts.read_line(&mut header).unwrap();
  }
  let asked = runtime.spawn(look(Some("document.title")));
  let until = Instant::now() + Duration::from_secs(10);
  let request = loop {
    assert!(Instant::now() < until, "the host asks the window for a look on the scripts stream");
    let mut line = String::new();
    scripts.read_line(&mut line).unwrap();
    if let Some(at) = line.find("\u{1}look ") {
      break serde_json::from_str::<serde_json::Value>(line[at + 6..].trim_end()).unwrap();
    }
  };
  assert_eq!(request["script"], "document.title", "{request}");
  let mut packed = serde_json::json!({ "id": request["id"], "width": 800.0, "height": 600.0, "page": "Home" }).to_string().into_bytes();
  packed.push(b'\n');
  packed.extend_from_slice(b"PNGBYTES");
  assert_eq!(post(address, &told.token, "/__fsr/window/looked", &packed), 204);
  let seen = runtime.block_on(asked).unwrap().unwrap();
  assert_eq!(seen, Look { picture: b"PNGBYTES".to_vec(), width: 800.0, height: 600.0, page: "Home".into() });

  let here = capture_here(fake(captured.clone()));
  let relay = told.relay(address.to_string());
  let handler = relay.handler();
  let pushes = handler.pushes(|_| {}).expect("a relay carries its window's pushes");
  drop(scripts);
  let until = Instant::now() + Duration::from_secs(10);
  let through = loop {
    assert!(Instant::now() < until, "the window answers through the relay once its stream is open");
    if let Ok(answered) = runtime.block_on(async { tokio::time::timeout(Duration::from_millis(500), look(Some("document.title"))).await }) {
      break answered.unwrap();
    }
  };
  assert_eq!(through, Look { picture: vec![7, 7], width: 320.0, height: 200.0, page: "document.title".into() }, "the window process answers with its own picture");
  assert!(captured.load(Ordering::SeqCst) >= 2, "the window's capture took it");
  drop(pushes);

  let before = captured.load(Ordering::SeqCst);
  let looks = told.relay(address.to_string()).looks();
  let until = Instant::now() + Duration::from_secs(10);
  let over_http = loop {
    assert!(Instant::now() < until, "a window whose page comes over HTTP answers looks once it reads the stream");
    if let Ok(answered) = runtime.block_on(async { tokio::time::timeout(Duration::from_millis(500), look(None)).await }) {
      break answered.unwrap();
    }
  };
  assert_eq!(over_http, Look { picture: vec![7, 7], width: 320.0, height: 200.0, page: String::new() });
  assert!(captured.load(Ordering::SeqCst) > before);
  drop(looks);
  drop(here);
}
