//! The function memo: what a `cached(fn, policy)` function answered, kept by
//! its function's id, its arguments and the request parts and tags its key
//! names. The host binds one to every request it serves under `[cache]`; a
//! request with none calls the function every time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use snapfire_fsr_core::Value;

use crate::RequestCtx;

/// A function's answer with the values marked server only that it holds, each with its reason. A hit marks them again for the request it answers.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct CachedCall {
  pub value: Value,
  pub taints: Vec<(String, String)>,
  /// When a policy with a `stale` window stops answering it fresh; `None` answers it fresh until it is gone.
  pub fresh_until: Option<Instant>,
}

impl CachedCall {
  pub fn new(value: Value, taints: Vec<(String, String)>) -> Self {
    Self { value, taints, fresh_until: None }
  }

  pub fn fresh_until(mut self, at: Instant) -> Self {
    self.fresh_until = Some(at);
    self
  }

  /// Past its `ttl` and inside its `stale` window: served, with a refresh run behind it.
  pub fn is_stale(&self) -> bool {
    self.fresh_until.is_some_and(|at| Instant::now() >= at)
  }
}

/// Where function answers are kept, by the key a [`FunctionKeyer`] composed.
pub trait CallMemo: Send + Sync {
  fn get(&self, key: &str) -> Option<CachedCall>;
  /// Kept for `ttl` or the memo's own lifetime, whichever is shorter.
  fn put(&self, key: String, call: CachedCall, ttl: Duration);
  /// Answered fresh for `ttl` or the memo's own lifetime, whichever is shorter, then answered stale for `stale` more.
  fn put_stale(&self, key: String, call: CachedCall, ttl: Duration, stale: Duration) {
    self.put(key, call.fresh_until(Instant::now() + ttl), ttl + stale);
  }
  /// Drops every entry.
  fn clear(&self);
}

/// The key one call of `function`, its id spelled `path#function@fingerprint`, is kept under for `ctx`, with how long it is kept. `None` when this call is not kept: a function the keyer does not know or a request its policy does not share an answer with.
pub trait FunctionKeyer: Send + Sync {
  fn key(&self, function: &str, args: &[Value], ctx: &RequestCtx) -> Option<(String, Duration)>;

  /// How long past its `ttl` an answer of `function` is still served while a refresh runs behind it. `None` serves none.
  fn stale(&self, function: &str) -> Option<Duration> {
    let _ = function;
    None
  }
}

struct Bound {
  keyer: Arc<dyn FunctionKeyer>,
  store: Arc<dyn CallMemo>,
  refresher: crate::refresh::Refresher,
}

/// The function memo a request reads. Unbound, every call runs. A clone shares the store.
#[derive(Clone, Default)]
pub struct FunctionMemo(Option<Arc<Bound>>);

impl FunctionMemo {
  pub fn new(keyer: Arc<dyn FunctionKeyer>, store: Arc<dyn CallMemo>) -> Self {
    Self(Some(Arc::new(Bound { keyer, store, refresher: crate::refresh::Refresher::default() })))
  }

  /// Where a stale answer's refresh runs. Without one a stale answer is a miss and the call runs in place.
  pub fn refreshing(self, refresher: crate::refresh::Refresher) -> Self {
    match self.0 {
      Some(bound) => Self(Some(Arc::new(Bound { keyer: bound.keyer.clone(), store: bound.store.clone(), refresher }))),
      None => self,
    }
  }

  pub fn is_bound(&self) -> bool {
    self.0.is_some()
  }

  pub fn key(&self, function: &str, args: &[Value], ctx: &RequestCtx) -> Option<(String, Duration)> {
    self.0.as_ref()?.keyer.key(function, args, ctx)
  }

  /// The `stale` window of `function`'s policy.
  pub fn stale(&self, function: &str) -> Option<Duration> {
    self.0.as_ref()?.keyer.stale(function)
  }

