//! A window in one process served by a host in another, which is `fsr dev --desktop` over the scheme: the dev loop owns the window so it outlives the server and the server is a process the dev loop starts. The window's requests and the messages its page posts go to the host over the address it listens on and the scripts for the page come back the same way. The host answers them only when it was started with [`ATTENDED`] and the request carries the token it was given.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{Emit, Handler, Pushes};

/// The environment variable a host started for a window in another process reads, holding an [`Attended`].
pub const ATTENDED: &str = "FSR_HOST_WINDOW";

/// The header that carries the token to the host and marks what the host answers.
pub(crate) const TOKEN: &str = "x-fsr-window";
pub(crate) const REQUEST: &str = "/__fsr/window/request";
pub(crate) const BRIDGE: &str = "/__fsr/window/bridge";
pub(crate) const SCRIPTS: &str = "/__fsr/window/scripts";

/// The reason a page is given when the host its window is served by went away.
const DROPPED: &str = "the server restarted";

/// How long a message or a lost stream waits before the host is tried again.
const AGAIN: Duration = Duration::from_millis(100);

/// What a host is told when it is started for a window in another process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attended {
  /// What every request from the window carries. Nothing else is answered.
  pub token: String,
  /// Where the window's cookies are kept, so they outlive this host. In memory without one.
  pub cookies: Option<PathBuf>,
  /// Whether the host prints a line per request the window makes.
  pub log: bool,
}

impl Attended {
  /// With a token of its own.
  pub fn new(cookies: Option<PathBuf>, log: bool) -> Self {
    Self { token: snapfire_fsr_session::random_token(), cookies, log }
  }

  /// The value of [`ATTENDED`] that tells a host this.
  pub fn environment(&self) -> String {
    serde_json::to_string(self).unwrap_or_default()
  }

  /// What [`ATTENDED`] holds in this process.
  pub fn from_environment() -> Option<Self> {
    serde_json::from_str(&std::env::var(ATTENDED).ok()?).ok()
  }

  /// The window's half, for the host listening on `listen`.
  pub fn relay(&self, listen: impl Into<String>) -> Relay {
    Relay { listen: listen.into(), token: self.token.clone(), reach: Duration::from_secs(10) }
  }
}

/// The window's half: what carries a scheme window's requests and its page's messages to a host in another process.
#[derive(Debug, Clone)]
pub struct Relay {
  pub listen: String,
  pub token: String,
  /// How long a request waits for a host that is not listening yet.
  pub reach: Duration,
}

/// A request or a response as the two processes pass it: its head as one line of JSON, then its body.
pub(crate) fn pack(head: &serde_json::Value, body: &[u8]) -> Vec<u8> {
  let mut packed = head.to_string().into_bytes();
  packed.push(b'\n');
  packed.extend_from_slice(body);
  packed
}

pub(crate) fn unpack(packed: &[u8]) -> Option<(serde_json::Value, &[u8])> {
  let cut = packed.iter().position(|byte| *byte == b'\n')?;
  Some((serde_json::from_slice(&packed[..cut]).ok()?, &packed[cut + 1..]))
}

pub(crate) fn headers_of(headers: &http::HeaderMap) -> Vec<[&str; 2]> {
  headers.iter().filter_map(|(name, value)| Some([name.as_str(), value.to_str().ok()?])).collect()
}

/// The headers a packed head names, onto `to`.
pub(crate) fn headers_onto(head: &serde_json::Value, to: &mut http::HeaderMap) {
  for pair in head.get("headers").and_then(serde_json::Value::as_array).into_iter().flatten() {
    let (Some(name), Some(value)) = (pair.get(0).and_then(serde_json::Value::as_str), pair.get(1).and_then(serde_json::Value::as_str)) else { continue };
    if let (Ok(name), Ok(value)) = (http::HeaderName::from_bytes(name.as_bytes()), http::HeaderValue::from_str(value)) {
      to.append(name, value);
    }
  }
}

struct Answered {
  status: u16,
  headers: Vec<(String, String)>,
  body: Vec<u8>,
}

