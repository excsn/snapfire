//! Values a request marked as server only, `taint(value, why)`, kept out of every response to the browser. The outgoing bytes are searched for each value as a response writes it: as it is, inside JSON or a script element, escaped as HTML text or an attribute and percent-encoded in a URL.

use std::pin::Pin;
use std::task::{Context, Poll};

use aho_corasick::{AhoCorasick, AhoCorasickKind};
use bytes::Bytes;
use http_body::{Body as HttpBody, Frame, SizeHint};
use snapfire_fsr_core::ext::Taints;

tokio::task_local! {
  /// The marked values of the request being handled, which every context the host builds for it shares.
  pub(crate) static TAINTS: Taints;
}

/// The characters `encodeURIComponent` leaves as they are, besides letters and digits.
const URI_COMPONENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~').remove(b'*').remove(b'\'').remove(b'(').remove(b')');

/// `text` with `&`, `<` and whichever of `>` and `"` are asked for written as entities: the escapes FSR's renderers use for text and attributes.
fn html_escaped(text: &str, gt: bool, quote: bool) -> String {
  let mut out = String::with_capacity(text.len());
  for c in text.chars() {
    match c {
      '&' => out.push_str("&amp;"),
      '<' => out.push_str("&lt;"),
      '>' if gt => out.push_str("&gt;"),
      '"' if quote => out.push_str("&quot;"),
      c => out.push(c),
    }
  }
  out
}

/// Every way a response can write `text`.
fn written_forms(text: &str) -> Vec<String> {
  let quoted = |json: String| json[1..json.len() - 1].to_owned();
  let json = serde_json::Value::String(text.to_owned());
  let mut forms = Vec::new();
  for inner in [text.to_owned(), quoted(json.to_string()), quoted(snapfire_fsr_payload::html::script_json(&json))] {
    for (gt, quote) in [(false, false), (true, false), (false, true), (true, true)] {
      forms.push(html_escaped(&inner, gt, quote));
    }
    forms.push(inner);
  }
  forms.push(form_urlencoded::byte_serialize(text.as_bytes()).collect());
  forms.push(percent_encoding::utf8_percent_encode(text, URI_COMPONENT).to_string());
  forms.sort();
  forms.dedup();
  forms
}

/// A search over the written forms of the values marked so far, with the reason each form was marked for.
pub(crate) struct Tainted {
  matcher: AhoCorasick,
  reasons: Vec<String>,
  /// The longest form less one byte: what a search across two chunks keeps of the first.
  overlap: usize,
  /// How many values the list held when this was built.
  built_over: usize,
}

impl Tainted {
  /// The search over everything `taints` holds now; `None` when it holds nothing.
  pub(crate) fn of(taints: &Taints) -> Option<Self> {
    let marked = taints.marked();
    if marked.is_empty() {
      return None;
    }
    let mut patterns = Vec::new();
    let mut reasons = Vec::new();
    for (text, why) in &marked {
      for form in written_forms(text) {
        patterns.push(form);
        reasons.push(why.clone());
      }
    }
    let overlap = patterns.iter().map(String::len).max().unwrap_or(1) - 1;
    let matcher = AhoCorasick::builder().kind(Some(AhoCorasickKind::NoncontiguousNFA)).build(&patterns).expect("literal patterns build");
    Some(Self { matcher, reasons, overlap, built_over: marked.len() })
  }

  /// The reason a value `bytes` carries was marked for, when it carries one.
  pub(crate) fn found(&self, bytes: &[u8]) -> Option<&str> {
    self.matcher.find(bytes).map(|hit| self.reasons[hit.pattern().as_usize()].as_str())
  }
}

/// The reason one of `taints` was marked for, when `bytes` carries it.
pub(crate) fn found_in(taints: &Taints, bytes: &[u8]) -> Option<String> {
  Tainted::of(taints).and_then(|tainted| tainted.found(bytes).map(str::to_owned))
}

/// What a refusal says: the reason, never the value.
pub(crate) fn refusal(why: &str) -> String {
  format!("the response would carry a value marked server only: {why}")
}

/// A response body that ends with an error at the first chunk carrying a marked value. The search is rebuilt when a value is marked while the body streams, and keeps the tail of each chunk so a value split across two is found.
pub(crate) struct Guarded<B> {
  inner: B,
  taints: Taints,
  tainted: Option<Tainted>,
  tail: Vec<u8>,
  refused: bool,
}

impl<B> Guarded<B> {
  pub(crate) fn new(inner: B, taints: Taints) -> Self {
    Self { inner, taints, tainted: None, tail: Vec::new(), refused: false }
  }
}

impl<B> HttpBody for Guarded<B>
where
  B: HttpBody<Data = Bytes, Error = std::io::Error> + Unpin,
{
  type Data = Bytes;
  type Error = std::io::Error;

  fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
    if self.refused {
      return Poll::Ready(None);
    }
    let polled = Pin::new(&mut self.inner).poll_frame(cx);
    let Poll::Ready(Some(Ok(frame))) = polled else { return polled };
    let Some(chunk) = frame.data_ref() else { return Poll::Ready(Some(Ok(frame))) };
    let this = &mut *self;
    if this.taints.is_empty() {
      return Poll::Ready(Some(Ok(frame)));
    }
    if this.tainted.as_ref().is_none_or(|tainted| tainted.built_over != this.taints.len()) {
      this.tainted = Tainted::of(&this.taints);
    }
    let Some(tainted) = &this.tainted else { return Poll::Ready(Some(Ok(frame))) };
    this.tail.extend_from_slice(chunk);
    if let Some(why) = tainted.found(&this.tail) {
      let message = refusal(why);
      tracing::warn!(target: "fsr::taint", "{message}; the response was cut off");
      this.refused = true;
      return Poll::Ready(Some(Err(std::io::Error::other(message))));
    }
    let keep = this.tail.len().min(tainted.overlap);
    let drop = this.tail.len() - keep;
    this.tail.drain(..drop);
    Poll::Ready(Some(Ok(frame)))
  }

  fn is_end_stream(&self) -> bool {
    self.refused || self.inner.is_end_stream()
  }

  fn size_hint(&self) -> SizeHint {
    self.inner.size_hint()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn each_written_form_of_a_marked_value_is_found_and_ordinary_text_is_not() {
    let taints = Taints::default();
    taints.mark("sk_live_a\"b<c>&d", "the key").unwrap();
    let tainted = Tainted::of(&taints).unwrap();
    for written in ["sk_live_a\"b<c>&d", "sk_live_a\\\"b<c>&d", "sk_live_a\\\"b\\u003cc>&d", "sk_live_a&quot;b&lt;c&gt;&amp;d", "sk_live_a\"b&lt;c>&amp;d", "sk_live_a%22b%3Cc%3E%26d"] {
      assert_eq!(tainted.found(format!("<p>{written}</p>").as_bytes()), Some("the key"), "{written}");
    }
    assert_eq!(tainted.found(b"<p>sk_live_other</p>"), None);
  }
}
