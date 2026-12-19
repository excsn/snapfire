//! Installing the trace collector and serving what it kept.
//!
//! Every application wants the same three lines, so they live here rather than
//! in each `main`. `install` is for a host that logs through `tracing`'s
//! default; `install_with` composes beside a layer that already owns the
//! events, which is what an application using `fibre_logging` needs.

use tracing_subscriber::layer::SubscriberExt;

pub use fibre_logging::InitResult as LoggingGuard;
pub use fibre_tracing::{Span, Trace, TraceLayer, Traces};

/// The collector as a layer, for an application whose framework sets the
/// global subscriber itself and takes extra layers to compose into it.
pub fn layer() -> (TraceLayer, Traces) {
  fibre_tracing::layer()
}

/// The collector, set as the global subscriber. Returns the handle to read it
/// through. Answers `None` when a subscriber is already set, which is not an
/// error: it means something else owns the dispatcher and no trace is kept.
pub fn install() -> Option<Traces> {
  let (layer, traces) = fibre_tracing::layer();
  match tracing::subscriber::set_global_default(tracing_subscriber::registry().with(layer)) {
    Ok(()) => Some(traces),
    Err(_) => None,
  }
}

/// `install` beside a layer that is already handling the events. Only the
/// subscriber is set, never the `log` bridge, since whoever built that layer
/// has usually taken it.
pub fn install_with<L>(other: L) -> Option<Traces>
where
  L: tracing_subscriber::Layer<tracing_subscriber::Registry> + Send + Sync + 'static,
{
  let (layer, traces) = fibre_tracing::layer();
  let composed = tracing_subscriber::registry().with(other).with(layer);
  match tracing::subscriber::set_global_default(composed) {
    Ok(()) => Some(traces),
    Err(_) => None,
  }
}

/// The pair every application wants: `fibre_logging` taking the events out to
/// its appenders and `fibre_tracing` keeping the spans, composed on one
/// registry. The guard has to be held, since its `Drop` flushes the appenders.
///
/// A missing or unreadable configuration is not fatal. The collector is
/// installed alone and the reason is returned, so an example still traces.
pub fn observe(config: &std::path::Path) -> (Option<Traces>, Option<fibre_logging::InitResult>, Option<String>) {
  match fibre_logging::init::layer_from_file(config) {
    Ok((logging, guard)) => (install_with(logging), Some(guard), None),
    Err(e) => (install(), None, Some(e.to_string())),
  }
}

/// The logging configuration `fsr serve` and `fsr dev` read beside a project's `config/`.
pub const LOGGING_FILE: &str = "fibre_logging.yaml";

/// A layer over the plain registry, boxed so either kind of logging fits.
pub type BoxedLayer = Box<dyn tracing_subscriber::Layer<tracing_subscriber::Registry> + Send + Sync>;

/// The layer that takes a project's events out: `fibre_logging` from
/// [`LOGGING_FILE`] under `root` when there is one, else warnings and errors
/// written to `fallback`, with a component's `console` calls from debug up. A file that does not load falls back too, and the
/// reason is returned. The guard flushes `fibre_logging`'s appenders on drop.
pub fn project_logging<W>(root: &std::path::Path, fallback: W) -> (BoxedLayer, Option<fibre_logging::InitResult>, Option<String>)
where
  W: for<'w> tracing_subscriber::fmt::MakeWriter<'w> + Send + Sync + 'static,
{
  use tracing_subscriber::Layer;
  let config = root.join(LOGGING_FILE);
  let mut why = None;
  if config.is_file() {
    match fibre_logging::init::layer_from_file(&config) {
      Ok((logging, guard)) => return (Box::new(logging), Some(guard), None),
      Err(e) => why = Some(format!("{}: {e}", config.display())),
    }
  }
  let filter = tracing_subscriber::filter::Targets::new().with_default(tracing::Level::WARN).with_target(snapfire_fsr_ir::interp::CONSOLE_TARGET, tracing::Level::DEBUG);
  let plain = tracing_subscriber::fmt::layer().with_writer(fallback).with_ansi(false).with_filter(filter);
  (Box::new(plain), None, why)
}

