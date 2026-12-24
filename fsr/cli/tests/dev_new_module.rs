//! `fsr dev` compiles a module added while it runs once a browser module starts importing it.
#![cfg(unix)]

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

fn answers(port: u16) -> bool {
  use std::io::{Read, Write};
  let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", port)) else { return false };
  let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
  if write!(stream, "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").is_err() {
    return false;
  }
  let mut bytes = Vec::new();
  stream.read_to_end(&mut bytes).is_ok() && bytes.starts_with(b"HTTP/1.1 200")
}

/// Waits up to thirty seconds for `fsr dev` to have started `builds` builds after the first.
fn await_build(log: &Path, builds: usize) {
  let until = Instant::now() + Duration::from_secs(30);
  while std::fs::read_to_string(log).unwrap_or_default().matches("dev: changed").count() < builds {
    assert!(Instant::now() < until, "fsr dev never started build {builds}:\n{}", std::fs::read_to_string(log).unwrap_or_default());
    std::thread::sleep(Duration::from_millis(20));
  }
}

#[test]
fn a_module_added_while_dev_runs_is_compiled_once_a_browser_module_imports_it() {
  let scratch = Scratch::new("cli-dev-new-module");
  let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
  let root = project(&scratch, port);
  let app = root.join("app");
  let log = scratch.join("dev.log");
  let snapfire = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
  let path = format!("{}:{}", snapfire.display(), std::env::var("PATH").unwrap_or_default());
  let out = std::fs::File::create(&log).unwrap();
  let _dev = Dev(
    Command::new(env!("CARGO_BIN_EXE_fsr"))
      .arg("dev")
      .arg("--verbose")
      .arg("--no-typecheck")
      .arg(&app)
      .env("PATH", path)
      .stdout(out.try_clone().unwrap())
      .stderr(out)
      .spawn()
      .unwrap(),
  );
  let until = Instant::now() + Duration::from_secs(60);
  while !answers(port) {
    assert!(Instant::now() < until, "the app never answered");
    std::thread::sleep(Duration::from_millis(100));
  }

  std::fs::write(app.join("src/marks.ts"), "export const marks = 42;\n").unwrap();
  await_build(&log, 1);
  std::thread::sleep(Duration::from_secs(2));

  let main = app.join("src/main.ts");
  let text = std::fs::read_to_string(&main).unwrap();
  std::fs::write(&main, format!("import {{ marks }} from \"./marks.js\";\n{text}console.log(marks);\n")).unwrap();
  await_build(&log, 2);

  let compiled = app.join("dist/src/marks.js");
  let until = Instant::now() + Duration::from_secs(30);
  loop {
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(!text.contains("resolves to nothing"), "the new module was left out of the build:\n{text}");
    if compiled.is_file() {
      return;
    }
    assert!(Instant::now() < until, "the new module was never compiled:\n{text}");
    std::thread::sleep(Duration::from_millis(50));
  }
}
