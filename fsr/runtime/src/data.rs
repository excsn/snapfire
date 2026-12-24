use snapfire_fsr_core::ext::FailureKind;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use snapfire_fsr_core::{Data, DataSourceId};

use crate::ctx::RequestCtx;

#[derive(Debug, Clone, thiserror::Error)]
#[non_exhaustive]
pub struct LoadError {
  pub source_id: String,
  pub message: String,
  /// What kind of failure: the `fail` a body raised names one, anything else is `Internal`.
  pub kind: FailureKind,
  /// The service call that failed, `service.method`, when one did.
  pub call: Option<String>,
}

impl std::fmt::Display for LoadError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match &self.call {
      Some(call) => write!(f, "data source {}: {call} failed ({}): {}", self.source_id, self.kind.as_str(), self.message),
      None => write!(f, "data source {}: {}", self.source_id, self.message),
    }
  }
}

impl LoadError {
  pub fn new(source_id: impl Into<String>, message: impl Into<String>) -> Self {
    Self { source_id: source_id.into(), message: message.into(), kind: FailureKind::Internal, call: None }
  }

  /// What a body's failure is to the source it ran in, keeping its kind and the call that raised it.
  pub fn failed(source_id: impl Into<String>, fail: snapfire_fsr_core::ext::Fail) -> Self {
    Self { source_id: source_id.into(), message: fail.message, kind: fail.kind, call: fail.call }
  }

  pub fn with_kind(mut self, kind: FailureKind) -> Self {
    self.kind = kind;
    self
  }
}

pub trait DataSource: Send + Sync {
  fn load(&self, ctx: &RequestCtx) -> BoxFuture<'static, Result<Data, LoadError>>;
}

struct FnSource<F>(F);

impl<F, Fut> DataSource for FnSource<F>
where
  F: Fn(RequestCtx) -> Fut + Send + Sync,
  Fut: Future<Output = Result<Data, LoadError>> + Send + 'static,
{
  fn load(&self, ctx: &RequestCtx) -> BoxFuture<'static, Result<Data, LoadError>> {
    Box::pin((self.0)(ctx.clone()))
  }
}

#[derive(Default)]
pub struct DataSources {
  sources: IndexMap<String, Arc<dyn DataSource>>,
}

impl DataSources {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn insert(&mut self, id: impl Into<String>, source: Arc<dyn DataSource>) {
    self.sources.insert(id.into(), source);
  }

  pub fn insert_fn<F, Fut>(&mut self, id: impl Into<String>, f: F)
  where
    F: Fn(RequestCtx) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Data, LoadError>> + Send + 'static,
  {
    self.insert(id, Arc::new(FnSource(f)));
  }

  pub fn get(&self, id: &DataSourceId) -> Option<&Arc<dyn DataSource>> {
    self.sources.get(&id.0)
  }
}

/// How much of the request a source reads, so a load may be answered from a
/// memo shared across requests that agree on exactly that much. A key carries
/// the value of every request part the source reads. `None` is "never
/// memoize": the source reads something no key can carry, such as the session
/// or the clock.
///
/// The key must be complete. A source keyed without something it reads
/// serves one request's data to another, so a keyer widens to `None` rather
/// than guessing.
pub trait LoadKeyer: Send + Sync {
  fn key(&self, source: &DataSourceId, ctx: &RequestCtx) -> Option<String>;

  /// How long a request may keep a load of `source` it ran under a key.
  fn keep(&self, source: &DataSourceId) -> Keep {
    let _ = source;
    Keep::Memo
  }
}

/// How long a request may keep a load it ran. A warm pass keeps what it loads whatever this says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Keep {
  /// Not at all: the next request runs the loader again.
  Never,
  /// As long as the load memo keeps anything.
  Memo,
  /// No longer than this, nor than the memo's own lifetime.
  For(Duration),
}

/// Memoizes nothing, which is what a runtime built by hand gets.
pub struct NoLoadKey;

impl LoadKeyer for NoLoadKey {
  fn key(&self, _source: &DataSourceId, _ctx: &RequestCtx) -> Option<String> {
    None
  }
}