/// [`project_logging`] to stderr set as the global subscriber, with the
/// collector beside it when `collect`. Returns the collector's handle, the
/// guard to hold for the life of the process and why the file did not load.
pub fn observe_project(root: &std::path::Path, collect: bool) -> (Option<Traces>, Option<fibre_logging::InitResult>, Option<String>) {
  let (logging, guard, why) = project_logging(root, std::io::stderr);
  let traces = match collect {
    true => install_with(logging),
    false => {
      let _ = tracing::subscriber::set_global_default(tracing_subscriber::registry().with(logging));
      None
    }
  };
  (traces, guard, why)
}

/// One trace as the value a route answers with: the spans in the order they
/// opened, each with its parent's index in `spans`, its depth, when it started
/// and how long it was open.
pub fn to_value(traces: &[Trace]) -> snapfire_fsr_core::Value {
  use snapfire_fsr_core::{Value, ValueMap};
  let ms = |d: std::time::Duration| Value::F64((d.as_secs_f64() * 1000.0 * 1000.0).round() / 1000.0);
  Value::Seq(
    traces
      .iter()
      .map(|trace| {
        let mut out = ValueMap::default();
        out.insert("id".to_owned(), Value::Int(trace.id as i128));
        out.insert("ms".to_owned(), ms(trace.duration));
        out.insert(
          "spans".to_owned(),
          Value::Seq(
            trace
              .spans
              .iter()
              .map(|span| {
                let mut row = ValueMap::default();
                row.insert("name".to_owned(), Value::str(span.name.to_owned()));
                row.insert("parent".to_owned(), span.parent.map_or(Value::Null, |at| Value::Int(at as i128)));
                row.insert("depth".to_owned(), Value::Int(span.depth as i128));
                row.insert("at".to_owned(), ms(span.at));
                row.insert("ms".to_owned(), ms(span.duration));
                if let Some(outcome) = span.outcome() {
                  row.insert("outcome".to_owned(), Value::str(outcome.to_owned()));
                }
                let mut fields = ValueMap::default();
                for (key, value) in &span.fields {
                  if !key.starts_with("fibre.") {
                    fields.insert(key.clone(), Value::str(value.to_string()));
                  }
                }
                row.insert("fields".to_owned(), Value::Map(fields));
                Value::Map(row)
              })
              .collect(),
          ),
        );
        Value::Map(out)
      })
      .collect(),
  )
}

/// One trace as `to_value` writes each of its entries.
pub fn one_value(trace: &Trace) -> snapfire_fsr_core::Value {
  match to_value(std::slice::from_ref(trace)) {
    snapfire_fsr_core::Value::Seq(mut items) if items.len() == 1 => items.remove(0),
    other => other,
  }
}

/// The script a page on a `trace.inline` path ends with: `trace` as `one_value` writes it, `<` escaped so the text cannot close the script.
pub fn tail_script(trace: &Trace) -> String {
  let json = snapfire_fsr_core::json::stringify(&one_value(trace), "", snapfire_fsr_core::json::Integers::Digits).unwrap_or_else(|_| "null".to_owned()).replace('<', "\\u003c");
  format!("<script type=\"application/json\" id=\"sf-trace\">{json}</script>")
}

/// `Server-Timing` for one trace: an entry per span, so per-step cost shows in
/// devtools with no collector running. Under `fsr dev` only; nothing about a
/// source should reach a client in production.
pub fn server_timing(trace: &Trace) -> String {
  trace
    .spans
    .iter()
    .skip(1)
    .enumerate()
    .map(|(i, span)| {
      let name = format!("{}{}", span.name, i);
      match span.fields.get("id").or_else(|| span.fields.get("module")).or_else(|| span.fields.get("method")) {
        Some(what) => format!("{name};dur={:.1};desc=\"{}\"", span.duration.as_secs_f64() * 1000.0, what),
        None => format!("{name};dur={:.1}", span.duration.as_secs_f64() * 1000.0),
      }
    })
    .collect::<Vec<_>>()
    .join(", ")
}

