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
  answering_with(r#"{"name":"remote"}"#)
}

/// Answers each request with `body` as JSON; the address and how many requests reached it.
fn answering_with(body: &'static str) -> (String, Arc<AtomicUsize>) {
  let (base, reached, _) = answering_each(body);
  (base, reached)
}

/// Answers each request with the JSON its third answer holds at that moment, `first` until it is set; the address, how many requests reached it and the body to set.
fn answering_each(first: &'static str) -> (String, Arc<AtomicUsize>, Arc<parking_lot::Mutex<&'static str>>) {
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  let reached = Arc::new(AtomicUsize::new(0));
  let counter = reached.clone();
  let held = Arc::new(parking_lot::Mutex::new(first));
  let answer = held.clone();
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
      let mut stream = reader.into_inner();
      let body = *answer.lock();
      let _ = write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
    }
  });
  (base, reached, held)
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

const ITEM_INTERFACE: (&str, &str, &str) = ("@schemas/item", "item.ts", "export interface Item {\n  name: string;\n  price: number;\n  note?: string;\n}\n");

/// A host whose loader reads `{base}/item` as `Item` or as a list of them, the type declared under `schemas/`.
fn host_reading(name: &str, base: &str, read: &str) -> (Host, std::path::PathBuf) {
  host_reading_from(name, base, read, ITEM_INTERFACE)
}

/// `host_reading` with `Item` imported from `module`, which the file `schema` under `schemas/` declares as `text`.
fn host_reading_from(name: &str, base: &str, read: &str, (module, schema, text): (&str, &str, &str)) -> (Host, std::path::PathBuf) {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-fetch-{name}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let loader = format!("import type {{ Item }} from \"{module}\";\n\nexport async function load() {{\n  const response = await fetch(\"{base}/item\");\n  {read}\n}}\n");
  std::fs::create_dir_all(root.join("app/schemas")).unwrap();
  std::fs::write(root.join("app/schemas").join(schema), text).unwrap();
  std::fs::write(root.join("app/routes/page.tsx"), PAGE).unwrap();
  std::fs::write(root.join("app/routes/page.loader.ts"), loader).unwrap();
  let config = root.join("config/fsr.common.toml");
  let mut text = std::fs::read_to_string(&config).unwrap();
  text.push_str(&format!("\n[fetch]\norigins = [\"{base}\"]\n"));
  std::fs::write(&config, text).unwrap();
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  (Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap(), root)
}

const AS_ITEM: &str = "const item = (await response.json()) as Item;\n  return { shown: `${item.name} ${item.price}` };";

