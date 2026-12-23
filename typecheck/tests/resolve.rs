use std::path::{Path, PathBuf};

use snapfire_typecheck::{check, resolve, Options, Severity, Source};

/// A stand-in compiler: `--version` answers `version`, anything else prints `output` and exits `code`.
#[cfg(unix)]
fn fake_tsc(dir: &Path, version: &str, output: &str, code: i32) -> PathBuf {
  use std::os::unix::fs::PermissionsExt;
  let path = dir.join("tsc");
  let script = format!("#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'Version {version}'; exit 0; fi\ncat <<'END'\n{output}\nEND\nexit {code}\n");
  std::fs::write(&path, script).unwrap();
  std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
  path
}

#[cfg(unix)]
#[test]
fn a_given_compiler_is_taken_only_when_it_reports_the_requested_version() {
  let dir = tempfile::tempdir().unwrap();
  let tsc = fake_tsc(dir.path(), "7.0.2", "", 0);
  let options = Options::default().version("7.0.2".to_owned()).tsc(Some(tsc.clone())).offline(true);
  let resolved = resolve(&options).unwrap();
  assert_eq!(resolved.source, Source::Given);
  assert_eq!(resolved.version, "7.0.2");

  let wanted_elsewhere = options.version("7.1.0".to_owned());
  let error = resolve(&wanted_elsewhere).unwrap_err().to_string();
  assert!(error.contains("7.0.2") && error.contains("7.1.0"), "{error}");
}

#[cfg(unix)]
#[test]
fn nothing_is_fetched_when_fetching_is_off() {
  let cache = tempfile::tempdir().unwrap();
  let options = Options::default().version("6.6.6".to_owned()).cache(Some(cache.path().to_path_buf())).offline(true);
  let error = resolve(&options).unwrap_err().to_string();
  assert!(error.contains("6.6.6"), "{error}");
}

#[cfg(unix)]
#[test]
fn diagnostics_come_back_with_their_positions_and_codes() {
  let dir = tempfile::tempdir().unwrap();
  let tsc = fake_tsc(dir.path(), "7.0.2", "src/a.ts(3,5): error TS2322: Type 'string' is not assignable to type 'number'.", 1);
  let diagnostics = check(&tsc, dir.path(), Path::new("tsconfig.json")).unwrap();
  assert_eq!(diagnostics.len(), 1);
  assert_eq!(diagnostics[0].file.as_deref(), Some("src/a.ts"));
  assert_eq!(diagnostics[0].code, "TS2322");
  assert_eq!(diagnostics[0].severity, Severity::Error);
}

#[cfg(unix)]
#[test]
fn a_compiler_that_fails_without_a_diagnostic_is_an_error_rather_than_a_clean_run() {
  let dir = tempfile::tempdir().unwrap();
  let tsc = fake_tsc(dir.path(), "7.0.2", "", 2);
  let error = check(&tsc, dir.path(), Path::new("tsconfig.json")).unwrap_err().to_string();
  assert!(error.contains("exited with"), "{error}");
  let clean = fake_tsc(dir.path(), "7.0.2", "", 0);
  assert!(check(&clean, dir.path(), Path::new("tsconfig.json")).unwrap().is_empty());
}

/// A server on loopback answering `body(base)` for every path, recording each request's path and `authorization` header.
fn recording(body: impl Fn(&str) -> String + Send + 'static) -> (String, std::sync::Arc<std::sync::Mutex<Vec<(String, Option<String>)>>>) {
  use std::io::{Read, Write};
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
  let (into, at) = (seen.clone(), base.clone());
  std::thread::spawn(move || {
    for stream in listener.incoming().flatten() {
      let mut stream = stream;
      let mut request = Vec::new();
      let mut buf = [0u8; 4096];
      while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut buf) {
          Ok(0) | Err(_) => break,
          Ok(n) => request.extend_from_slice(&buf[..n]),
        }
      }
      let text = String::from_utf8_lossy(&request).into_owned();
      let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
      let auth = text.lines().find_map(|line| line.split_once(':').filter(|(name, _)| name.eq_ignore_ascii_case("authorization")).map(|(_, value)| value.trim().to_owned()));
      into.lock().unwrap().push((path, auth));
      let answer = body(&at);
      let _ = write!(stream, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}", answer.len());
    }
  });
  (base, seen)
}

/// REQUESTS 11.130.
#[cfg(unix)]
#[test]
fn the_compiler_is_fetched_with_the_registry_token_and_its_tarball_elsewhere_without_it() {
  let (tarballs, at_tarballs) = recording(|_| "not a tarball".to_owned());
  let tarball = format!("{tarballs}/tsc.tgz");
  let (registry, at_registry) = recording(move |_| format!("{{\"dist\":{{\"tarball\":\"{tarball}\",\"integrity\":\"sha512-x\"}}}}"));
  unsafe { std::env::set_var("SNAPFIRETC_TEST_REGISTRY_TOKEN", "acme-token") };
  let cache = tempfile::tempdir().unwrap();
  let options = Options::default().version("6.6.6".to_owned()).cache(Some(cache.path().to_path_buf())).registry(registry.clone()).token_env(Some("SNAPFIRETC_TEST_REGISTRY_TOKEN".to_owned()));
  let error = resolve(&options).unwrap_err().to_string();
  assert!(error.contains("integrity") || error.contains("sha512"), "the fake tarball fails its hash: {error}");
  let asked = at_registry.lock().unwrap().clone();
  assert_eq!(asked.len(), 1, "{asked:?}");
  assert!(asked[0].0.ends_with("/6.6.6"), "{asked:?}");
  assert_eq!(asked[0].1.as_deref(), Some("Bearer acme-token"));
  assert_eq!(at_tarballs.lock().unwrap().iter().map(|(_, auth)| auth.clone()).collect::<Vec<_>>(), vec![None], "another origin gets no token");
}
