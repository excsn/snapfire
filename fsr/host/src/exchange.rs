//! The headers of the request being handled and what its bodies add to the response, `headers`, `cookies` and `response` in a body.

use http::header::{HeaderMap, HeaderName, HeaderValue, SET_COOKIE};
use snapfire_fsr_runtime::{Exchange, HeaderOp, Reply};

tokio::task_local! {
  /// The exchange of the request being handled, which every context the host builds for it shares.
  pub(crate) static EXCHANGE: Exchange;
}

/// The exchange of a request that came with `headers`. A value that is not text is left out.
pub(crate) fn of(headers: &HeaderMap) -> Exchange {
  Exchange::new(headers.iter().filter_map(|(name, value)| Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))))
}

/// Writes what the request's bodies added onto the response about to be sent, in the order they added it. `secure` is what the deployment sends its own cookies with.
pub(crate) fn write(exchange: &Exchange, headers: &mut HeaderMap, secure: bool) {
  for reply in exchange.send() {
    let (op, name, value) = match reply {
      Reply::Header { op, name, value } => (op, name, value),
      Reply::Cookie(cookie) => (HeaderOp::Append, SET_COOKIE.as_str().to_owned(), cookie.header(secure)),
    };
    let (Ok(name), Ok(value)) = (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(&value)) else {
      tracing::error!(target: "fsr::exchange", header = %name, "a header a body wrote cannot be sent");
      continue;
    };
    match op {
      HeaderOp::Set => {
        headers.insert(name, value);
      }
      HeaderOp::Append => {
        headers.append(name, value);
      }
      HeaderOp::Delete => {
        headers.remove(name);
      }
    }
  }
}
