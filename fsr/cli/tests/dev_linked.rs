//! `fsr dev` takes a `#[service]` contract from the binary it builds, and an edit to a crate the service's records live in retypes the application.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use snapfire_fsr_cli::new::{NewOptions, create};
use snapfire_fsr_test_internal::Scratch;

const FSR: &str = env!("CARGO_MANIFEST_DIR");

fn deps() -> String {
  ["core", "macros", "runtime", "service"]
    .iter()
    .map(|name| format!("snapfire_fsr_{name} = {{ path = {:?} }}\n", Path::new(FSR).join("..").join(name).canonicalize().unwrap().display().to_string()))
    .collect::<String>()
    + "futures-util = \"0.3\"\n"
}

const DOMAIN: &str = "use snapfire_fsr_macros::Record;\n\n#[derive(Record)]\npub struct Task {\n  pub title: String,\n}\n";

const MAIN: &str = r#"use std::io::{Read, Write};
use std::sync::Arc;

use domain::Task;
use snapfire_fsr_macros::service;

#[derive(Clone)]
pub struct Views;

#[service]
impl Views {
  pub fn tasks(&self) -> Vec<Task> {
    Vec::new()
  }
}

fn main() {
  let _ = snapfire_fsr_service::Services::builder().transport("views", Arc::new(Views)).build();
  if std::env::var_os("FSR_HOST_LIFELINE").is_some_and(|value| !value.is_empty()) {
    std::thread::spawn(|| {
      let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
      std::process::exit(0);
    });
  }
  let listener = std::net::TcpListener::bind("127.0.0.1:PORT").unwrap();
  for stream in listener.incoming() {
    let mut stream = stream.unwrap();
    let mut request = [0u8; 1024];
    let _ = stream.read(&mut request);
    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
  }
}
"#;

fn project(scratch: &Scratch, port: u16) -> PathBuf {
  let root = scratch.join("project");
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let files = [
    ("Cargo.toml", format!("[package]\nname = \"views\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[workspace]\nmembers = [\"domain\"]\n\n[dependencies]\ndomain = {{ path = \"domain\" }}\n{}", deps())),
    ("src/main.rs", MAIN.replace("PORT", &port.to_string())),
    ("domain/Cargo.toml", format!("[package]\nname = \"domain\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[dependencies]\n{}", deps())),
    ("domain/src/lib.rs", DOMAIN.to_owned()),
  ];
  for (rel, text) in files {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  std::fs::copy(Path::new(FSR).join("../Cargo.lock"), root.join("Cargo.lock")).unwrap();
  root
}

struct Dev(Child);

impl Drop for Dev {
  fn drop(&mut self) {
    let _ = self.0.kill();
    let _ = self.0.wait();
  }
}

fn wait_for(path: &Path, text: &str, within: Duration) -> String {
  let started = Instant::now();
  loop {
    let found = std::fs::read_to_string(path).unwrap_or_default();
    if found.contains(text) {
      return found;
    }
    assert!(started.elapsed() < within, "no {text:?} in {} after {within:?}: {found}", path.display());
    std::thread::sleep(Duration::from_millis(100));
  }
}

#[test]
fn an_edit_to_the_crate_a_record_lives_in_retypes_the_application() {
  let scratch = Scratch::new("cli-dev-linked");
  let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
  let root = project(&scratch, port);
  let snapfire = Path::new(FSR).join("../../target/debug");
  let path = format!("{}:{}", snapfire.display(), std::env::var("PATH").unwrap_or_default());
  let _dev = Dev(
    Command::new(env!("CARGO_BIN_EXE_fsr"))
      .arg("dev")
      .arg("--no-typecheck")
      .arg(root.join("app"))
      .env("PATH", path)
      .env("CARGO_TARGET_DIR", std::env::temp_dir().join("fsr-cli-dev-linked-target"))
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .spawn()
      .unwrap(),
  );
  let declarations = root.join("app/generated/services.d.ts");
  wait_for(&declarations, "export interface Task {\n  title: string;\n}", Duration::from_secs(300));
  std::fs::write(root.join("domain/src/lib.rs"), DOMAIN.replace("  pub title: String,\n", "  pub title: String,\n  pub done: bool,\n")).unwrap();
  wait_for(&declarations, "  done: boolean;", Duration::from_secs(300));
}
