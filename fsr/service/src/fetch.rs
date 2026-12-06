//! The built-in fetch service: `fetch(url, init)` in a body is a call to [`FETCH_SERVICE`]'s [`FETCH_METHOD`], so it goes through the service layer's interceptors, data cache and traces like any backend call. Its transport reaches only the origins it was given and answers the `Response` value a body reads `status`, `ok`, `text()` and `json()` from.

#[cfg(feature = "http")]
use snapfire_fsr_core::Value;

use crate::contract::{Contract, Field, Method, Service, Type};

pub use snapfire_fsr_core::ext::{FETCH_METHOD, FETCH_SERVICE};

/// The contract of [`FETCH_SERVICE`]: `url` a string, `init` anything `fetch` takes, the answer a `Response`.
pub fn fetch_contract() -> Contract {
  let request = Method::new(vec![Field::new("url", Type::Str).present(true), Field::new("init", Type::optional(Type::Dynamic))], Type::Dynamic);
  Contract::new().service(FETCH_SERVICE, Service::new().method(FETCH_METHOD, request))
}

/// The origins a fetch may reach.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FetchOrigins {
  /// Every origin: a terminal program, which reaches the network as the person running it does.
  Any,
  /// Only these, each `scheme://host` with an optional port, as `[fetch] origins` names them.
  Listed(Vec<String>),
}

impl FetchOrigins {
  pub fn listed(origins: impl IntoIterator<Item = String>) -> Self {
    Self::Listed(origins.into_iter().map(|origin| origin.trim_end_matches('/').to_ascii_lowercase()).collect())
  }

  /// Whether `url` is on an origin these allow.
  pub fn allows(&self, url: &str) -> bool {
    match self {
      Self::Any => true,
      Self::Listed(listed) => origin_of(url).is_some_and(|origin| listed.contains(&origin)),
    }
  }
}

/// `scheme://host[:port]` of `url`, lowercased; `None` when it is not an absolute `http` or `https` URL.
pub fn origin_of(url: &str) -> Option<String> {
  let (scheme, rest) = url.split_once("://")?;
  let scheme = scheme.to_ascii_lowercase();
  if scheme != "http" && scheme != "https" {
    return None;
  }
  let authority = rest.split(['/', '?', '#']).next().filter(|host| !host.is_empty())?;
  let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
  Some(format!("{scheme}://{}", host.to_ascii_lowercase()))
}

/// What `init` asks for: the method, the headers in order and the body's bytes.
#[cfg(feature = "http")]
fn request_of(init: Option<&Value>) -> Result<(String, Vec<(String, String)>, Option<Vec<u8>>), String> {
  let Some(Value::Map(init)) = init else { return Ok(("GET".to_owned(), Vec::new(), None)) };
  let method = match init.get("method") {
    Some(Value::Str(method)) => method.to_ascii_uppercase(),
    None | Some(Value::Null | Value::Undefined) => "GET".to_owned(),
    Some(other) => return Err(format!("a method of {other:?}")),
  };
  let mut headers = Vec::new();
  match init.get("headers") {
    Some(Value::Map(given)) => {
      for (name, value) in given.iter() {
        headers.push((name.to_string(), text_of(value)?));
      }
    }
    Some(Value::Seq(pairs)) => {
      for pair in pairs.iter() {
        let Value::Seq(pair) = pair else { return Err("a header that is not a [name, value] pair".to_owned()) };
        let (Some(name), Some(value)) = (pair.get(0), pair.get(1)) else { return Err("a header that is not a [name, value] pair".to_owned()) };
        headers.push((text_of(name)?, text_of(value)?));
      }
    }
    None | Some(Value::Null | Value::Undefined) => {}
    Some(other) => return Err(format!("headers of {other:?}")),
  }
  let body = match init.get("body") {
    None | Some(Value::Null | Value::Undefined) => None,
    Some(Value::Str(text)) => Some(text.as_bytes().to_vec()),
    Some(Value::Bytes(bytes)) => Some(bytes.clone()),
    Some(other) => return Err(format!("a body of {other:?}; send text or bytes, `JSON.stringify` for an object")),
  };
  Ok((method, headers, body))
}

