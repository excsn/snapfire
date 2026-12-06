#![cfg(feature = "http")]
//! The built-in fetch service: `fetch(url, init)` as a call through the service layer, on a transport that reaches only the origins it was given.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;

use parking_lot::Mutex;
use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_runtime::{FailureKind, HttpResponse};
use snapfire_fsr_service::fetch::{fetch_contract, FetchOrigins, FetchTransport, FETCH_METHOD, FETCH_SERVICE};
use snapfire_fsr_service::registry::Services;

struct Seen {
  request_line: String,
  headers: Vec<String>,
  body: String,
}

fn serve(status: u16, body: &'static str) -> (String, Arc<Mutex<Vec<Seen>>>) {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  let seen = Arc::new(Mutex::new(Vec::new()));
  let recorder = seen.clone();
  std::thread::spawn(move || {
    let Ok((stream, _)) = listener.accept() else { return };
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    reader.read_line(&mut request_line).unwrap();
    let mut headers = Vec::new();
    let mut length = 0usize;
    loop {
      let mut line = String::new();
      reader.read_line(&mut line).unwrap();
      let line = line.trim_end().to_owned();
      if line.is_empty() {
        break;
      }
      if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
        length = value.trim().parse().unwrap_or(0);
      }
      headers.push(line);
    }
    let mut payload = vec![0u8; length];
    reader.read_exact(&mut payload).unwrap();
    recorder.lock().push(Seen { request_line: request_line.trim_end().to_owned(), headers, body: String::from_utf8_lossy(&payload).into_owned() });
    let mut stream = reader.into_inner();
    let response = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\nx-echo: yes\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
  });
  (base, seen)
}

fn services(origins: FetchOrigins) -> Arc<Services> {
  Services::builder().contract(fetch_contract()).transport(FETCH_SERVICE, Arc::new(FetchTransport::new(origins))).build()
}

fn call(url: &str, init: Option<Value>) -> ValueMap {
  let mut args = ValueMap::default();
  args.insert("url".to_owned(), Value::str(url));
  if let Some(init) = init {
    args.insert("init".to_owned(), init);
  }
  args
}

fn init(pairs: Vec<(&str, Value)>) -> Value {
  Value::Map(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

#[tokio::test]
async fn a_request_goes_out_with_its_method_headers_and_body_and_answers_a_response() {
  let (base, seen) = serve(201, r#"{"made":true}"#);
  let handle = services(FetchOrigins::listed([base.clone()])).bind_anonymous();
  let headers = init(vec![("x-token", Value::str("abc"))]);
  let answer = handle.call(FETCH_SERVICE, FETCH_METHOD, call(&format!("{base}/items?x=1"), Some(init(vec![("method", Value::str("POST")), ("headers", headers), ("body", Value::str("{\"name\":\"a\"}"))])))).await.unwrap();
  let response = HttpResponse::from_value(&answer).expect("a response").unwrap();
  assert_eq!(response.status, 201);
  assert_eq!(response.body, br#"{"made":true}"#);
  assert_eq!(response.header("x-echo"), Some("yes"));
  let seen = seen.lock();
  assert_eq!(seen[0].request_line, "POST /items?x=1 HTTP/1.1");
  assert!(seen[0].headers.iter().any(|h| h.eq_ignore_ascii_case("x-token: abc")), "{:?}", seen[0].headers);
  assert_eq!(seen[0].body, "{\"name\":\"a\"}");
}

#[tokio::test]
async fn a_not_found_answers_a_response_with_its_status_rather_than_failing() {
  let (base, _) = serve(404, "missing");
  let handle = services(FetchOrigins::Any).bind_anonymous();
  let answer = handle.call(FETCH_SERVICE, FETCH_METHOD, call(&format!("{base}/nothing"), None)).await.unwrap();
  let response = HttpResponse::from_value(&answer).expect("a response").unwrap();
  assert_eq!((response.status, response.body.as_slice()), (404, b"missing".as_slice()));
}

#[tokio::test]
async fn an_origin_the_transport_was_not_given_is_refused_before_any_request() {
  let (base, seen) = serve(200, "{}");
  let handle = services(FetchOrigins::listed(["https://api.example.com".to_owned()])).bind_anonymous();
  let failure = handle.call(FETCH_SERVICE, FETCH_METHOD, call(&format!("{base}/x"), None)).await.unwrap_err();
  assert_eq!(failure.kind, FailureKind::Forbidden);
  assert!(failure.message.contains(&base) && failure.message.contains("[fetch] origins"), "{}", failure.message);
  std::thread::sleep(std::time::Duration::from_millis(100));
  assert!(seen.lock().is_empty(), "nothing was sent");
}
