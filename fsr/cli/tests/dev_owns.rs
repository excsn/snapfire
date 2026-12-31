//! Whatever `fsr dev` started stops with it: each kind of process it starts, each ignoring the signals that ask it to stop and the pipe that closes, against each way `fsr dev` ends.
#![cfg(unix)]

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_test_internal::Scratch;

const SIGNALS: [&str; 4] = ["INT", "TERM", "HUP", "KILL"];

/// How long everything has to be gone after `fsr dev` was told to stop.
const WITHIN: Duration = Duration::from_secs(20);

/// Rust that ignores SIGHUP, SIGINT and SIGTERM and writes this process's id under `MARKS`.
const STUBBORN: &str = r#"
extern "C" { fn signal(signal: i32, handler: usize) -> usize; }
fn stubborn() {
  for number in [1, 2, 15] { unsafe { signal(number, 1); } }
  std::fs::write(format!("MARKS/{}", std::process::id()), "").unwrap();
}
fn forever() -> ! { loop { std::thread::sleep(std::time::Duration::from_secs(1)); } }
"#;

struct Dev {
  child: Child,
  marks: PathBuf,
  log: PathBuf,
}

impl Drop for Dev {
  fn drop(&mut self) {
    let _ = self.child.kill();
    let _ = self.child.wait();
    for pid in self.marked() {
      kill("KILL", pid);
    }
  }
}

impl Dev {
  fn marked(&self) -> Vec<u32> {
    std::fs::read_dir(&self.marks).unwrap().flatten().filter_map(|entry| entry.file_name().to_str()?.parse().ok()).collect()
  }

  fn log(&self) -> String {
    std::fs::read_to_string(&self.log).unwrap_or_default()
  }
}

fn kill(signal: &str, pid: u32) -> bool {
  Command::new("kill").args([&format!("-{signal}"), &pid.to_string()]).stderr(Stdio::null()).status().unwrap().success()
}

