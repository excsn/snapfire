//! `fsr dev` builds every save of a source file, even when each save lands while the previous one builds.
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

fn body(port: u16) -> Option<String> {
  let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
  stream.set_read_timeout(Some(Duration::from_secs(30))).ok()?;
  write!(stream, "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").ok()?;
  let mut bytes = Vec::new();
  stream.read_to_end(&mut bytes).ok()?;
  let text = String::from_utf8_lossy(&bytes).into_owned();
  text.starts_with("HTTP/1.1 200").then_some(text)
}

fn save(root: &Path, version: u32) {
  let page = root.join("app/routes/page.tsx");
  let text = std::fs::read_to_string(&page).unwrap();
  let start = text.find("<p>").unwrap();
  let end = start + text[start..].find("</p>").unwrap() + "</p>".len();
  std::fs::write(&page, format!("{}<p>save v{version}</p>{}", &text[..start], &text[end..])).unwrap();
}

/// A `snapfirec` ahead of the first one on `path` that holds each batch `fsr dev` sends for half a second, so a save made 50 ms into a build always lands during it.
fn slow_snapfirec(scratch: &Scratch, path: &str) -> PathBuf {
  use std::os::unix::fs::PermissionsExt;
  let dir = scratch.join("slow");
  std::fs::create_dir_all(&dir).unwrap();
  let script = dir.join("snapfirec");
  let real = path.split(':').map(|dir| Path::new(dir).join("snapfirec")).find(|candidate| candidate.is_file()).expect("a snapfirec on PATH");
  std::fs::write(&script, format!("#!/bin/sh\nwhile IFS= read -r line; do\n  [ -z \"$line\" ] && sleep 0.5\n  printf '%s\\n' \"$line\"\ndone | exec '{}' \"$@\"\n", real.display())).unwrap();
  std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
  dir
}

/// Waits for `fsr dev` to have started `builds` builds after the first, failing after a minute.
fn await_build(log: &Path, builds: usize) {
  let until = Instant::now() + Duration::from_secs(60);
  while std::fs::read_to_string(log).unwrap_or_default().matches("dev: changed").count() < builds {
    assert!(Instant::now() < until, "fsr dev never started build {builds}:\n{}", std::fs::read_to_string(log).unwrap_or_default());
    std::thread::sleep(Duration::from_millis(5));
  }
}

#[test]
fn every_save_of_one_file_is_built_when_each_lands_during_the_previous_build() {
  let scratch = Scratch::new("cli-dev-saves");
  let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
  let root = project(&scratch, port);
  let log = scratch.join("dev.log");
  let snapfire = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
  let path = format!("{}:{}", snapfire.display(), std::env::var("PATH").unwrap_or_default());
  let path = format!("{}:{path}", slow_snapfirec(&scratch, &path).display());
  let out = std::fs::File::create(&log).unwrap();
  let _dev = Dev(
    Command::new(env!("CARGO_BIN_EXE_fsr"))
      .arg("dev")
      .arg("--verbose")
      .arg("--no-typecheck")
      .arg(root.join("app"))
      .env("PATH", path)
      .stdout(out.try_clone().unwrap())
      .stderr(out)
      .spawn()
      .unwrap(),
  );
  let until = Instant::now() + Duration::from_secs(30);
  while body(port).is_none() {
    assert!(Instant::now() < until, "the app never answered");
    std::thread::sleep(Duration::from_millis(100));
  }

  save(&root, 1);
  for version in 2..=4 {
    await_build(&log, version as usize - 1);
    std::thread::sleep(Duration::from_millis(50));
    save(&root, version);
  }

  let until = Instant::now() + Duration::from_secs(60);
  let mut last = None;
  while Instant::now() < until {
    last = body(port);
    if last.as_deref().is_some_and(|text| text.contains("save v4")) {
      await_build(&log, 4);
      let text = std::fs::read_to_string(&log).unwrap_or_default();
      assert_eq!(text.matches("dev: changed").count(), 4, "each save is built:\n{text}");
      return;
    }
    std::thread::sleep(Duration::from_millis(100));
  }
  panic!("the last save was never served: {last:?}\n{}", std::fs::read_to_string(&log).unwrap_or_default());
}
