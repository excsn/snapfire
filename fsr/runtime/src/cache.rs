use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use fibre_cache::{EvictionListener, EvictionReason};
use futures_util::future::{BoxFuture, ready};
use parking_lot::Mutex;
use snapfire_fsr_core::{Data, Node};

use crate::segments::SegmentInfo;

/// What a cache hit restores: the evaluated subtree plus its segment sidecar,
/// so navigation identity survives caching.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct CacheEntry {
  pub node: Node,
  pub segments: Vec<SegmentInfo>,
  /// The fingerprint of what the memoized subtree rendered, kept so a hit
  /// carries the same digest a miss would have produced.
  pub digest: u64,
  /// When a policy with a `stale` window stops answering it fresh; `None` answers it fresh until it is gone.
  pub fresh_until: Option<Instant>,
}

impl CacheEntry {
  pub fn new(node: Node, segments: Vec<SegmentInfo>, digest: u64) -> Self {
    Self { node, segments, digest, fresh_until: None }
  }

  pub fn fresh_until(mut self, at: Instant) -> Self {
    self.fresh_until = Some(at);
    self
  }

  /// Past its `ttl` and inside its `stale` window: served, with a render run behind it.
  pub fn is_stale(&self) -> bool {
    self.fresh_until.is_some_and(|at| Instant::now() >= at)
  }
}

/// Memoizes evaluated subtrees. Keys are composed by the assembler from the
/// plan's `cache_key`, the matched params and the subtree's data fingerprint,
/// so a data change is a miss, never a stale hit. A hit skips evaluation
/// entirely: no chunk stream, no engine.
pub trait NodeCache: Send + Sync {
  fn get(&self, key: &str) -> BoxFuture<'_, Option<CacheEntry>>;
  fn put(&self, key: String, entry: CacheEntry) -> BoxFuture<'_, ()>;
  /// `put` under a component's own policy: fresh for `ttl` or the cache's own lifetime, whichever is shorter, then answered stale for `stale` more. Default: `put` with `fresh_until` set `ttl` from now, which the assembler reads as a miss past it when the policy names no `stale`.
  fn put_for(&self, key: String, entry: CacheEntry, ttl: Duration, stale: Option<Duration>) -> BoxFuture<'_, ()> {
    let _ = stale;
    self.put(key, entry.fresh_until(Instant::now() + ttl))
  }
  /// Removes every entry whose plan `cache_key` matches and says how many
  /// went. Tags are keys, revalidation is invalidation.
  fn invalidate(&self, cache_key: &str) -> BoxFuture<'_, usize>;
  /// Whether a `put` can answer a later `get`. A cache that keeps nothing is never given a key, so a render computes none.
  fn keeps(&self) -> bool {
    true
  }
}

pub struct NoCache;

impl NodeCache for NoCache {
  fn keeps(&self) -> bool {
    false
  }

  fn get(&self, _key: &str) -> BoxFuture<'_, Option<CacheEntry>> {
    Box::pin(ready(None))
  }

  fn put(&self, _key: String, _entry: CacheEntry) -> BoxFuture<'_, ()> {
    Box::pin(ready(()))
  }

  fn invalidate(&self, _cache_key: &str) -> BoxFuture<'_, usize> {
    Box::pin(ready(0))
  }
}

#[derive(Default)]
pub struct MemoryCache {
  entries: Mutex<HashMap<String, CacheEntry>>,
}

impl MemoryCache {
  pub fn new() -> Self {
    Self::default()
  }
}

impl NodeCache for MemoryCache {
  fn get(&self, key: &str) -> BoxFuture<'_, Option<CacheEntry>> {
    let hit = self.entries.lock().get(key).cloned();
    Box::pin(ready(hit))
  }

  fn put(&self, key: String, entry: CacheEntry) -> BoxFuture<'_, ()> {
    self.entries.lock().insert(key, entry);
    Box::pin(ready(()))
  }

  fn invalidate(&self, cache_key: &str) -> BoxFuture<'_, usize> {
    let prefix = format!("{cache_key}|");
    let mut entries = self.entries.lock();
    let before = entries.len();
    entries.retain(|k, _| !k.starts_with(&prefix));
    Box::pin(ready(before - entries.len()))
  }
}

/// Each plan `cache_key` to the composed keys under it.
type Index = Arc<Mutex<HashMap<String, HashSet<String>>>>;

