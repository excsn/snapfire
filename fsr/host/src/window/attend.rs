//! The host's half of a window in another process: what answers the requests and takes the messages a [`super::Relay`] carries to it.

use std::sync::Arc;

use bytes::Bytes;
use fibre::mpsc;
use http::{Method, Request, Response, StatusCode};
use http_body_util::BodyExt;
use parking_lot::Mutex;

use super::look::LOOKED;
use super::relay::{BRIDGE, REQUEST, SCRIPTS, TOKEN, headers_of, headers_onto, pack, unpack};
use super::{Attended, Handler, Pushes};
use crate::{Body, Host};

/// A host started for a window in another process and, once that window has asked for anything, what serves it. The window is served by this host until the process ends.
pub(crate) struct Attending {
  told: Attended,
  attached: std::sync::OnceLock<Attached>,
}

struct Attached {
  handler: Handler,
  pushes: Pushes,
  /// Where the scripts for the page go.
  sink: Arc<Mutex<mpsc::UnboundedSyncSender<String>>>,
  /// The scripts emitted before the window first asked for them.
  waiting: Mutex<Option<mpsc::UnboundedAsyncReceiver<String>>>,
}

impl Attending {
  pub(crate) fn new(told: Attended) -> Self {
    Self { told, attached: std::sync::OnceLock::new() }
  }
}

fn full(status: StatusCode, body: Vec<u8>) -> Response<Body> {
  let mut response = Response::new(http_body_util::Full::new(Bytes::from(body)).map_err(|never| match never {}).boxed_unsync());
  *response.status_mut() = status;
  response
}

/// Answers `request` when it is the attended window's and gives it back when it is not.
pub(crate) async fn attend(host: &Arc<Host>, request: Request<Bytes>) -> Result<Response<Body>, Request<Bytes>> {
  let Some(attending) = host.attending.as_ref() else { return Err(request) };
  let named = request.headers().get(TOKEN).and_then(|token| token.to_str().ok());
  if !request.uri().path().starts_with("/__fsr/window/") || named != Some(attending.told.token.as_str()) {
    return Err(request);
  }
  let attached = attending.attached.get_or_init(|| Attached::over(host.clone(), &attending.told));
  let mut response = match (request.method(), request.uri().path()) {
    (&Method::POST, REQUEST) => attached.answer(request.body()).await,
    (&Method::POST, BRIDGE) => {
      attached.pushes.take(&String::from_utf8_lossy(request.body()));
      full(StatusCode::NO_CONTENT, Vec::new())
    }
    (&Method::GET, SCRIPTS) => attached.scripts(host),
    (&Method::POST, LOOKED) => match super::look::looked(request.body()) {
      true => full(StatusCode::NO_CONTENT, Vec::new()),
      false => full(StatusCode::BAD_REQUEST, Vec::new()),
    },
    _ => full(StatusCode::NOT_FOUND, Vec::new()),
  };
  response.headers_mut().insert(TOKEN, http::HeaderValue::from_static("1"));
  Ok(response)
}

impl Attached {
  fn over(host: Arc<Host>, told: &Attended) -> Self {
    // What the page opens is numbered apart from what it opened under the host before this one, so a message meant for that one names nothing here.
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.subsec_nanos() as u64);
    let first = (nanos << 20) | 1;
    let handler = super::scheme_numbered(host, tokio::runtime::Handle::current(), told.cookies.clone(), told.log, first);
    let (sink, waiting) = mpsc::unbounded();
    let sink = Arc::new(Mutex::new(sink));
    let emitting = sink.clone();
    let emit = move |script| {
      let _ = emitting.lock().send(script);
    };
    let pushes = handler.pushes(emit).expect("a handler over a host carries its pushes");
    super::look::attended_over(sink.clone());
    Self { handler, pushes, sink, waiting: Mutex::new(Some(waiting.to_async())) }
  }

  async fn answer(&self, packed: &[u8]) -> Response<Body> {
    let Some((head, body)) = unpack(packed) else { return full(StatusCode::BAD_REQUEST, Vec::new()) };
    let mut request = Request::new(body.to_vec());
    if let Some(method) = head.get("method").and_then(serde_json::Value::as_str).and_then(|method| Method::from_bytes(method.as_bytes()).ok()) {
      *request.method_mut() = method;
    }
    if let Some(uri) = head.get("uri").and_then(serde_json::Value::as_str).and_then(|uri| uri.parse().ok()) {
      *request.uri_mut() = uri;
    }
    headers_onto(&head, request.headers_mut());
    let (answered, answer) = tokio::sync::oneshot::channel();
    self.handler.answer(request, Box::new(move |response| drop(answered.send(response))));
    let Ok(response) = answer.await else { return full(StatusCode::INTERNAL_SERVER_ERROR, Vec::new()) };
    let (parts, body) = response.into_parts();
    let head = serde_json::json!({ "status": parts.status.as_u16(), "headers": headers_of(&parts.headers) });
    full(StatusCode::OK, pack(&head, &body))
  }

  /// The scripts for the page, a line each, for as long as the window reads them. A window that asks again lost what it was reading, so everything its page had open is let go.
  fn scripts(&self, host: &Host) -> Response<Body> {
    let scripts = self.waiting.lock().take().unwrap_or_else(|| {
      let (sink, scripts) = mpsc::unbounded();
      *self.sink.lock() = sink;
      self.pushes.reset();
      scripts.to_async()
    });
    let opening = futures_util::stream::once(async { Ok::<_, std::io::Error>(http_body::Frame::data(Bytes::from_static(b"\n"))) });
    let lines = futures_util::stream::unfold((scripts, Box::pin(host.drained())), |(mut scripts, mut drained)| async move {
      tokio::select! {
        script = scripts.recv() => script.ok().map(|script| (Ok(http_body::Frame::data(Bytes::from(script + "\n"))), (scripts, drained))),
        _ = &mut drained => None,
      }
    });
    let mut response = Response::new(http_body_util::StreamBody::new(futures_util::StreamExt::chain(opening, lines)).boxed_unsync());
    response.headers_mut().insert(http::header::CONTENT_TYPE, http::HeaderValue::from_static("text/plain; charset=utf-8"));
    response
  }
}
