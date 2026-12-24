//! `fetch` in a web loader: a call to the built-in fetch service, which reaches only the origins `[fetch] origins` names.

use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use bytes::Bytes;
use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::{build, write, Options};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

const PAGE: &str = "export default function Page({ shown }: { shown: string }) {\n  return <main><p>{shown}</p></main>;\n}\n";

/// Answers each request with `{"name":"remote"}`; the address and how many requests reached it.
fn answering() -> (String, Arc<AtomicUsize>) {
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  let reached = Arc::new(AtomicUsize::new(0));
  let counter = reached.clone();
  std::thread::spawn(move || {
    for stream in listener.incoming() {
      let Ok(stream) = stream else { return };
      counter.fetch_add(1, Ordering::SeqCst);
      let mut reader = BufReader::new(stream);
      loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
          break;
        }
      }
      let body = r#"{"name":"remote"}"#;
      let mut stream = reader.into_inner();
      let _ = write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
    }
  });
  (base, reached)
}

fn get(host: &Host, path: &str) -> (u16, String) {
  let req = http::Request::get(path).body(Bytes::new()).unwrap();
  tokio::runtime::Runtime::new().unwrap().block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(req).await;
    let status = response.status().as_u16();
    let bytes = response.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, String::from_utf8_lossy(&bytes).into_owned())
  })
}

/// A host for an app whose loader fetches `{base}/item`, with `origins` as its `[fetch] origins`.
fn host_fetching(name: &str, base: &str, origins: &[&str]) -> (Host, std::path::PathBuf) {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-fetch-{name}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let loader = format!("export async function load() {{\n  const response = await fetch(\"{base}/item\", {{ headers: {{ accept: \"application/json\" }} }});\n  if (!response.ok) return {{ shown: `status ${{response.status}}` }};\n  const data = await response.json();\n  return {{ shown: data.name }};\n}}\n");
  std::fs::write(root.join("app/routes/page.tsx"), PAGE).unwrap();
  std::fs::write(root.join("app/routes/page.loader.ts"), loader).unwrap();
  let config = root.join("config/fsr.common.toml");
  let listed: Vec<String> = origins.iter().map(|origin| format!("\"{origin}\"")).collect();
  let mut text = std::fs::read_to_string(&config).unwrap();
  text.push_str(&format!("\n[fetch]\norigins = [{}]\n", listed.join(", ")));
  std::fs::write(&config, text).unwrap();
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  (Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap(), root)
}

#[test]
fn a_loader_fetches_an_origin_the_config_names() {
  let (base, reached) = answering();
  let (host, root) = host_fetching("named", &base, &[&base]);
  let (status, body) = get(&host, "/");
  assert_eq!(status, 200, "{body}");
  assert!(body.contains("remote"), "{body}");
  assert_eq!(reached.load(Ordering::SeqCst), 1);
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_loader_is_refused_an_origin_the_config_does_not_name_before_any_request() {
  let (base, reached) = answering();
  let (host, root) = host_fetching("unnamed", &base, &["https://api.example.com"]);
  let (status, body) = get(&host, "/");
  assert_eq!(status, 403, "{body}");
  assert_eq!(reached.load(Ordering::SeqCst), 0, "nothing was sent");
  std::fs::remove_dir_all(&root).unwrap();
}