impl Answered {
  fn header(&self, name: &str) -> Option<&str> {
    self.headers.iter().find(|(held, _)| held.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
  }

  /// Whether a host attending this window answered, not whatever else holds the address.
  fn attended(&self) -> bool {
    self.header(TOKEN).is_some()
  }
}

fn invalid(what: &str) -> std::io::Error {
  std::io::Error::new(std::io::ErrorKind::InvalidData, what.to_owned())
}

/// The status and headers of a response, read up to its body.
fn head(reader: &mut impl BufRead) -> std::io::Result<(u16, Vec<(String, String)>)> {
  let mut line = String::new();
  reader.read_line(&mut line)?;
  let status = line.split_whitespace().nth(1).and_then(|status| status.parse().ok()).ok_or_else(|| invalid("no status line"))?;
  let mut headers = Vec::new();
  loop {
    line.clear();
    if reader.read_line(&mut line)? == 0 {
      return Err(invalid("the headers did not end"));
    }
    let Some((name, value)) = line.trim_end_matches(['\r', '\n']).split_once(':') else { return Ok((status, headers)) };
    headers.push((name.trim().to_owned(), value.trim().to_owned()));
  }
}

/// A body sent in chunks, read as its bytes.
struct Dechunk<R> {
  inner: R,
  left: usize,
  ended: bool,
}

impl<R: BufRead> Read for Dechunk<R> {
  fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
    if self.ended || out.is_empty() {
      return Ok(0);
    }
    if self.left == 0 {
      let mut line = String::new();
      if self.inner.read_line(&mut line)? == 0 {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
      }
      let size = line.trim().split(';').next().unwrap_or_default();
      self.left = usize::from_str_radix(size, 16).map_err(|_| invalid("a chunk has no size"))?;
      if self.left == 0 {
        self.ended = true;
        return Ok(0);
      }
    }
    let wanted = out.len().min(self.left);
    let read = self.inner.read(&mut out[..wanted])?;
    if read == 0 {
      return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    self.left -= read;
    if self.left == 0 {
      let mut end = [0; 2];
      self.inner.read_exact(&mut end)?;
    }
    Ok(read)
  }
}

fn chunked(headers: &[(String, String)]) -> bool {
  headers.iter().any(|(name, value)| name.eq_ignore_ascii_case("transfer-encoding") && value.to_ascii_lowercase().contains("chunked"))
}

impl Relay {
  /// A connection to the host, waiting up to `reach` for one that is not listening yet.
  fn connect(&self, reach: Duration) -> std::io::Result<TcpStream> {
    let until = Instant::now() + reach;
    loop {
      match TcpStream::connect(&self.listen) {
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused && Instant::now() < until => std::thread::sleep(AGAIN),
        outcome => return outcome,
      }
    }
  }

  fn send(&self, stream: &mut TcpStream, method: &str, path: &str, body: &[u8]) -> std::io::Result<()> {
    let head = format!("{method} {path} HTTP/1.1\r\nHost: {}\r\n{TOKEN}: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", self.listen, self.token, body.len());
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)
  }

  /// One request to the host, answered whole.
  fn exchange(&self, method: &str, path: &str, body: &[u8], reach: Duration) -> std::io::Result<Answered> {
    let mut stream = self.connect(reach)?;
    self.send(&mut stream, method, path, body)?;
    let mut reader = BufReader::new(stream);
    let (status, headers) = head(&mut reader)?;
    let mut body = Vec::new();
    match chunked(&headers) {
      true => Dechunk { inner: reader, left: 0, ended: false }.read_to_end(&mut body)?,
      false => reader.read_to_end(&mut body)?,
    };
    Ok(Answered { status, headers, body })
  }