/// `fibre_cache`-backed implementation: sharded, TinyLFU-bounded, TTL-expiring.
/// A side index maps each plan `cache_key` to its composed keys so
/// invalidation stays exact without iterating the cache. The index follows
/// the cache: a key it drops, on TTL or for room, leaves the index through the
/// eviction listener `bounded` and `bounded_sharded` install.
pub struct FibreCache {
  cache: fibre_cache::Cache<String, CacheEntry>,
  index: Index,
  /// The lifetime `bounded` gave every entry, which caps a policy's `ttl`.
  ttl: Option<Duration>,
}

/// Keeps the side index in step with what the cache still holds.
struct IndexListener(Index);

impl EvictionListener<String, CacheEntry> for IndexListener {
  fn on_evict(&self, key: String, _value: Arc<CacheEntry>, _reason: EvictionReason) {
    let plan_key = plan_key_of(&key).to_owned();
    let mut index = self.0.lock();
    if let Some(keys) = index.get_mut(&plan_key) {
      keys.remove(&key);
      if keys.is_empty() {
        index.remove(&plan_key);
      }
    }
  }
}

impl FibreCache {
  /// Over a cache built elsewhere. With no listener on it, a key the cache
  /// drops on its own stays in the index until its plan key is invalidated;
  /// register `FibreCache::listener` on the builder to keep the two in step.
  pub fn new(cache: fibre_cache::Cache<String, CacheEntry>) -> Self {
    Self {
      cache,
      index: Index::default(),
      ttl: None,
    }
  }

  /// `new` over a cache whose builder carried `listener`.
  pub fn with_index(cache: fibre_cache::Cache<String, CacheEntry>, index: Index) -> Self {
    Self { cache, index, ttl: None }
  }

  /// An index and the listener that keeps it exact, for a cache the caller
  /// builds: `CacheBuilder::eviction_listener(listener)`, then `with_index`.
  pub fn listener() -> (Index, impl EvictionListener<String, CacheEntry> + 'static) {
    let index = Index::default();
    (index.clone(), IndexListener(index))
  }

  /// Four shards, opportunistic maintenance on every insert and a timer tick
  /// of a hundredth of the TTL between 10 ms and 1 s: a node cache is written
  /// on a miss and read on every request, so contention is low and an entry
  /// should leave close to its TTL rather than at the next coarse tick.
  pub fn bounded(capacity: u64, ttl: Duration) -> Self {
    bounded_cache(capacity, ttl, Some(SHARDS))
  }

  /// `shards` is rounded up to the next power of two by `fibre_cache`, whose
  /// own default is derived from the CPU count. Capacity is accounted across
  /// all shards, so this trades lock contention against the fixed per-shard
  /// policy and timer structures, never against usable capacity.
  pub fn bounded_sharded(capacity: u64, ttl: Duration, shards: usize) -> Self {
    bounded_cache(capacity, ttl, Some(shards))
  }

  /// How many composed keys the index holds under `plan_key`.
  pub fn indexed(&self, plan_key: &str) -> usize {
    self.index.lock().get(plan_key).map_or(0, HashSet::len)
  }
}

pub(crate) const SHARDS: usize = 4;
const TICK_MIN: Duration = Duration::from_millis(10);
const TICK_MAX: Duration = Duration::from_secs(1);
/// `maintenance_chance` is `1 / n` per insert; 1 is every insert.
pub(crate) const MAINTENANCE_EVERY_INSERT: u32 = 1;

/// A hundredth of the TTL, clamped, so expiry lands within a percent of when it was asked for.
pub(crate) fn timer_tick(ttl: Duration) -> Duration {
  (ttl / 100).clamp(TICK_MIN, TICK_MAX)
}

fn bounded_cache(capacity: u64, ttl: Duration, shards: Option<usize>) -> FibreCache {
  let (index, listener) = FibreCache::listener();
  let mut builder = fibre_cache::CacheBuilder::default()
    .capacity(capacity)
    .time_to_live(ttl)
    .timer_tick_duration(timer_tick(ttl))
    .janitor_tick_interval(timer_tick(ttl))
    .maintenance_chance(MAINTENANCE_EVERY_INSERT)
    .eviction_listener(listener);
  if let Some(shards) = shards {
    builder = builder.shards(shards);
  }
  FibreCache { ttl: Some(ttl), ..FibreCache::with_index(builder.build().expect("fibre_cache build"), index) }
}

fn plan_key_of(composed: &str) -> &str {
  composed.split('|').next().unwrap_or(composed)
}

