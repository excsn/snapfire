//! Where a memo entry past its `ttl` and inside its `stale` window is
//! refreshed: the stale answer is served at once and the work that makes the
//! next one runs on a [`Spawn`], one refresh per key at a time.

use std::collections::HashSet;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use parking_lot::Mutex;

/// Runs work in the background. `false` when nothing can run it now, so the caller does the work itself.
pub trait Spawn: Send + Sync {
  fn spawn(&self, work: BoxFuture<'static, ()>) -> bool;
}

/// Runs the refresh of a stale memo entry on its [`Spawn`], one per key at a time. Unbound by default, where nothing runs in the background. A clone shares the keys being refreshed.
#[derive(Clone, Default)]
pub struct Refresher {
  spawn: Option<Arc<dyn Spawn>>,
  running: Arc<Mutex<HashSet<String>>>,
}

impl Refresher {
  pub fn new(spawn: Arc<dyn Spawn>) -> Self {
    Self { spawn: Some(spawn), running: Arc::default() }
  }

  pub fn is_bound(&self) -> bool {
    self.spawn.is_some()
  }

  /// Runs `work` in the background unless a refresh of `key` is already running, in which case `work` is dropped. `false` when nothing can run it, so the caller runs it in place.
  pub fn refresh(&self, key: String, work: BoxFuture<'static, ()>) -> bool {
    let Some(spawn) = &self.spawn else { return false };
    if !self.running.lock().insert(key.clone()) {
      return true;
    }
    let done = Running { key: Some(key), running: self.running.clone() };
    spawn.spawn(Box::pin(async move {
      let _done = done;
      work.await;
    }))
  }

  /// Whether a refresh of `key` is running.
  pub fn is_refreshing(&self, key: &str) -> bool {
    self.running.lock().contains(key)
  }
}

impl std::fmt::Debug for Refresher {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_tuple("Refresher").field(&self.is_bound()).finish()
  }
}

/// Takes its key out of the running set when the refresh finishes or is dropped unfinished.
struct Running {
  key: Option<String>,
  running: Arc<Mutex<HashSet<String>>>,
}

impl Drop for Running {
  fn drop(&mut self) {
    if let Some(key) = self.key.take() {
      self.running.lock().remove(&key);
    }
  }
}