  /// What the host answers a request of the window with. While something else holds the address, such as the page `fsr dev` shows for a build it refused, the window is answered with what that says.
  fn ask(&self, request: http::Request<Vec<u8>>) -> http::Response<Vec<u8>> {
    let (parts, body) = request.into_parts();
    let head = serde_json::json!({
      "method": parts.method.as_str(),
      "uri": parts.uri.path_and_query().map_or("/", |path| path.as_str()),
      "headers": headers_of(&parts.headers),
    });
    let navigation = parts.headers.get(http::header::ACCEPT).and_then(|accept| accept.to_str().ok()).is_some_and(|accept| accept.starts_with("text/html"));
    let answered = match self.exchange("POST", REQUEST, &pack(&head, &body), self.reach) {
      Ok(answered) => answered,
      Err(_) if navigation => return waiting(),
      Err(e) => return plain(503, format!("the server is not answering: {e}")),
    };
    if !answered.attended() && answered.status == 404 {
      return plain(502, format!("the server on {} does not serve a desktop window: its host is built without the `window` feature, which depending on snapfire_fsr_desktop turns on", self.listen));
    }
    if !answered.attended() {
      let kind = answered.header("content-type").and_then(|kind| http::HeaderValue::from_str(kind).ok());
      let mut response = http::Response::new(answered.body);
      *response.status_mut() = http::StatusCode::from_u16(answered.status).unwrap_or(http::StatusCode::BAD_GATEWAY);
      if let Some(kind) = kind {
        response.headers_mut().insert(http::header::CONTENT_TYPE, kind);
      }
      return response;
    }
    let Some((head, body)) = unpack(&answered.body) else { return plain(502, "the server answered the window with something that is not a response".to_owned()) };
    let mut response = http::Response::new(body.to_vec());
    *response.status_mut() = head.get("status").and_then(serde_json::Value::as_u64).and_then(|status| http::StatusCode::from_u16(status as u16).ok()).unwrap_or(http::StatusCode::BAD_GATEWAY);
    headers_onto(&head, response.headers_mut());
    response
  }

  /// Reads the host's scripts for the page until the stream ends, handing each to `emit`. Answers whether a host attending this window was reached.
  fn scripts(&self, emit: &Emit, stopped: &AtomicBool) -> bool {
    let Ok(mut stream) = self.connect(Duration::ZERO) else { return false };
    if self.send(&mut stream, "GET", SCRIPTS, &[]).is_err() {
      return false;
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let mut reader = BufReader::new(stream);
    let Ok((_, headers)) = head(&mut reader) else { return false };
    if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case(TOKEN)) {
      return false;
    }
    let mut lines: Box<dyn BufRead> = match chunked(&headers) {
      true => Box::new(BufReader::new(Dechunk { inner: reader, left: 0, ended: false })),
      false => Box::new(reader),
    };
    let mut line = String::new();
    while !stopped.load(Ordering::Acquire) {
      match lines.read_line(&mut line) {
        Ok(0) => break,
        Ok(_) if line.ends_with('\n') => {
          emit(line.trim_end_matches(['\r', '\n']).to_owned());
          line.clear();
        }
        Ok(_) => {}
        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
        Err(_) => break,
      }
    }
    true
  }

  /// The handler of a window this relay serves.
  pub fn handler(self) -> Handler {
    let relay = Arc::new(self);
    let asking = relay.clone();
    Handler::carrying(
      Arc::new(move |request, respond| {
        let relay = asking.clone();
        std::thread::spawn(move || respond(relay.ask(request)));
      }),
      Arc::new(move |emit| Pushes::there(Carried::start(relay.clone(), emit))),
    )
  }
}

/// `page` with the looks the host asks for on the scripts stream taken first: the window in this process answers
/// each and the picture is posted back to the host.
fn answering_looks(relay: Arc<Relay>, page: Emit) -> Emit {
  Arc::new(move |line: String| match line.strip_prefix(super::look::LOOK_LINE) {
    Some(asked) => {
      let poster = relay.clone();
      super::look::answer_here(asked, move |packed| {
        std::thread::spawn(move || drop(poster.exchange("POST", super::look::LOOKED, &packed, Duration::ZERO)));
      });
    }
    None => page(line),
  })
}

/// Answers the looks a host asks a window for while the window loads its page from the host over HTTP, so nothing
/// else comes over the scripts stream. Stops when dropped.
#[must_use = "the looks are no longer answered once this is dropped"]
pub struct Looks {
  stopped: Arc<AtomicBool>,
}