impl NodeCache for FibreCache {
  fn get(&self, key: &str) -> BoxFuture<'_, Option<CacheEntry>> {
    let hit = self.cache.fetch(&key.to_owned()).map(|arc| (*arc).clone());
    Box::pin(ready(hit))
  }

  fn put(&self, key: String, entry: CacheEntry) -> BoxFuture<'_, ()> {
    self
      .index
      .lock()
      .entry(plan_key_of(&key).to_owned())
      .or_default()
      .insert(key.clone());
    self.cache.insert(key, entry, 1);
    Box::pin(ready(()))
  }

  fn put_for(&self, key: String, entry: CacheEntry, ttl: Duration, stale: Option<Duration>) -> BoxFuture<'_, ()> {
    let fresh = self.ttl.map_or(ttl, |own| ttl.min(own));
    self
      .index
      .lock()
      .entry(plan_key_of(&key).to_owned())
      .or_default()
      .insert(key.clone());
    self.cache.insert_with_ttl(key, entry.fresh_until(Instant::now() + fresh), 1, fresh + stale.unwrap_or_default());
    Box::pin(ready(()))
  }

  fn invalidate(&self, cache_key: &str) -> BoxFuture<'_, usize> {
    let keys = self.index.lock().remove(cache_key).unwrap_or_default();
    for key in &keys {
      self.cache.invalidate(key);
    }
    Box::pin(ready(keys.len()))
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use futures::executor::block_on;

  fn entry() -> CacheEntry {
    CacheEntry::new(Node::raw("x"), Vec::new(), 0)
  }

  #[test]
  fn a_key_put_again_is_indexed_once() {
    let (index, listener) = FibreCache::listener();
    let inner = fibre_cache::CacheBuilder::default()
      .capacity(100)
      .time_to_live(Duration::from_secs(60))
      .eviction_listener(listener)
      .build()
      .expect("fibre_cache build");
    let cache = FibreCache::with_index(inner, index);
    for _ in 0..3 {
      block_on(cache.put("plan|a|f1".to_owned(), entry()));
    }
    block_on(cache.put("plan|b|f1".to_owned(), entry()));
    assert_eq!(cache.indexed("plan"), 2);
    block_on(cache.invalidate("plan"));
    assert_eq!(cache.indexed("plan"), 0);
    assert!(block_on(cache.get("plan|a|f1")).is_none());
  }

  #[test]
  fn the_tick_follows_the_ttl() {
    assert_eq!(timer_tick(Duration::from_millis(50)), Duration::from_millis(10));
    assert_eq!(timer_tick(Duration::from_secs(30)), Duration::from_millis(300));
    assert_eq!(timer_tick(Duration::from_secs(3600)), Duration::from_secs(1));
  }

  #[test]
  fn a_key_the_cache_expires_leaves_the_index() {
    let cache = FibreCache::bounded(100, Duration::from_millis(50));
    block_on(cache.put("plan|a|f1".to_owned(), entry()));
    assert_eq!(cache.indexed("plan"), 1);
    std::thread::sleep(Duration::from_millis(200));
    cache.cache.run_maintenance();
    assert!(block_on(cache.get("plan|a|f1")).is_none(), "the entry expired");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while cache.indexed("plan") != 0 && std::time::Instant::now() < deadline {
      std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(cache.indexed("plan"), 0, "the listener trimmed the index");
  }
}

/// Memoizes a source's loaded data under the key its `LoadKeyer` composed. A
/// hit skips the loader entirely: no service call, no interpreter.
///
/// This sits below the `NodeCache`, which memoizes what a subtree *rendered*
/// and is keyed by the fingerprint of the data a load produced. That key
/// cannot exist before the load runs, so the render memo can never skip one.
pub trait LoadCache: Send + Sync {
  fn get(&self, key: &str) -> BoxFuture<'_, Option<CachedLoad>>;
  fn put(&self, key: String, load: CachedLoad) -> BoxFuture<'_, ()>;

  /// `put`, gone after `ttl` when that is shorter than the memo's own lifetime. A memo with no expiry keeps it as `put` does.
  fn put_for(&self, key: String, load: CachedLoad, ttl: Duration) -> BoxFuture<'_, ()> {
    let _ = ttl;
    self.put(key, load)
  }

  /// Drops every entry a request wrote.
  fn clear(&self) {}
}

/// A load's data with the values marked server only that it holds, each with its reason. A hit marks them again for the request it answers, so a cached answer is refused wherever the load that made it would have been.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct CachedLoad {
  pub data: Data,
  pub taints: Vec<(String, String)>,
}

impl CachedLoad {
  pub fn new(data: Data, taints: Vec<(String, String)>) -> Self {
    Self { data, taints }
  }
}

pub struct NoLoadCache;