/// REQUESTS 11.139.
#[test]
fn an_answer_read_as_a_schema_type_is_held_against_it() {
  let (base, _) = answering_with(r#"{"name":"remote","price":3}"#);
  let (host, root) = host_reading("typed", &base, AS_ITEM);
  let (status, body) = get(&host, "/");
  assert_eq!(status, 200, "{body}");
  assert!(body.contains("remote 3"), "an answer that is an Item is read: {body}");
  std::fs::remove_dir_all(&root).unwrap();

  let (base, _) = answering_with(r#"{"name":"remote","price":3,"internal":{"cost":1}}"#);
  let (host, root) = host_reading("wider", &base, "const item = (await response.json()) as Item;\n  return { shown: `${item.name} ${Object.keys(item).join(\"+\")}` };");
  let (status, body) = get(&host, "/");
  assert_eq!(status, 200, "a field the type does not name is no fault of the backend: {body}");
  assert!(body.contains("remote name+price"), "and the body is handed what the type names: {body}");
  std::fs::remove_dir_all(&root).unwrap();

  let (base, _) = answering_with(r#"{"name":"remote","price":"three"}"#);
  let (host, root) = host_reading("mistyped", &base, AS_ITEM);
  let (status, body) = get(&host, "/");
  assert_eq!(status, 502, "an answer that is not an Item is the backend's fault: {body}");
  assert!(!body.contains("remote three"), "{body}");
  std::fs::remove_dir_all(&root).unwrap();

  let (base, _) = answering_with(r#"{"name":"remote"}"#);
  let (host, root) = host_reading("missing", &base, "const item: Item = await response.json();\n  return { shown: item.name };");
  assert_eq!(get(&host, "/").0, 502, "a declared type on the variable is held the same way and `price` is missing");
  std::fs::remove_dir_all(&root).unwrap();

  let (base, _) = answering_with(r#"[{"name":"a","price":1},{"name":"b","price":2.5}]"#);
  let (host, root) = host_reading("listed", &base, "const items = (await response.json()) as Item[];\n  return { shown: items.map((item) => item.name).join(\",\") };");
  let (status, body) = get(&host, "/");
  assert_eq!(status, 200, "{body}");
  assert!(body.contains("a,b"), "a list of them is held item by item: {body}");
  std::fs::remove_dir_all(&root).unwrap();
}

const ITEM_SCHEMA: (&str, &str, &str) = (
  "@generated/schemas",
  "item.schema.json",
  r##"{
  "title": "Item",
  "type": "object",
  "required": ["name", "price"],
  "properties": {
    "name": { "type": "string", "minLength": 1, "maxLength": 12, "pattern": "^[a-z ]+$" },
    "price": { "type": "number", "minimum": 0, "exclusiveMaximum": 1000 },
    "contact": { "type": "string", "format": "email" },
    "tags": { "type": "array", "maxItems": 2, "items": { "$ref": "#/$defs/Tag" } }
  },
  "$defs": {
    "Tag": { "type": "object", "required": ["label"], "properties": { "label": { "type": "string", "maxLength": 3 } } }
  }
}
"##,
);

/// REQUESTS 11.139.
#[test]
fn an_answer_read_as_a_json_schema_type_is_held_against_its_limits() {
  let (base, reached, answered) = answering_each("{}");
  let (host, root) = host_reading_from("limits", &base, AS_ITEM, ITEM_SCHEMA);
  let held = |body: &'static str| {
    *answered.lock() = body;
    get(&host, "/")
  };

  let declared = std::fs::read_to_string(root.join("app/generated/schemas.d.ts")).unwrap();
  assert!(declared.contains("export interface Item {\n  name: string;\n  price: number;\n  contact?: string | null;\n  tags?: Tag[] | null;\n}"), "the build writes the type a body imports: {declared}");
  assert!(declared.contains("export interface Tag {\n  label: string;\n}"), "and one for each definition: {declared}");

  let (status, body) = held(r#"{"name":"remote","price":3,"contact":"a@example.com","tags":[{"label":"new"}],"extra":true}"#);
  assert_eq!(status, 200, "{body}");
  assert!(body.contains("remote 3"), "an answer within every limit is read: {body}");

  let past = [
    (r#"{"name":"","price":3}"#, "minLength"),
    (r#"{"name":"a name far too long","price":3}"#, "maxLength"),
    (r#"{"name":"Remote","price":3}"#, "pattern"),
    (r#"{"name":"remote","price":-1}"#, "minimum"),
    (r#"{"name":"remote","price":1000}"#, "exclusiveMaximum"),
    (r#"{"name":"remote","price":3,"contact":"nobody"}"#, "format"),
    (r#"{"name":"remote","price":3,"tags":[{"label":"a"},{"label":"b"},{"label":"c"}]}"#, "maxItems"),
    (r#"{"name":"remote","price":3,"tags":[{"label":"long"}]}"#, "a limit inside a list"),
  ];
  for (answer, limit) in past {
    let (status, body) = held(answer);
    assert_eq!(status, 502, "an answer past `{limit}` is the backend's fault: {body}");
  }
  assert_eq!(reached.load(Ordering::SeqCst), 1 + past.len(), "each page asked the backend again");
  std::fs::remove_dir_all(&root).unwrap();
}