impl Relay {
  /// Reads the host's scripts stream for looks alone, for a window whose page the host serves over HTTP.
  pub fn looks(self) -> Looks {
    let relay = Arc::new(self);
    let stopped = Arc::new(AtomicBool::new(false));
    let stopping = stopped.clone();
    let emit = answering_looks(relay.clone(), Arc::new(|_| {}));
    std::thread::spawn(move || {
      while !stopping.load(Ordering::Acquire) {
        relay.scripts(&emit, &stopping);
        std::thread::sleep(AGAIN);
      }
    });
    Looks { stopped }
  }
}

impl Drop for Looks {
  fn drop(&mut self) {
    self.stopped.store(true, Ordering::Release);
  }
}

/// The page a window shows while no server listens, which asks again each second.
fn waiting() -> http::Response<Vec<u8>> {
  let page = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"1\"><title>Waiting for the server</title></head><body style=\"font:14px/1.5 system-ui,sans-serif;padding:24px\">Waiting for the server.</body></html>";
  let mut response = http::Response::new(page.as_bytes().to_vec());
  *response.status_mut() = http::StatusCode::SERVICE_UNAVAILABLE;
  response.headers_mut().insert(http::header::CONTENT_TYPE, http::HeaderValue::from_static("text/html; charset=utf-8"));
  response
}

fn plain(status: u16, text: String) -> http::Response<Vec<u8>> {
  let mut response = http::Response::new(text.into_bytes());
  *response.status_mut() = http::StatusCode::from_u16(status).unwrap_or(http::StatusCode::BAD_GATEWAY);
  response.headers_mut().insert(http::header::CONTENT_TYPE, http::HeaderValue::from_static("text/plain; charset=utf-8"));
  response
}

/// The messages a page posted that the host has not taken yet, in the order they were posted. A new document's first message is `reset`, which makes everything posted before it a message from a document that is gone.
#[derive(Default)]
struct Outbox {
  waiting: std::collections::VecDeque<String>,
  /// How many documents have loaded.
  documents: u64,
}

/// What carries one window's page: its messages go to the host in the order the page posted them and the host's scripts come back.
pub(crate) struct Carried {
  outbox: Arc<(parking_lot::Mutex<Outbox>, parking_lot::Condvar)>,
  stopped: Arc<AtomicBool>,
}

impl Carried {
  fn start(relay: Arc<Relay>, emit: Emit) -> Self {
    let outbox: Arc<(parking_lot::Mutex<Outbox>, parking_lot::Condvar)> = Arc::default();
    let stopped = Arc::new(AtomicBool::new(false));
    let (sending, stopping, posted) = (relay.clone(), stopped.clone(), outbox.clone());
    std::thread::spawn(move || {
      let (held, woken) = &*posted;
      loop {
        let (message, document) = {
          let mut outbox = held.lock();
          while outbox.waiting.is_empty() && !stopping.load(Ordering::Acquire) {
            woken.wait(&mut outbox);
          }
          let Some(message) = outbox.waiting.pop_front() else { return };
          (message, outbox.documents)
        };
        while !stopping.load(Ordering::Acquire) && held.lock().documents == document && !sending.exchange("POST", BRIDGE, message.as_bytes(), Duration::ZERO).is_ok_and(|answered| answered.attended()) {
          std::thread::sleep(AGAIN);
        }
      }
    });
    let stopping = stopped.clone();
    let emit = answering_looks(relay.clone(), emit);
    std::thread::spawn(move || {
      while !stopping.load(Ordering::Acquire) {
        if relay.scripts(&emit, &stopping) && !stopping.load(Ordering::Acquire) {
          emit(format!("window.__sfDesktop&&window.__sfDesktop.dropped&&window.__sfDesktop.dropped({})", super::push::literal(DROPPED)));
        }
        std::thread::sleep(AGAIN);
      }
    });
    Self { outbox, stopped }
  }