/// Keeps a request's root open while its body is produced, so a page that streams has its work in the trace and its real duration.
pub(crate) struct InTrace {
  inner: crate::Body,
  root: tracing::Span,
}

impl InTrace {
  pub(crate) fn new(inner: crate::Body, root: tracing::Span) -> Self {
    Self { inner, root }
  }
}

impl http_body::Body for InTrace {
  type Data = bytes::Bytes;
  type Error = std::io::Error;

  fn poll_frame(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
    let this = &mut *self;
    let _inside = this.root.enter();
    std::pin::Pin::new(&mut this.inner).poll_frame(cx)
  }

  fn is_end_stream(&self) -> bool {
    self.inner.is_end_stream()
  }

  fn size_hint(&self) -> http_body::SizeHint {
    self.inner.size_hint()
  }
}

/// A page body that ends with [`tail_script`] of its own request. It keeps the request's root span open until the body ends, so the trace holds every span the request ran, the session save included. A document's last chunk is held until the body ends, then written with the script before its `</body>`. A document that goes on to write its fills is not held: each chunk goes out as it is written and the script follows the last fill.
pub(crate) struct TraceTail {
  inner: crate::Body,
  held: Option<bytes::Bytes>,
  /// Whether the body is a document followed by its fills, which waits on loaders between chunks.
  fills: bool,
  root: tracing::Span,
  started: std::time::Instant,
  traces: Traces,
  ended: bool,
}

impl TraceTail {
  pub(crate) fn new(inner: crate::Body, fills: bool, root: tracing::Span, started: std::time::Instant, traces: Traces) -> Self {
    Self { inner, held: None, fills, root, started, traces, ended: false }
  }

  fn tail(&mut self) -> bytes::Bytes {
    let held = self.held.take().unwrap_or_default();
    let root = std::mem::replace(&mut self.root, tracing::Span::none());
    let Some(mut trace) = root.id().and_then(|id| self.traces.of_span(id.into_u64())) else {
      return held;
    };
    trace.duration = self.started.elapsed();
    if let Some(root) = trace.spans.first_mut() {
      root.duration = trace.duration.saturating_sub(root.at);
    }
    let script = tail_script(&trace);
    let at = held.windows(7).rposition(|w| w == b"</body>").unwrap_or(held.len());
    let mut out = Vec::with_capacity(held.len() + script.len());
    out.extend_from_slice(&held[..at]);
    out.extend_from_slice(script.as_bytes());
    out.extend_from_slice(&held[at..]);
    bytes::Bytes::from(out)
  }
}

impl http_body::Body for TraceTail {
  type Data = bytes::Bytes;
  type Error = std::io::Error;

  fn poll_frame(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Option<Result<http_body::Frame<bytes::Bytes>, std::io::Error>>> {
    use std::task::Poll;
    loop {
      if self.ended {
        return Poll::Ready(None);
      }
      match std::pin::Pin::new(&mut self.inner).poll_frame(cx) {
        Poll::Pending => return Poll::Pending,
        Poll::Ready(Some(Ok(frame))) => match frame.into_data() {
          Ok(data) if self.fills => return Poll::Ready(Some(Ok(http_body::Frame::data(data)))),
          Ok(data) => {
            if let Some(previous) = self.held.replace(data) {
              return Poll::Ready(Some(Ok(http_body::Frame::data(previous))));
            }
          }
          Err(frame) => return Poll::Ready(Some(Ok(frame))),
        },
        Poll::Ready(Some(Err(error))) => return Poll::Ready(Some(Err(error))),
        Poll::Ready(None) => {
          self.ended = true;
          let tail = self.tail();
          return Poll::Ready(Some(Ok(http_body::Frame::data(tail))));
        }
      }
    }
  }
}
