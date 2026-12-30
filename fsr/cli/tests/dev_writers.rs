//! `fsr dev` stops on a path only when a writer it runs keeps rewriting it: a `[build]` program or the server it restarts. A person's saves are built however often they land while a build runs.
#![cfg(unix)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use snapfire_fsr_cli::new::{create, NewOptions, SiteScaffold};
use snapfire_fsr_test_internal::Scratch;

/// The line `fsr dev` prints when it stops rebuilding on a path.
const STOPPED: &str = "changed during each of the last";

fn listen_on(config: &Path, port: u16) {
  let text = std::fs::read_to_string(config).unwrap();
  let mut lines: Vec<String> = text.lines().filter(|line| !line.trim_start().starts_with("listen")).map(str::to_owned).collect();
  match lines.iter().position(|line| line.trim() == "[server]") {
    Some(at) => lines.insert(at + 1, format!("listen = \"127.0.0.1:{port}\"")),
    None => lines.push(format!("\n[server]\nlisten = \"127.0.0.1:{port}\"")),
  }
  std::fs::write(config, lines.join("\n") + "\n").unwrap();
}

fn free_port() -> u16 {
  std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// A `[build] <key>` program at `root/prog` whose `main` is `body`.
fn program(root: &Path, key: &str, body: &str) {
  std::fs::create_dir_all(root.join("prog/src")).unwrap();
  std::fs::write(root.join("prog/Cargo.toml"), "[package]\nname = \"prog\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n").unwrap();
  std::fs::write(root.join("prog/src/main.rs"), format!("fn main() {{\n{body}\n}}\n")).unwrap();
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap();
  std::fs::write(&config, format!("[build]\n{key} = [\"prog\"]\n\n{text}")).unwrap();
}

struct Dev(Child, PathBuf);

impl Drop for Dev {
  fn drop(&mut self) {
    let _ = self.0.kill();
    let _ = self.0.wait();
  }
}

impl Dev {
  fn start(scratch: &Scratch, app: &Path) -> Self {
    Self::start_with(scratch, app, &path())
  }

  fn start_with(scratch: &Scratch, app: &Path, path: &str) -> Self {
    let log = scratch.join("dev.log");
    let out = std::fs::File::create(&log).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_fsr")).arg("dev").arg("--verbose").arg("--no-typecheck").arg(app).env("PATH", path).stdout(out.try_clone().unwrap()).stderr(out).spawn().unwrap();
    Self(child, log)
  }

  fn log(&self) -> String {
    std::fs::read_to_string(&self.1).unwrap_or_default()
  }

  /// Waits up to a minute for the log to satisfy `wanted`.
  fn await_log(&self, what: &str, wanted: impl Fn(&str) -> bool) {
    let until = Instant::now() + Duration::from_secs(60);
    while !wanted(&self.log()) {
      assert!(Instant::now() < until, "{what}:\n{}", self.log());
      std::thread::sleep(Duration::from_millis(20));
    }
  }
}

fn path() -> String {
  let snapfire = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
  format!("{}:{}", snapfire.display(), std::env::var("PATH").unwrap_or_default())
}

/// A `snapfirec` ahead of the real one on `path` that holds each batch `fsr dev` sends for a second and a half, adding a line to `held` as it starts holding, so a save made once the line is there lands while the build compiles.
fn holding_snapfirec(scratch: &Scratch, path: &str, held: &Path) -> PathBuf {
  use std::os::unix::fs::PermissionsExt;
  let dir = scratch.join("holding");
  std::fs::create_dir_all(&dir).unwrap();
  let script = dir.join("snapfirec");
  let real = path.split(':').map(|dir| Path::new(dir).join("snapfirec")).find(|candidate| candidate.is_file()).expect("a snapfirec on PATH");
  std::fs::write(&script, format!("#!/bin/sh\nwhile IFS= read -r line; do\n  if [ -z \"$line\" ]; then echo held >> '{}'; sleep 1.5; fi\n  printf '%s\\n' \"$line\"\ndone | exec '{}' \"$@\"\n", held.display(), real.display())).unwrap();
  std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
  dir
}

fn get(port: u16, path: &str) -> Option<String> {
  let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
  stream.set_read_timeout(Some(Duration::from_secs(30))).ok()?;
  write!(stream, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").ok()?;
  let mut bytes = Vec::new();
  stream.read_to_end(&mut bytes).ok()?;
  let text = String::from_utf8_lossy(&bytes).into_owned();
  text.starts_with("HTTP/1.1 200").then_some(text)
}

/// Saves a file outside the loop and checks that between the stop and that save's build no writer ran again: no `[build]` program and no server start.
fn assert_stopped_on(dev: &Dev, looped: &str, sentinel: &Path) {
  dev.await_log(&format!("fsr dev never stopped rebuilding on {looped}"), |log| log.lines().any(|line| line.contains(STOPPED) && line.contains(looped)));
  std::fs::write(sentinel, "export const sentinel = 1;\n").unwrap();
  let name = sentinel.file_name().unwrap().to_string_lossy().into_owned();
  dev.await_log("the save made after the stop was never built", |log| log.lines().any(|line| line.starts_with("dev: changed") && line.contains(&name)));
  let log = dev.log();
  let stopped = log.lines().position(|line| line.contains(STOPPED)).unwrap();
  let between: Vec<&str> = log.lines().skip(stopped + 1).take_while(|line| !(line.starts_with("dev: changed") && line.contains(&name))).collect();
  let writers: Vec<&&str> = between.iter().filter(|line| line.starts_with("before ") || line.starts_with("after ") || line.starts_with("dev: server started")).collect();
  assert!(writers.is_empty(), "a writer ran again after the stop on {looped}: {writers:?}\n{log}");
}

#[test]
fn every_save_of_a_mounted_site_s_importer_landing_while_it_compiles_behind_build_programs_is_built_and_served() {
  let scratch = Scratch::new("cli-dev-writers-saves");
  let port = free_port();
  let shell = scratch.join("shell");
  let site = scratch.join("site");
  create(&shell, NewOptions::default().fetch(false).shell(true)).unwrap();
  create(&site, NewOptions::default().fetch(false).site(Some(SiteScaffold::new("/docs".to_owned()).into(Some(shell.clone()))))).unwrap();
  listen_on(&shell.join("config/fsr.common.toml"), port);
  listen_on(&site.join("config/fsr.common.toml"), free_port());
  program(&shell, "before", "");
  let app = site.join("app");
  for n in 1..=5 {
    std::fs::write(app.join(format!("src/m{n}.ts")), format!("export const m{n} = \"mark-{n}\";\n")).unwrap();
  }
  let held = scratch.join("held.txt");
  let path = path();
  let path = format!("{}:{path}", holding_snapfirec(&scratch, &path, &held).display());
  let dev = Dev::start_with(&scratch, &shell.join("app"), &path);
  let until = Instant::now() + Duration::from_secs(90);
  while get(port, "/docs/").is_none() {
    assert!(Instant::now() < until, "the site never answered under the shell:\n{}", dev.log());
    std::thread::sleep(Duration::from_millis(100));
  }

  let main = app.join("src/main.ts");
  let base = std::fs::read_to_string(&main).unwrap();
  let holds = || std::fs::read_to_string(&held).unwrap_or_default().lines().count();
  for n in 1..=5 {
    let before = holds();
    std::fs::write(&main, format!("import {{ m{n} }} from \"./m{n}.js\";\n{base}console.log(m{n});\n")).unwrap();
    if n < 5 {
      let until = Instant::now() + Duration::from_secs(60);
      while holds() <= before {
        assert!(Instant::now() < until, "save {n} never reached the compiler:\n{}", dev.log());
        std::thread::sleep(Duration::from_millis(10));
      }
    }
  }

  let until = Instant::now() + Duration::from_secs(30);
  loop {
    let served = get(port, "/docs/static/js/app/src/main.js");
    if served.as_deref().is_some_and(|text| text.contains("./m5.js") && !text.contains("./m4.js")) {
      assert!(!dev.log().contains(STOPPED), "a person's saves were taken for a writer's:\n{}", dev.log());
      return;
    }
    assert!(Instant::now() < until, "the last save was never served: {served:?}\n{}", dev.log());
    std::thread::sleep(Duration::from_millis(100));
  }
}

/// Saves a mounted site's `main.ts` four times, the number that takes it for a writer's loop, each while the `[build] <key>` program of the build the last save started runs, and checks each save started a build and the last is served.
fn saves_while_a_program_runs_are_each_built_and_served(tag: &str, key: &str) {
  let scratch = Scratch::new(tag);
  let port = free_port();
  let shell = scratch.join("shell");
  let site = scratch.join("site");
  create(&shell, NewOptions::default().fetch(false).shell(true)).unwrap();
  create(&site, NewOptions::default().fetch(false).site(Some(SiteScaffold::new("/docs".to_owned()).into(Some(shell.clone()))))).unwrap();
  listen_on(&shell.join("config/fsr.common.toml"), port);
  listen_on(&site.join("config/fsr.common.toml"), free_port());
  program(&shell, key, "  std::thread::sleep(std::time::Duration::from_millis(1500));");
  let app = site.join("app");
  for n in 1..=4 {
    std::fs::write(app.join(format!("src/m{n}.ts")), format!("export const m{n} = \"mark-{n}\";\n")).unwrap();
  }
  let dev = Dev::start(&scratch, &shell.join("app"));
  let until = Instant::now() + Duration::from_secs(90);
  while get(port, "/docs/").is_none() {
    assert!(Instant::now() < until, "the site never answered under the shell:\n{}", dev.log());
    std::thread::sleep(Duration::from_millis(100));
  }

  let main = app.join("src/main.ts");
  let base = std::fs::read_to_string(&main).unwrap();
  let runs = format!("{key:<9} prog");
  let started = |log: &str| log.lines().filter(|line| line.starts_with(&runs) || line.contains(STOPPED)).count();
  for n in 1..=4 {
    let before = started(&dev.log());
    std::fs::write(&main, format!("import {{ m{n} }} from \"./m{n}.js\";\n{base}console.log(m{n});\n")).unwrap();
    if n < 4 {
      dev.await_log(&format!("save {n} never started a build"), |log| started(log) > before);
    }
  }

  let until = Instant::now() + Duration::from_secs(30);
  loop {
    let served = get(port, "/docs/static/js/app/src/main.js");
    if served.as_deref().is_some_and(|text| text.contains("./m4.js") && !text.contains("./m3.js")) {
      return;
    }
    assert!(Instant::now() < until, "the last save was never served: {served:?}\n{}", dev.log());
    std::thread::sleep(Duration::from_millis(100));
  }
}

#[test]
fn every_save_of_a_mounted_site_s_importer_landing_while_an_after_program_runs_is_built_and_served() {
  saves_while_a_program_runs_are_each_built_and_served("cli-dev-writers-after", "after");
}

#[test]
fn every_save_of_a_mounted_site_s_importer_landing_while_a_before_program_runs_is_built_and_served() {
  saves_while_a_program_runs_are_each_built_and_served("cli-dev-writers-before", "before");
}

#[test]
fn a_build_program_that_rewrites_a_watched_file_on_every_run_is_stopped() {
  let scratch = Scratch::new("cli-dev-writers-program");
  let root = scratch.join("project");
  create(&root, NewOptions::default().fetch(false)).unwrap();
  listen_on(&root.join("config/fsr.common.toml"), free_port());
  program(
    &root,
    "before",
    "  let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();\n  std::fs::write(std::path::Path::new(&std::env::var(\"FSR_APP\").unwrap()).join(\"src/stamp.ts\"), format!(\"export const stamp = \\\"{stamp}\\\";\\n\")).unwrap();",
  );
  let dev = Dev::start(&scratch, &root.join("app"));
  assert_stopped_on(&dev, "stamp.ts", &root.join("app/src/sentinel.ts"));
}

#[test]
fn a_server_that_rewrites_a_watched_file_each_time_it_boots_is_stopped() {
  let scratch = Scratch::new("cli-dev-writers-server");
  let root = scratch.join("project");
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let port = free_port();
  listen_on(&root.join("config/fsr.common.toml"), port);
  std::fs::create_dir_all(root.join("src")).unwrap();
  std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"booter\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n").unwrap();
  std::fs::write(
    root.join("src/main.rs"),
    format!(
      r#"use std::io::{{Read, Write}};

fn main() {{
  let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  std::fs::write("src/boot.txt", stamp.to_string()).unwrap();
  // `fsr dev` holds this end open for as long as it runs.
  if std::env::var_os("{lifeline}").is_some() {{
    std::thread::spawn(|| {{
      let _ = std::io::stdin().read_to_end(&mut Vec::new());
      std::process::exit(0);
    }});
  }}
  let listener = match std::env::var("FSR_LISTEN_FD").ok().and_then(|fd| fd.parse::<i32>().ok()) {{
    // SAFETY: fsr dev hands this process the listening socket under that descriptor.
    Some(fd) => unsafe {{ <std::net::TcpListener as std::os::fd::FromRawFd>::from_raw_fd(fd) }},
    None => std::net::TcpListener::bind("127.0.0.1:{port}").unwrap(),
  }};
  for stream in listener.incoming() {{
    let Ok(mut stream) = stream else {{ continue }};
    let mut buf = [0u8; 4096];
    let _ = stream.read(&mut buf);
    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
  }}
}}
"#,
      lifeline = snapfire_fsr_host::LIFELINE
    ),
  )
  .unwrap();
  let dev = Dev::start(&scratch, &root.join("app"));
  assert_stopped_on(&dev, "boot.txt", &root.join("app/src/sentinel.ts"));
}