  /// Passes one message of the page on.
  pub(crate) fn pass(&self, message: &str) {
    let (held, woken) = &*self.outbox;
    let mut outbox = held.lock();
    if super::push::pushed(message).is_some_and(|message| message["push"] == "reset") {
      outbox.waiting.clear();
      outbox.documents += 1;
    }
    outbox.waiting.push_back(message.to_owned());
    woken.notify_one();
  }
}

impl Drop for Carried {
  fn drop(&mut self) {
    self.stopped.store(true, Ordering::Release);
    self.outbox.1.notify_one();
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use proptest::prelude::*;

  /// Bytes that arrive at most `step` at a time.
  struct Trickle<'a> {
    bytes: &'a [u8],
    step: usize,
  }

  impl Read for Trickle<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
      let taken = out.len().min(self.step).min(self.bytes.len());
      out[..taken].copy_from_slice(&self.bytes[..taken]);
      self.bytes = &self.bytes[taken..];
      Ok(taken)
    }
  }

  fn dechunked(sent: &[u8], step: usize) -> std::io::Result<Vec<u8>> {
    let mut body = Vec::new();
    Dechunk { inner: BufReader::with_capacity(step.max(1), Trickle { bytes: sent, step }), left: 0, ended: false }.read_to_end(&mut body)?;
    Ok(body)
  }

  proptest! {
    #[test]
    fn a_body_sent_in_chunks_reads_as_its_bytes_however_it_is_cut_and_however_it_arrives(body in proptest::collection::vec(any::<u8>(), 0..3000), sizes in proptest::collection::vec(1usize..400, 1..12), step in 1usize..97) {
      let mut sent = Vec::new();
      let mut left = &body[..];
      for size in sizes.iter().cycle() {
        if left.is_empty() {
          break;
        }
        let (chunk, rest) = left.split_at((*size).min(left.len()));
        sent.extend_from_slice(format!("{:x}\r\n", chunk.len()).as_bytes());
        sent.extend_from_slice(chunk);
        sent.extend_from_slice(b"\r\n");
        left = rest;
      }
      sent.extend_from_slice(b"0\r\n\r\n");
      prop_assert_eq!(dechunked(&sent, step).unwrap(), body);
    }

    #[test]
    fn bytes_that_are_not_a_chunked_body_end_in_bytes_or_an_error(junk in proptest::collection::vec(any::<u8>(), 0..600), step in 1usize..97) {
      if let Ok(body) = dechunked(&junk, step) {
        prop_assert!(body.len() <= junk.len());
      }
    }

    #[test]
    fn a_head_and_a_body_unpack_as_they_were_packed(text in any::<String>(), status in 100u16..600, body in proptest::collection::vec(any::<u8>(), 0..600)) {
      let head = serde_json::json!({ "status": status, "headers": [["x-any", text]] });
      let packed = pack(&head, &body);
      let (read, rest) = unpack(&packed).unwrap();
      prop_assert_eq!(read, head);
      prop_assert_eq!(rest, &body[..]);
    }

    #[test]
    fn bytes_that_are_not_a_response_head_are_an_error_or_a_status(junk in proptest::collection::vec(any::<u8>(), 0..300)) {
      let _ = head(&mut BufReader::new(&junk[..]));
      let _ = unpack(&junk);
    }
  }

  #[test]
  fn a_response_head_is_read_up_to_its_body() {
    let sent = b"HTTP/1.1 503 Service Unavailable\r\nContent-Type: text/html; charset=utf-8\r\nX-Fsr-Window: 1\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n";
    let mut reader = BufReader::new(&sent[..]);
    let (status, headers) = head(&mut reader).unwrap();
    assert_eq!(status, 503);
    assert!(chunked(&headers));
    let answered = Answered { status, headers, body: Vec::new() };
    assert!(answered.attended() && answered.header("content-type") == Some("text/html; charset=utf-8"));
    let mut body = Vec::new();
    Dechunk { inner: reader, left: 0, ended: false }.read_to_end(&mut body).unwrap();
    assert_eq!(body, b"hello");
  }
}