  pub fn get(&self, key: &str) -> Option<CachedCall> {
    self.0.as_ref()?.store.get(key)
  }

  pub fn put(&self, key: String, call: CachedCall, ttl: Duration) {
    if let Some(bound) = &self.0 {
      bound.store.put(key, call, ttl);
    }
  }

  /// `put` with a `stale` window after `ttl`.
  pub fn put_stale(&self, key: String, call: CachedCall, ttl: Duration, stale: Duration) {
    if let Some(bound) = &self.0 {
      bound.store.put_stale(key, call, ttl, stale);
    }
  }

  /// Runs `work`, the refresh of the stale answer under `key`, in the background unless one is running already. `false` when nothing can run it, so the call runs in place.
  pub fn refresh(&self, key: String, work: futures_util::future::BoxFuture<'static, ()>) -> bool {
    match &self.0 {
      Some(bound) => bound.refresher.refresh(key, work),
      None => false,
    }
  }

  pub fn clear(&self) {
    if let Some(bound) = &self.0 {
      bound.store.clear();
    }
  }
}

impl std::fmt::Debug for FunctionMemo {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_tuple("FunctionMemo").field(&self.is_bound()).finish()
  }
}

/// `fibre_cache`-backed function memo: sharded, TinyLFU-bounded, every entry
/// gone after `ttl` or the shorter lifetime `put` names.
pub struct FibreCallMemo {
  /// Each answer with when it is gone, read on every `get`: the store's timer ticks by its own lifetime, so a shorter policy ttl would otherwise outlive itself by up to a tick.
  cache: fibre_cache::Cache<String, (CachedCall, Instant)>,
  ttl: Duration,
}

impl FibreCallMemo {
  /// The same shards, maintenance and timer tick as `FibreLoadCache::bounded`.
  pub fn bounded(capacity: u64, ttl: Duration) -> Self {
    let cache = fibre_cache::CacheBuilder::default()
      .capacity(capacity)
      .time_to_live(ttl)
      .timer_tick_duration(crate::cache::timer_tick(ttl))
      .janitor_tick_interval(crate::cache::timer_tick(ttl))
      .maintenance_chance(crate::cache::MAINTENANCE_EVERY_INSERT)
      .shards(crate::cache::SHARDS)
      .build()
      .expect("fibre_cache build");
    Self { cache, ttl }
  }
}

impl CallMemo for FibreCallMemo {
  fn get(&self, key: &str) -> Option<CachedCall> {
    self.cache.fetch(key).filter(|kept| Instant::now() < kept.1).map(|kept| kept.0.clone())
  }

  fn put(&self, key: String, call: CachedCall, ttl: Duration) {
    let kept = ttl.min(self.ttl);
    self.cache.insert_with_ttl(key, (call, Instant::now() + kept), 1, kept);
  }

  fn put_stale(&self, key: String, call: CachedCall, ttl: Duration, stale: Duration) {
    let now = Instant::now();
    let fresh = ttl.min(self.ttl);
    self.cache.insert_with_ttl(key, (call.fresh_until(now + fresh), now + fresh + stale), 1, fresh + stale);
  }

  fn clear(&self) {
    self.cache.clear();
  }
}

/// Read and written in process, unbounded and never expiring: for a test.
#[derive(Default)]
pub struct MemoryCallMemo {
  entries: parking_lot::Mutex<std::collections::HashMap<String, CachedCall>>,
}

impl MemoryCallMemo {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn len(&self) -> usize {
    self.entries.lock().len()
  }

  pub fn is_empty(&self) -> bool {
    self.entries.lock().is_empty()
  }
}

impl CallMemo for MemoryCallMemo {
  fn get(&self, key: &str) -> Option<CachedCall> {
    self.entries.lock().get(key).cloned()
  }

  fn put(&self, key: String, call: CachedCall, _ttl: Duration) {
    self.entries.lock().insert(key, call);
  }

  fn clear(&self) {
    self.entries.lock().clear();
  }
}
