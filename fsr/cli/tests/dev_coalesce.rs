//! An edit to the project's Rust that lands while cargo builds is built before the host restarts, so one burst of edits restarts the host once.
#![cfg(unix)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use snapfire_fsr_cli::new::{NewOptions, create};
use snapfire_fsr_test_internal::Scratch;

const MAIN: &str = r#"use std::io::{Read, Write};

const MARK: &str = "one";

fn main() {
  if std::env::var_os("FSR_HOST_LIFELINE").is_some_and(|value| !value.is_empty()) {
    std::thread::spawn(|| {
      let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
      std::process::exit(0);
    });
  }
  let listener = std::net::TcpListener::bind("127.0.0.1:PORT").unwrap();
  let mut starts = std::fs::OpenOptions::new().create(true).append(true).open("STARTS").unwrap();
  writeln!(starts, "start {MARK}").unwrap();
  for stream in listener.incoming() {
    let mut stream = stream.unwrap();
    let mut request = [0u8; 1024];
    let _ = stream.read(&mut request);
    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{MARK}", MARK.len());
  }
}
"#;

/// Makes every build of the crate take long enough for an edit to land in the middle of it.
const BUILD: &str = "fn main() {\n  std::thread::sleep(std::time::Duration::from_secs(3));\n}\n";

fn project(scratch: &Scratch, port: u16) -> (PathBuf, PathBuf) {
  let root = scratch.join("project");
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let starts = scratch.join("starts.txt");
  std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"coalesce\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[workspace]\n").unwrap();
  std::fs::write(root.join("build.rs"), BUILD).unwrap();
  std::fs::create_dir_all(root.join("src")).unwrap();
  std::fs::write(root.join("src/main.rs"), main(port, &starts, "one")).unwrap();
  (root, starts)
}

fn main(port: u16, starts: &Path, mark: &str) -> String {
  MAIN.replace("PORT", &port.to_string()).replace("STARTS", &starts.display().to_string()).replace("\"one\"", &format!("{mark:?}"))
}

struct Dev(Child);

impl Drop for Dev {
  fn drop(&mut self) {
    let _ = self.0.kill();
    let _ = self.0.wait();
  }
}

fn answer(port: u16) -> Option<String> {
  let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
  stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
  write!(stream, "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").ok()?;
  let mut bytes = Vec::new();
  stream.read_to_end(&mut bytes).ok()?;
  Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn await_mark(port: u16, mark: &str, within: Duration, log: &Path) {
  let until = Instant::now() + within;
  let mut last = None;
  while Instant::now() < until {
    last = answer(port);
    if last.as_deref().is_some_and(|text| text.ends_with(mark)) {
      return;
    }
    std::thread::sleep(Duration::from_millis(100));
  }
  panic!("the host never answered {mark:?}: {last:?}\n{}", std::fs::read_to_string(log).unwrap_or_default());
}

/// Waits until `needle` occurs `count` times in the dev log.
fn await_log(log: &Path, needle: &str, count: usize, within: Duration) {
  let until = Instant::now() + within;
  while Instant::now() < until {
    if std::fs::read_to_string(log).is_ok_and(|text| text.matches(needle).count() >= count) {
      return;
    }
    std::thread::sleep(Duration::from_millis(50));
  }
  panic!("the dev log never held {needle:?} {count} times:\n{}", std::fs::read_to_string(log).unwrap_or_default());
}

#[test]
fn an_edit_made_while_cargo_builds_is_built_before_the_one_restart() {
  let scratch = Scratch::new("cli-dev-coalesce");
  let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
  let (root, starts) = project(&scratch, port);
  let snapfire = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
  let path = format!("{}:{}", snapfire.display(), std::env::var("PATH").unwrap_or_default());
  let log = scratch.join("dev.log");
  let out = std::fs::File::create(&log).unwrap();
  let _dev = Dev(
    Command::new(env!("CARGO_BIN_EXE_fsr"))
      .arg("dev")
      .arg("--no-typecheck")
      .arg(root.join("app"))
      .env("PATH", path)
      .env("CARGO_TARGET_DIR", std::env::temp_dir().join("fsr-cli-dev-coalesce-target"))
      .stdout(Stdio::from(out.try_clone().unwrap()))
      .stderr(Stdio::from(out))
      .spawn()
      .unwrap(),
  );
  await_mark(port, "one", Duration::from_secs(300), &log);
  std::fs::write(root.join("src/main.rs"), main(port, &starts, "two")).unwrap();
  await_log(&log, "Compiling coalesce", 2, Duration::from_secs(120));
  std::fs::write(root.join("src/main.rs"), main(port, &starts, "three")).unwrap();
  await_mark(port, "three", Duration::from_secs(300), &log);
  std::thread::sleep(Duration::from_secs(5));
  assert_eq!(std::fs::read_to_string(&starts).unwrap(), "start one\nstart three\n");
}