#[cfg(feature = "http")]
fn text_of(value: &Value) -> Result<String, String> {
  match value {
    Value::Str(text) => Ok(text.to_string()),
    Value::Int(n) => Ok(n.to_string()),
    Value::F64(n) => Ok(n.to_string()),
    Value::Bool(b) => Ok(b.to_string()),
    other => Err(format!("a header value of {other:?}")),
  }
}

#[cfg(feature = "http")]
pub use transport::{FetchTransport, FETCH_TIMEOUT};

#[cfg(feature = "http")]
mod transport {
  use std::sync::Arc;

  use futures_util::future::BoxFuture;
  use snapfire_fsr_core::Value;
  use snapfire_fsr_runtime::{FailureKind, HttpResponse};

  use super::{request_of, FetchOrigins};
  use crate::call::Call;
  use crate::transport::Transport;
  use snapfire_fsr_core::ext::ServiceError;

  /// How long one fetch may take, the response read whole included.
  pub const FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

  /// The transport of [`super::FETCH_SERVICE`]: an HTTP request to `url` when it is on an allowed origin.
  pub struct FetchTransport {
    origins: FetchOrigins,
    client: std::sync::OnceLock<Result<Arc<fibre_http::AsyncClient>, String>>,
  }

  impl FetchTransport {
    pub fn new(origins: FetchOrigins) -> Self {
      Self { origins, client: std::sync::OnceLock::new() }
    }
  }

  impl Transport for FetchTransport {
    fn call(&self, call: Call) -> BoxFuture<'static, Result<Value, ServiceError>> {
      let failed = |kind: FailureKind, message: String| ServiceError::new(kind, &call.service, &call.method, message);
      let url = match call.args.get("url") {
        Some(Value::Str(url)) => url.to_string(),
        other => {
          let error = failed(FailureKind::Invalid, format!("fetch: a URL of {other:?}"));
          return Box::pin(async move { Err(error) });
        }
      };
      if !self.origins.allows(&url) {
        let origin = super::origin_of(&url).unwrap_or_else(|| url.clone());
        let error = failed(FailureKind::Forbidden, format!("fetch: `{origin}` is not an origin this application reaches; name it in `[fetch] origins`"));
        return Box::pin(async move { Err(error) });
      }
      let (method, headers, body) = match request_of(call.args.get("init")) {
        Ok(asked) => asked,
        Err(why) => {
          let error = failed(FailureKind::Invalid, format!("fetch {url}: {why}"));
          return Box::pin(async move { Err(error) });
        }
      };
      let client = match self.client.get_or_init(|| fibre_http::AsyncClient::builder().timeout(FETCH_TIMEOUT).build_async().map(Arc::new).map_err(|e| e.to_string())) {
        Ok(client) => client.clone(),
        Err(why) => {
          let error = failed(FailureKind::Unavailable, format!("fetch: no HTTP client: {why}"));
          return Box::pin(async move { Err(error) });
        }
      };
      let (service, name) = (call.service.clone(), call.method.clone());
      Box::pin(async move {
        let failed = |kind: FailureKind, message: String| ServiceError::new(kind, &service, &name, message);
        let method = http::Method::from_bytes(method.as_bytes()).map_err(|_| failed(FailureKind::Invalid, format!("fetch {url}: a method of `{method}`")))?;
        let mut request = client.request(method, &url);
        for (name, value) in &headers {
          request = request.header(name, value);
        }
        if let Some(body) = body {
          request = request.body(body);
        }
        let unsent = |e: fibre_http::Error| match e {
          fibre_http::Error::Timeout => failed(FailureKind::Timeout, format!("fetch {url}: no answer within {} s", FETCH_TIMEOUT.as_secs())),
          e => failed(FailureKind::Unavailable, format!("fetch {url}: {e}")),
        };
        let response = request.send().await.map_err(unsent)?;
        let status = response.status().as_u16();
        let headers: Vec<(String, String)> = response.headers().iter().filter_map(|(name, value)| value.to_str().ok().map(|value| (name.as_str().to_owned(), value.to_owned()))).collect();
        let bytes = response.into_body().bytes().await.map_err(unsent)?;
        let mut answered = HttpResponse::new(status);
        answered.headers = headers;
        answered.body = bytes.to_vec();
        Ok(answered.to_value())
      })
    }
  }
}
