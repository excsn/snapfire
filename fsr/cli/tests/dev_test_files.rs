//! `fsr dev` typechecks a test file again when it is saved, so the overlay shows its type errors and clears once they are fixed.
#![cfg(unix)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use snapfire_fsr_cli::new::{NewOptions, create};
use snapfire_fsr_test_internal::Scratch;

fn project(scratch: &Scratch, port: u16) -> PathBuf {
  let root = scratch.join("project");
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap();
  let mut lines: Vec<String> = text.lines().filter(|line| !line.trim_start().starts_with("listen")).map(str::to_owned).collect();
  match lines.iter().position(|line| line.trim() == "[server]") {
    Some(at) => lines.insert(at + 1, format!("listen = \"127.0.0.1:{port}\"")),
    None => lines.push(format!("\n[server]\nlisten = \"127.0.0.1:{port}\"")),
  }
  std::fs::write(&config, lines.join("\n") + "\n").unwrap();
  root
}

struct Dev(Child);

impl Drop for Dev {
  fn drop(&mut self) {
    let _ = self.0.kill();
    let _ = self.0.wait();
  }
}

fn start(scratch: &Scratch, app: &Path) -> (Dev, PathBuf) {
  let log = scratch.join("dev.log");
  let snapfire = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
  let path = format!("{}:{}", snapfire.display(), std::env::var("PATH").unwrap_or_default());
  let out = std::fs::File::create(&log).unwrap();
  let dev = Dev(Command::new(env!("CARGO_BIN_EXE_fsr")).arg("dev").arg("--verbose").arg(app).env("PATH", path).stdout(out.try_clone().unwrap()).stderr(out).spawn().unwrap());
  (dev, log)
}

/// The first event `/__fsr/events` sends a page that opens now, which carries the type errors the server was last told.
fn greeting(port: u16) -> Option<serde_json::Value> {
  let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
  stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
  write!(stream, "GET /__fsr/events HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").ok()?;
  let mut bytes = Vec::new();
  let mut buf = [0u8; 4096];
  loop {
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if let Some(at) = text.find("data:") {
      if let Some(end) = text[at..].find("\n\n") {
        return serde_json::from_str(text[at + "data:".len()..at + end].trim()).ok();
      }
    }
    let n = stream.read(&mut buf).ok()?;
    if n == 0 {
      return None;
    }
    bytes.extend_from_slice(&buf[..n]);
  }
}

/// Waits up to a minute for the greeting to satisfy `wanted`, then answers it.
fn await_greeting(port: u16, log: &Path, what: &str, wanted: impl Fn(&serde_json::Value) -> bool) -> serde_json::Value {
  let until = Instant::now() + Duration::from_secs(60);
  loop {
    if let Some(event) = greeting(port).filter(|event| wanted(event)) {
      return event;
    }
    assert!(Instant::now() < until, "{what}:\n{}", std::fs::read_to_string(log).unwrap_or_default());
    std::thread::sleep(Duration::from_millis(100));
  }
}

fn types(event: &serde_json::Value) -> &str {
  event["types"].as_str().unwrap_or_default()
}

#[test]
fn a_test_file_under_tests_is_typechecked_again_when_saved_and_its_errors_show_and_clear() {
  let scratch = Scratch::new("cli-dev-test-files-tests");
  let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
  let root = project(&scratch, port);
  let app = root.join("app");
  let test = app.join("tests/sum.test.ts");
  std::fs::create_dir_all(test.parent().unwrap()).unwrap();
  std::fs::write(&test, "export const sum: number = 1;\n").unwrap();
  let (_dev, log) = start(&scratch, &app);

  let clean = await_greeting(port, &log, "the app never came up clean", |event| types(event).is_empty());
  std::fs::write(&test, "export const sum: number = \"one\";\n").unwrap();
  let broken = await_greeting(port, &log, "a type error saved in tests/sum.test.ts never reached the overlay", |event| types(event).contains("sum.test.ts"));
  assert_eq!(broken["generation"], clean["generation"], "a test file is not served, so the page is not reloaded for it");

  std::fs::write(&test, "export const sum: number = 1;\n").unwrap();
  await_greeting(port, &log, "the overlay kept the error after tests/sum.test.ts was fixed", |event| !types(event).contains("sum.test.ts"));
}

#[test]
fn a_test_file_beside_a_route_is_typechecked_again_when_saved_and_a_fix_clears_its_errors() {
  let scratch = Scratch::new("cli-dev-test-files-routes");
  let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
  let root = project(&scratch, port);
  let app = root.join("app");
  let test = app.join("routes/loader.test.ts");
  std::fs::write(&test, "export const answer: number = \"forty-two\";\n").unwrap();
  let (_dev, log) = start(&scratch, &app);

  await_greeting(port, &log, "the error in routes/loader.test.ts never reached the overlay", |event| types(event).contains("loader.test.ts"));
  std::fs::write(&test, "export const answer: number = 42;\n").unwrap();
  await_greeting(port, &log, "the overlay kept the error after routes/loader.test.ts was fixed", |event| !types(event).contains("loader.test.ts"));
}
