use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use snapfire_registry::{token_in, Error, Registry};

/// A server on loopback answering 200 with `body` for any path but `/missing`, which is 404, recording the `authorization` header of each request.
fn server(body: &'static str) -> (String, Arc<Mutex<Vec<Option<String>>>>) {
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  let seen = Arc::new(Mutex::new(Vec::new()));
  let into = seen.clone();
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
      into.lock().unwrap().push(auth);
      let head = match path.as_str() {
        "/missing" => "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_owned(),
        _ => format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()),
      };
      let _ = stream.write_all(head.as_bytes());
    }
  });
  (base, seen)
}

fn client() -> fibre_http::SyncClient {
  fibre_http::SyncClient::new()
}

fn credentials(text: &str, mode: u32) -> tempfile::TempDir {
  let dir = tempfile::tempdir().unwrap();
  let path = dir.path().join("credentials.toml");
  std::fs::write(&path, text).unwrap();
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
  }
  let _ = mode;
  dir
}

#[test]
fn a_token_is_sent_to_the_registry_and_never_to_another_origin() {
  let (registry_url, at_registry) = server("doc");
  let (elsewhere, at_elsewhere) = server("tarball");
  let dir = credentials(&format!("[registries.\"{registry_url}/\"]\ntoken = \"secret-token\"\n"), 0o600);
  let registry = Registry::with_login_from(&registry_url, None, Some(&dir.path().join("credentials.toml"))).unwrap();
  assert!(registry.has_token());
  assert_eq!(registry.get(&client(), &format!("{registry_url}/pkg")).unwrap().as_deref(), Some(&b"doc"[..]));
  assert_eq!(registry.get(&client(), &format!("{elsewhere}/pkg.tgz")).unwrap().as_deref(), Some(&b"tarball"[..]));
  assert_eq!(registry.get(&client(), &format!("{registry_url}/missing")).unwrap(), None, "a 404 is none");
  assert_eq!(*at_registry.lock().unwrap(), vec![Some("Bearer secret-token".to_owned()), Some("Bearer secret-token".to_owned())]);
  assert_eq!(*at_elsewhere.lock().unwrap(), vec![None], "another origin gets no token");
  assert!(!format!("{registry:?}").contains("secret-token"), "Debug hides the token: {registry:?}");
}

#[test]
fn the_variable_the_configuration_names_comes_before_the_file_and_an_unset_one_is_refused() {
  let dir = credentials("[registries.\"https://npm.acme.test\"]\ntoken = \"from-file\"\n", 0o600);
  let file = dir.path().join("credentials.toml");
  unsafe { std::env::set_var("SNAPFIRE_REGISTRY_TEST_TOKEN", "from-env") };
  let (registry_url, seen) = server("doc");
  let registry = Registry::with_login_from(&registry_url, Some("SNAPFIRE_REGISTRY_TEST_TOKEN"), Some(&file)).unwrap();
  registry.get(&client(), &format!("{registry_url}/pkg")).unwrap();
  assert_eq!(*seen.lock().unwrap(), vec![Some("Bearer from-env".to_owned())]);
  let refused = Registry::with_login_from("https://npm.acme.test", Some("SNAPFIRE_REGISTRY_TEST_UNSET"), Some(&file)).unwrap_err();
  assert!(matches!(&refused, Error::Unset(name, url) if name == "SNAPFIRE_REGISTRY_TEST_UNSET" && url == "https://npm.acme.test"), "{refused}");
  let from_file = Registry::with_login_from("https://npm.acme.test/", None, Some(&file)).unwrap();
  assert!(from_file.has_token(), "a trailing slash names the same registry");
}

#[test]
fn a_credentials_file_others_can_read_is_refused_and_a_missing_one_holds_nothing() {
  let dir = credentials("[registries.\"https://npm.acme.test\"]\ntoken = \"t\"\n", 0o644);
  let file = dir.path().join("credentials.toml");
  #[cfg(unix)]
  assert!(matches!(token_in(&file, "https://npm.acme.test"), Err(Error::Exposed(_))));
  assert_eq!(token_in(&dir.path().join("absent.toml"), "https://npm.acme.test").unwrap(), None);
  let other = credentials("[registries.\"https://npm.other.test\"]\ntoken = \"t\"\n", 0o600);
  assert_eq!(token_in(&other.path().join("credentials.toml"), "https://npm.acme.test").unwrap(), None, "another registry's token is not this one's");
  let public = Registry::public();
  assert_eq!((public.url(), public.has_token()), ("https://registry.npmjs.org", false));
}
