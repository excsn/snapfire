//! A host built while its lifeline is set stops when the lifeline's write end closes.
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use snapfire_fsr_host::{Host, LIFELINE};
use snapfire_fsr_test_internal::Scratch;

/// Set on the copy of this test that plays the server: the directory holding its `fsr.common.toml`.
const SERVER: &str = "FSR_HOST_LIFELINE_TEST_SERVER";

const TEST: &str = "a_host_stops_when_its_lifeline_closes";

#[test]
fn a_host_stops_when_its_lifeline_closes() {
  if let Some(dir) = std::env::var_os(SERVER) {
    let _host = Host::from(Path::new(&dir).join("fsr.common.toml")).unwrap().build().unwrap();
    println!("built");
    loop {
      std::thread::sleep(Duration::from_secs(60));
    }
  }
  let scratch = Scratch::new("host-lifeline");
  let dir = scratch.join("app");
  std::fs::create_dir_all(dir.join("generated")).unwrap();
  let plan = snapfire_fsr_plan::Manifest::from_text(r#"(plan 2)
"#).unwrap();
  std::fs::write(dir.join("generated/plan.sexp"), plan.to_sexpr()).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), "[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n").unwrap();
  let mut server = Command::new(std::env::current_exe().unwrap())
    .args(["--exact", TEST, "--nocapture"])
    .env(SERVER, &dir)
    .env(LIFELINE, "1")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
  let stdout = BufReader::new(server.stdout.take().unwrap());
  let built = stdout.lines().map_while(Result::ok).any(|line| line == "built");
  assert!(built, "the server built its host: {:?}", server.wait());
  std::thread::sleep(Duration::from_millis(500));
  assert!(server.try_wait().unwrap().is_none(), "the server runs while its lifeline is held");
  drop(server.stdin.take());
  let until = Instant::now() + Duration::from_secs(10);
  while Instant::now() < until && server.try_wait().unwrap().is_none() {
    std::thread::sleep(Duration::from_millis(50));
  }
  let stopped = server.try_wait().unwrap();
  if stopped.is_none() {
    let _ = server.kill();
  }
  assert!(stopped.is_some(), "the server still runs after its lifeline closed");
}

/// Set on the copy of the grant test that plays the server.
const GRANTING: &str = "FSR_HOST_LIFELINE_TEST_GRANTING";

const GRANT_TEST: &str = "a_host_takes_a_grant_written_on_its_lifeline";

#[test]
fn a_host_takes_a_grant_written_on_its_lifeline() {
  use std::io::Write;
  if let Some(dir) = std::env::var_os(GRANTING) {
    let host = Host::from(Path::new(&dir).join("fsr.common.toml")).unwrap().build().unwrap();
    println!("built");
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
      if let Some(path) = host.file_grants().granted().first() {
        println!("granted {}", path.display());
        return;
      }
      std::thread::sleep(Duration::from_millis(20));
    }
    println!("nothing granted");
    return;
  }
  let scratch = Scratch::new("host-lifeline-grant");
  let dir = scratch.join("app");
  std::fs::create_dir_all(dir.join("generated")).unwrap();
  std::fs::write(dir.join("generated/plan.sexp"), snapfire_fsr_plan::Manifest::from_text("(plan 2)\n").unwrap().to_sexpr()).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), "[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n").unwrap();
  let picked = scratch.join("elsewhere/picked.md");
  std::fs::create_dir_all(picked.parent().unwrap()).unwrap();
  std::fs::write(&picked, "picked").unwrap();
  let mut server = Command::new(std::env::current_exe().unwrap())
    .args(["--exact", GRANT_TEST, "--nocapture"])
    .env(GRANTING, &dir)
    .env(LIFELINE, "1")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
  let mut lines = BufReader::new(server.stdout.take().unwrap()).lines().map_while(Result::ok);
  assert!(lines.any(|line| line == "built"), "the server built its host");
  let mut stdin = server.stdin.take().unwrap();
  stdin.write_all(snapfire_fsr_host::grant_line(&picked, true).as_bytes()).unwrap();
  stdin.flush().unwrap();
  let heard = lines.find(|line| line.starts_with("granted") || line == "nothing granted").unwrap_or_default();
  let _ = server.wait();
  assert_eq!(heard, format!("granted {}", picked.canonicalize().unwrap().display()));
}
