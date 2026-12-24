//! `fsr dev` on a shell compiles and serves the modules a mounted site's import chain gains while it runs.
#![cfg(unix)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use snapfire_fsr_cli::new::{create, NewOptions, SiteScaffold};
use snapfire_fsr_test_internal::Scratch;

fn listen_on(config: &Path, port: u16) {
  let text = std::fs::read_to_string(config).unwrap();
  let text: Vec<String> = text.lines().map(|line| if line.trim_start().starts_with("listen") { format!("listen = \"127.0.0.1:{port}\"") } else { line.to_owned() }).collect();
  std::fs::write(config, text.join("\n") + "\n").unwrap();
}

/// A shell and a site at `/docs` mounted into it from its working tree.
fn shell_and_site(scratch: &Scratch, port: u16) -> (PathBuf, PathBuf) {
  let shell = scratch.join("shell");
  let site = scratch.join("site");
  create(&shell, NewOptions::default().fetch(false).shell(true)).unwrap();
  create(&site, NewOptions::default().fetch(false).site(Some(SiteScaffold::new("/docs".to_owned()).into(Some(shell.clone()))))).unwrap();
  listen_on(&shell.join("config/fsr.common.toml"), port);
  let unused = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
  listen_on(&site.join("config/fsr.common.toml"), unused);
  (shell, site)
}

struct Dev(Child);

impl Drop for Dev {
  fn drop(&mut self) {
    let _ = self.0.kill();
    let _ = self.0.wait();
  }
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

/// Waits up to thirty seconds for `fsr dev` to have started `builds` builds after the first.
fn await_build(log: &Path, builds: usize) {
  let until = Instant::now() + Duration::from_secs(30);
  while std::fs::read_to_string(log).unwrap_or_default().matches("dev: changed").count() < builds {
    assert!(Instant::now() < until, "fsr dev never started build {builds}:\n{}", std::fs::read_to_string(log).unwrap_or_default());
    std::thread::sleep(Duration::from_millis(20));
  }
}

#[test]
fn a_module_a_mounted_site_starts_importing_is_compiled_and_served_under_the_shell() {
  let scratch = Scratch::new("cli-dev-site-imports");
  let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
  let (shell, site) = shell_and_site(&scratch, port);
  let app = site.join("app");
  let log = scratch.join("dev.log");
  let snapfire = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
  let path = format!("{}:{}", snapfire.display(), std::env::var("PATH").unwrap_or_default());
  let out = std::fs::File::create(&log).unwrap();
  let _dev = Dev(Command::new(env!("CARGO_BIN_EXE_fsr")).arg("dev").arg("--verbose").arg("--no-typecheck").arg(shell.join("app")).env("PATH", path).stdout(out.try_clone().unwrap()).stderr(out).spawn().unwrap());
  let until = Instant::now() + Duration::from_secs(60);
  while get(port, "/docs/").is_none() {
    assert!(Instant::now() < until, "the site never answered under the shell:\n{}", std::fs::read_to_string(&log).unwrap_or_default());
    std::thread::sleep(Duration::from_millis(100));
  }

  std::fs::write(app.join("src/words.ts"), "export const words = \"site-import-mark\";\n").unwrap();
  std::fs::write(app.join("src/marks.ts"), "import { words } from \"./words.js\";\nexport const marks = words;\n").unwrap();
  await_build(&log, 1);
  std::thread::sleep(Duration::from_secs(2));
  let main = app.join("src/main.ts");
  let text = std::fs::read_to_string(&main).unwrap();
  std::fs::write(&main, format!("import {{ marks }} from \"./marks.js\";\n{text}console.log(marks);\n")).unwrap();

  let until = Instant::now() + Duration::from_secs(30);
  loop {
    let served = (get(port, "/docs/static/js/app/src/main.js"), get(port, "/docs/static/js/app/src/marks.js"), get(port, "/docs/static/js/app/src/words.js"));
    if let (Some(main), Some(_), Some(words)) = &served {
      if main.contains("./marks.js") && words.contains("site-import-mark") {
        return;
      }
    }
    assert!(Instant::now() < until, "the site's new imports were never served: {served:?}\n{}", std::fs::read_to_string(&log).unwrap_or_default());
    std::thread::sleep(Duration::from_millis(100));
  }
}