impl LoadCache for NoLoadCache {
  fn get(&self, _key: &str) -> BoxFuture<'_, Option<CachedLoad>> {
    Box::pin(ready(None))
  }

  fn put(&self, _key: String, _load: CachedLoad) -> BoxFuture<'_, ()> {
    Box::pin(ready(()))
  }
}

/// What a build warmed, in front of the memo requests write. A request never
/// writes the warmed entries; a rebuild is what refreshes them, the same
/// contract a prerendered document keeps. `replace` is that rebuild: a warm
/// pass swaps the whole map in before it renders anything, so a document is
/// never written from the generation before it. It empties `live` too.
pub struct WarmLoads {
  entries: parking_lot::RwLock<HashMap<String, Data>>,
  live: Arc<dyn LoadCache>,
}

impl Default for WarmLoads {
  fn default() -> Self {
    Self::new(HashMap::new())
  }
}

impl WarmLoads {
  /// Over `NoLoadCache`, so a request keeps nothing.
  pub fn new(entries: HashMap<String, Data>) -> Self {
    Self::with_live(entries, Arc::new(NoLoadCache))
  }

  pub fn with_live(entries: HashMap<String, Data>, live: Arc<dyn LoadCache>) -> Self {
    Self { entries: parking_lot::RwLock::new(entries), live }
  }

  pub fn replace(&self, entries: HashMap<String, Data>) {
    *self.entries.write() = entries;
    self.live.clear();
  }

  pub fn len(&self) -> usize {
    self.entries.read().len()
  }

  pub fn is_empty(&self) -> bool {
    self.entries.read().is_empty()
  }
}

impl LoadCache for WarmLoads {
  fn get(&self, key: &str) -> BoxFuture<'_, Option<CachedLoad>> {
    if let Some(data) = self.entries.read().get(key).cloned() {
      return Box::pin(ready(Some(CachedLoad::new(data, Vec::new()))));
    }
    self.live.get(key)
  }

  fn put(&self, key: String, load: CachedLoad) -> BoxFuture<'_, ()> {
    self.live.put(key, load)
  }

  fn put_for(&self, key: String, load: CachedLoad, ttl: Duration) -> BoxFuture<'_, ()> {
    self.live.put_for(key, load, ttl)
  }

  fn clear(&self) {
    self.live.clear();
  }
}

/// What a build rendered: memo entries under the keys a request composes,
/// read at boot and never written by a request. A build fills it by turning
/// `record` on, which sends every `put` here and answers every `get` with
/// nothing so each subtree is rendered afresh; off, a `get` is answered here
/// first and `live` after, and a `put` or an `invalidate` reaches `live`
/// alone. `replace` swaps the whole map in, the way `WarmLoads::replace`
/// does, so a build starts from nothing.
///
/// A `put_for` while recording is kept only when its policy names a `stale`
/// window. It is kept already stale. Off, a `put_for` drops the build's entry
/// under its key before it reaches `live`, so the render a request made
/// replaces the build's.
pub struct WarmRenders {
  entries: parking_lot::RwLock<HashMap<String, CacheEntry>>,
  live: Arc<dyn NodeCache>,
  recording: std::sync::atomic::AtomicBool,
  /// Whether `entries` holds anything, so `keeps` reads no lock.
  held: std::sync::atomic::AtomicBool,
}

impl WarmRenders {
  pub fn new(entries: HashMap<String, CacheEntry>, live: Arc<dyn NodeCache>) -> Self {
    let held = std::sync::atomic::AtomicBool::new(!entries.is_empty());
    Self { entries: parking_lot::RwLock::new(entries), live, recording: std::sync::atomic::AtomicBool::new(false), held }
  }

  pub fn replace(&self, entries: HashMap<String, CacheEntry>) {
    let mut held = self.entries.write();
    *held = entries;
    self.held.store(!held.is_empty(), std::sync::atomic::Ordering::SeqCst);
  }

  /// While on, every `put` lands here and every `get` misses.
  pub fn record(&self, on: bool) {
    self.recording.store(on, std::sync::atomic::Ordering::SeqCst);
  }

  pub fn entries(&self) -> HashMap<String, CacheEntry> {
    self.entries.read().clone()
  }

  pub fn len(&self) -> usize {
    self.entries.read().len()
  }

  pub fn is_empty(&self) -> bool {
    self.entries.read().is_empty()
  }

  fn recording(&self) -> bool {
    self.recording.load(std::sync::atomic::Ordering::SeqCst)
  }
}