fn alive(pid: u32) -> bool {
  let state = Command::new("ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().unwrap();
  let state = String::from_utf8_lossy(&state.stdout).trim().to_owned();
  !state.is_empty() && !state.starts_with('Z')
}

/// Every process under `root`, however deep.
fn descendants(root: u32) -> Vec<u32> {
  let table = Command::new("ps").args(["-axo", "pid=,ppid="]).output().unwrap();
  let rows: Vec<(u32, u32)> = String::from_utf8_lossy(&table.stdout)
    .lines()
    .filter_map(|line| {
      let mut fields = line.split_whitespace();
      Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
    })
    .collect();
  let mut found = vec![root];
  let mut at = 0;
  while at < found.len() {
    let parent = found[at];
    found.extend(rows.iter().filter(|(_, ppid)| *ppid == parent).map(|(pid, _)| *pid));
    at += 1;
  }
  found.remove(0);
  found
}

fn answers(port: u16) -> bool {
  let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", port)) else { return false };
  let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
  let _ = write!(stream, "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
  let mut bytes = Vec::new();
  stream.read_to_end(&mut bytes).is_ok() && bytes.starts_with(b"HTTP/1.1 200")
}

struct Case<'a> {
  root: &'a Path,
  marks: &'a Path,
  bin: &'a Path,
  port: u16,
}

impl Case<'_> {
  fn code(&self, text: &str) -> String {
    format!("{STUBBORN}{text}").replace("MARKS", &self.marks.display().to_string()).replace("PORT", &self.port.to_string())
  }

  fn krate(&self, dir: &str, name: &str, main: &str) {
    let dir = self.root.join(dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n")).unwrap();
    std::fs::write(dir.join("src/main.rs"), self.code(main)).unwrap();
  }

  fn program(&self, key: &str) {
    self.krate("prog", "prog", "fn main() {\n  stubborn();\n  if std::env::args().nth(1).is_none() {\n    let _held = std::process::Command::new(std::env::current_exe().unwrap()).arg(\"below\").spawn().unwrap();\n    forever();\n  }\n  forever();\n}\n");
    let config = self.root.join("config/fsr.common.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("[build]\n{key} = [\"prog\"]\n\n{text}")).unwrap();
  }

  /// A `tool` ahead of the real one on `PATH` that answers `--version` as the real one does and otherwise never says anything.
  fn mute(&self, tool: &str) {
    let real = search().split(':').map(|dir| Path::new(dir).join(tool)).find(|path| path.is_file()).unwrap_or_else(|| panic!("a {tool} on PATH"));
    let script = self.bin.join(tool);
    std::fs::write(&script, format!("#!/bin/sh\nif [ \"$1\" = --version ]; then exec '{}' --version; fi\ntrap '' HUP INT TERM\n: > '{}'/$$\nwhile :; do sleep 1; done\n", real.display(), self.marks.display())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
  }
}

fn search() -> String {
  let snapfire = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
  format!("{}:{}", snapfire.display(), std::env::var("PATH").unwrap_or_default())
}

/// Runs `fsr dev` over an application `prepare` gave a process that will not stop, waits for `wanted` of them to run, sends the signal and names what is left.
fn left_by(signal: &str, wanted: usize, typecheck: bool, prepare: &(dyn Fn(&Case) + Sync)) -> Option<String> {
  let scratch = Scratch::new("cli-dev-owns");
  let root = scratch.join("project");
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap();
  let mut lines: Vec<String> = text.lines().filter(|line| !line.trim_start().starts_with("listen")).map(str::to_owned).collect();
  match lines.iter().position(|line| line.trim() == "[server]") {
    Some(at) => lines.insert(at + 1, format!("listen = \"127.0.0.1:{port}\"")),
    None => lines.push(format!("\n[server]\nlisten = \"127.0.0.1:{port}\"")),
  }
  std::fs::write(&config, lines.join("\n") + "\n").unwrap();
  let (marks, bin) = (scratch.join("marks"), scratch.join("bin"));
  std::fs::create_dir_all(&marks).unwrap();
  std::fs::create_dir_all(&bin).unwrap();
  prepare(&Case { root: &root, marks: &marks, bin: &bin, port });
  let log = scratch.join("dev.log");
  let out = std::fs::File::create(&log).unwrap();
  let mut command = Command::new(env!("CARGO_BIN_EXE_fsr"));
  command.arg("dev");
  if !typecheck {
    command.arg("--no-typecheck");
  }
  let child = command.arg(root.join("app")).env("PATH", format!("{}:{}", bin.display(), search())).stdin(Stdio::null()).stdout(out.try_clone().unwrap()).stderr(out).spawn().unwrap();
  let mut dev = Dev { child, marks, log };
  let until = Instant::now() + Duration::from_secs(120);
  while dev.marked().len() < wanted {
    if let Ok(Some(status)) = dev.child.try_wait() {
      return Some(format!("fsr dev ended with {status} before the process ran:\n{}", dev.log()));
    }
    if Instant::now() > until {
      return Some(format!("the process never ran:\n{}", dev.log()));
    }
    std::thread::sleep(Duration::from_millis(50));
  }
  let mut started = descendants(dev.child.id());
  started.extend(dev.marked());
  started.sort();
  started.dedup();
  kill(signal, dev.child.id());
  let until = Instant::now() + WITHIN;
  let mut ended = false;
  while Instant::now() < until {
    ended = ended || matches!(dev.child.try_wait(), Ok(Some(_)));
    if ended && !started.iter().any(|pid| alive(*pid)) {
      break;
    }
    std::thread::sleep(Duration::from_millis(50));
  }
  let left: Vec<String> = started
    .iter()
    .filter(|pid| alive(**pid))
    .map(|pid| String::from_utf8_lossy(&Command::new("ps").args(["-o", "pid=,command=", "-p", &pid.to_string()]).output().unwrap().stdout).trim().to_owned())
    .collect();
  match (ended, left.is_empty()) {
    (true, true) if answers(port) => Some("the port still answers".to_owned()),
    (true, true) => None,
    _ => Some(format!("fsr dev {}, left running: {left:#?}", if ended { "ended" } else { "is still running" })),
  }
}

fn stops(wanted: usize, typecheck: bool, prepare: impl Fn(&Case) + Sync) {
  let prepare: &(dyn Fn(&Case) + Sync) = &prepare;
  let wrong: Vec<String> = std::thread::scope(|scope| {
    let runs: Vec<_> = SIGNALS.map(|signal| (signal, scope.spawn(move || left_by(signal, wanted, typecheck, prepare)))).into_iter().collect();
    runs.into_iter().filter_map(|(signal, run)| run.join().unwrap().map(|why| format!("SIG{signal}: {why}"))).collect()
  });
  assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const SERVER: &str = r#"
use std::io::{Read, Write};
fn main() {
  let listener = match std::env::var("FSR_LISTEN_FD").ok().and_then(|fd| fd.parse::<i32>().ok()) {
    Some(fd) => unsafe { <std::net::TcpListener as std::os::fd::FromRawFd>::from_raw_fd(fd) },
    None => std::net::TcpListener::bind("127.0.0.1:PORT").unwrap(),
  };
  stubborn();
  for stream in listener.incoming() {
    let Ok(mut stream) = stream else { continue };
    let _ = stream.read(&mut [0u8; 4096]);
    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
  }
  forever();
}
"#;

#[test]
fn a_server_that_ignores_its_lifeline_stops_with_fsr_dev() {
  stops(1, false, |case| case.krate("", "own_server", SERVER));
}

#[test]
fn a_program_run_before_the_build_and_what_it_started_stop_with_fsr_dev() {
  stops(2, false, |case| case.program("before"));
}

#[test]
fn a_program_run_after_the_build_and_what_it_started_stop_with_fsr_dev() {
  stops(2, false, |case| case.program("after"));
}

#[test]
fn a_cargo_build_and_the_build_script_it_runs_stop_with_fsr_dev() {
  stops(1, false, |case| {
    case.krate("", "own_server", "fn main() {\n  stubborn();\n  forever();\n}\n");
    std::fs::write(case.root.join("build.rs"), case.code("fn main() {\n  stubborn();\n  forever();\n}\n")).unwrap();
  });
}

#[test]
fn a_compiler_that_never_answers_stops_with_fsr_dev() {
  stops(1, false, |case| case.mute("snapfirec"));
}

#[test]
fn a_type_checker_that_never_answers_stops_with_fsr_dev() {
  stops(1, true, |case| case.mute("snapfiretc"));
}

#[test]
fn a_compiler_plugin_that_never_answers_stops_with_fsr_dev() {
  stops(1, false, |case| {
    case.mute("snapfirec-vue");
    std::fs::create_dir_all(case.root.join("app/src")).unwrap();
    std::fs::write(case.root.join("app/src/Note.vue"), "<template><p>a</p></template>\n").unwrap();
    std::fs::write(case.root.join("app/routes/page.tsx"), "import { Island } from \"@snapfire/fsr/template\";\nimport Note from \"@src/Note.vue\";\n\nexport default function Page() {\n  return <Island when=\"load\"><Note /></Island>;\n}\n").unwrap();
  });
}
