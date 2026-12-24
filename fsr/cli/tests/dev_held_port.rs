//! `fsr dev` holds the server's port across a restart, so a request made while the server restarts waits for the new one instead of being refused.
#![cfg(unix)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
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

/// The status line of `GET /` or the error that stopped it.
fn get(port: u16) -> Result<String, std::io::Error> {
  let mut stream = std::net::TcpStream::connect(("127.0.0.1", port))?;
  stream.set_read_timeout(Some(Duration::from_secs(30)))?;
  write!(stream, "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")?;
  let mut bytes = Vec::new();
  stream.read_to_end(&mut bytes)?;
  Ok(String::from_utf8_lossy(&bytes).lines().next().unwrap_or_default().to_owned())
}

fn starts(log: &Path) -> usize {
  std::fs::read_to_string(log).unwrap_or_default().matches("dev: server started").count()
}

#[test]
fn a_request_made_while_the_server_restarts_is_answered_by_the_new_one() {
  let scratch = Scratch::new("cli-dev-held-port");
  let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
  let root = project(&scratch, port);
  let log = scratch.join("dev.log");
  let snapfire = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
  let path = format!("{}:{}", snapfire.display(), std::env::var("PATH").unwrap_or_default());
  let _dev = Dev(
    Command::new(env!("CARGO_BIN_EXE_fsr"))
      .arg("dev")
      .arg("--verbose")
      .arg("--no-typecheck")
      .arg(root.join("app"))
      .env("PATH", path)
      .stdout(std::fs::File::create(&log).unwrap())
      .stderr(Stdio::null())
      .spawn()
      .unwrap(),
  );
  let until = Instant::now() + Duration::from_secs(120);
  while !get(port).is_ok_and(|status| status.starts_with("HTTP/1.1 200")) {
    assert!(Instant::now() < until, "the app never answered");
    std::thread::sleep(Duration::from_millis(100));
  }
  assert_eq!(starts(&log), 1);

  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap();
  std::fs::write(&config, text + "# touched\n").unwrap();
  let until = Instant::now() + Duration::from_secs(60);
  let mut answers = Vec::new();
  let mut settled = None;
  loop {
    answers.push(get(port).map_err(|e| e.kind()));
    if starts(&log) == 2 && settled.is_none() {
      settled = Some(Instant::now() + Duration::from_secs(2));
    }
    if settled.is_some_and(|at| Instant::now() > at) {
      break;
    }
    assert!(Instant::now() < until, "the server never restarted: {}", std::fs::read_to_string(&log).unwrap_or_default());
    std::thread::sleep(Duration::from_millis(10));
  }
  let refused: Vec<_> = answers.iter().filter(|answer| !answer.as_ref().is_ok_and(|status| status.starts_with("HTTP/1.1 200"))).collect();
  assert!(refused.is_empty(), "{} of {} requests across the restart were not answered: {refused:?}", refused.len(), answers.len());
}