impl NodeCache for WarmRenders {
  fn get(&self, key: &str) -> BoxFuture<'_, Option<CacheEntry>> {
    if self.recording() {
      return Box::pin(ready(None));
    }
    if let Some(entry) = self.entries.read().get(key).cloned() {
      return Box::pin(ready(Some(entry)));
    }
    self.live.get(key)
  }

  fn put(&self, key: String, entry: CacheEntry) -> BoxFuture<'_, ()> {
    if self.recording() {
      self.entries.write().insert(key, entry);
      self.held.store(true, std::sync::atomic::Ordering::SeqCst);
      return Box::pin(ready(()));
    }
    self.live.put(key, entry)
  }

  fn put_for(&self, key: String, entry: CacheEntry, ttl: Duration, stale: Option<Duration>) -> BoxFuture<'_, ()> {
    if self.recording() {
      if stale.is_some() {
        self.entries.write().insert(key, entry.fresh_until(Instant::now()));
        self.held.store(true, std::sync::atomic::Ordering::SeqCst);
      }
      return Box::pin(ready(()));
    }
    if self.held.load(std::sync::atomic::Ordering::Acquire) {
      let mut entries = self.entries.write();
      if entries.remove(&key).is_some() {
        self.held.store(!entries.is_empty(), std::sync::atomic::Ordering::SeqCst);
      }
    }
    self.live.put_for(key, entry, ttl, stale)
  }

  fn invalidate(&self, cache_key: &str) -> BoxFuture<'_, usize> {
    self.live.invalidate(cache_key)
  }

  fn keeps(&self) -> bool {
    self.recording() || self.held.load(std::sync::atomic::Ordering::Acquire) || self.live.keeps()
  }
}

/// Read and written in process, unbounded and never expiring. For a warm pass
/// filling it and for a Rust host that knows its keyed sources are few; an
/// application serving unbounded keys wants a bounded cache instead.
#[derive(Default)]
pub struct MemoryLoadCache {
  entries: Mutex<HashMap<String, CachedLoad>>,
}

impl MemoryLoadCache {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn snapshot(&self) -> HashMap<String, CachedLoad> {
    self.entries.lock().clone()
  }
}

impl LoadCache for MemoryLoadCache {
  fn get(&self, key: &str) -> BoxFuture<'_, Option<CachedLoad>> {
    let hit = self.entries.lock().get(key).cloned();
    Box::pin(ready(hit))
  }

  fn put(&self, key: String, load: CachedLoad) -> BoxFuture<'_, ()> {
    self.entries.lock().insert(key, load);
    Box::pin(ready(()))
  }

  fn clear(&self) {
    self.entries.lock().clear();
  }
}

/// `fibre_cache`-backed load memo: sharded, TinyLFU-bounded, every entry gone
/// after `ttl` or the shorter lifetime `put_for` names.
pub struct FibreLoadCache {
  /// Each load with when it is gone, read on every `get`, since the store's timer ticks by its own lifetime.
  cache: fibre_cache::Cache<String, (CachedLoad, Instant)>,
  ttl: Duration,
}

impl FibreLoadCache {
  /// The same shards, maintenance and timer tick as `FibreCache::bounded`,
  /// with the janitor on that tick too, so a read stops answering an entry
  /// within a hundredth of `ttl` of its deadline.
  pub fn bounded(capacity: u64, ttl: Duration) -> Self {
    let cache = fibre_cache::CacheBuilder::default()
      .capacity(capacity)
      .time_to_live(ttl)
      .timer_tick_duration(timer_tick(ttl))
      .janitor_tick_interval(timer_tick(ttl))
      .maintenance_chance(MAINTENANCE_EVERY_INSERT)
      .shards(SHARDS)
      .build()
      .expect("fibre_cache build");
    Self { cache, ttl }
  }
}

impl LoadCache for FibreLoadCache {
  fn get(&self, key: &str) -> BoxFuture<'_, Option<CachedLoad>> {
    let hit = self.cache.fetch(key).filter(|kept| Instant::now() < kept.1).map(|kept| kept.0.clone());
    Box::pin(ready(hit))
  }

  fn put(&self, key: String, load: CachedLoad) -> BoxFuture<'_, ()> {
    self.cache.insert(key, (load, Instant::now() + self.ttl), 1);
    Box::pin(ready(()))
  }

  fn put_for(&self, key: String, load: CachedLoad, ttl: Duration) -> BoxFuture<'_, ()> {
    let kept = ttl.min(self.ttl);
    self.cache.insert_with_ttl(key, (load, Instant::now() + kept), 1, kept);
    Box::pin(ready(()))
  }

  fn clear(&self) {
    self.cache.clear();
  }
}
