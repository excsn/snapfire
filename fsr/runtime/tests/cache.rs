use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use futures::executor::block_on;
use futures_util::stream;
use snapfire_fsr_core::{
  CacheKey, Data, DataSourceId, Fingerprint, ModuleId, Node, NodeId, Params, PlanNode, SlotName, Value, ValueMap,
};
use snapfire_fsr_runtime::{CsrfHandle, 
  CacheEntry, Chunk, DataSources, Evaluator, Evaluators, FibreCache, Identity, MemoryCache, NodeCache, NodeChunks,
  RequestCtx, Runtime, SessionCell, assemble,
};

struct CountingEval(Arc<AtomicU32>);

impl Evaluator for CountingEval {
  fn evaluate(&self, _module: &ModuleId, props: &Data) -> NodeChunks {
    self.0.fetch_add(1, Ordering::Relaxed);
    let text = match props.get("version") {
      Some(Value::Int(v)) => format!("<v{v}>"),
      _ => "<page>".to_owned(),
    };
    Box::pin(stream::iter([Ok(Chunk::Node(Node::raw(text)))]))
  }
}

struct HeadShell(Arc<AtomicU32>);

impl Evaluator for HeadShell {
  fn evaluate(&self, _module: &ModuleId, _props: &Data) -> NodeChunks {
    self.0.fetch_add(1, Ordering::Relaxed);
    Box::pin(stream::iter([
      Ok(Chunk::Slot(SlotName("head".into()))),
      Ok(Chunk::Node(Node::raw("<body>"))),
    ]))
  }
}

fn cached_leaf(source: Option<&str>) -> PlanNode {
  let mut plan = PlanNode::new(NodeId(0), ModuleId::new("page.tera", "default"));
  plan.cache_key = Some(CacheKey("page".into()));
  plan.data_source = source.map(|s| DataSourceId(s.into()));
  plan
}

fn runtime(evals: Arc<AtomicU32>, sources: DataSources) -> Arc<Runtime> {
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(CountingEval(evals)));
  Runtime::builder()
    .sources(sources)
    .evaluators(evaluators)
    .cache(Arc::new(MemoryCache::new()))
    .build()
}

fn versioned_sources(version: Arc<AtomicU32>) -> DataSources {
  let mut sources = DataSources::new();
  sources.insert_fn("ver", move |_p| {
    let v = version.load(Ordering::Relaxed);
    async move {
      let mut data = ValueMap::default();
      data.insert("version".to_owned(), Value::int(v as i64));
      Ok(data)
    }
  });
  sources
}

#[test]
fn a_hit_skips_evaluation_and_preserves_output() {
  let evals = Arc::new(AtomicU32::new(0));
  let version = Arc::new(AtomicU32::new(1));
  let rt = runtime(Arc::clone(&evals), versioned_sources(version));
  let plan = cached_leaf(Some("ver"));

  let first = block_on(assemble(
    &rt,
    &plan,
    &RequestCtx::anonymous(Params::new()),
    &Node::raw(""),
  ))
  .unwrap();
  let second = block_on(assemble(
    &rt,
    &plan,
    &RequestCtx::anonymous(Params::new()),
    &Node::raw(""),
  ))
  .unwrap();

  assert_eq!(evals.load(Ordering::Relaxed), 1, "second render is a cache hit");
  assert_eq!(first.tree.fingerprint(), second.tree.fingerprint());
}

#[test]
fn changed_data_is_a_miss_never_a_stale_hit() {
  let evals = Arc::new(AtomicU32::new(0));
  let version = Arc::new(AtomicU32::new(1));
  let rt = runtime(Arc::clone(&evals), versioned_sources(Arc::clone(&version)));
  let plan = cached_leaf(Some("ver"));

  let first = block_on(assemble(
    &rt,
    &plan,
    &RequestCtx::anonymous(Params::new()),
    &Node::raw(""),
  ))
  .unwrap();
  version.store(2, Ordering::Relaxed);
  let second = block_on(assemble(
    &rt,
    &plan,
    &RequestCtx::anonymous(Params::new()),
    &Node::raw(""),
  ))
  .unwrap();

  assert_eq!(evals.load(Ordering::Relaxed), 2);
  assert_ne!(first.tree.fingerprint(), second.tree.fingerprint());
  assert_eq!(second.tree, Node::raw("<v2>"));
}

#[test]
fn params_are_part_of_the_key() {
  let evals = Arc::new(AtomicU32::new(0));
  let rt = runtime(Arc::clone(&evals), DataSources::new());
  let plan = cached_leaf(None);

  let mut a = Params::new();
  a.insert("section".to_owned(), "servers".to_owned());
  let mut b = Params::new();
  b.insert("section".to_owned(), "network".to_owned());

  block_on(assemble(&rt, &plan, &RequestCtx::anonymous(a.clone()), &Node::raw(""))).unwrap();
  block_on(assemble(&rt, &plan, &RequestCtx::anonymous(b.clone()), &Node::raw(""))).unwrap();
  block_on(assemble(&rt, &plan, &RequestCtx::anonymous(a.clone()), &Node::raw(""))).unwrap();

  assert_eq!(
    evals.load(Ordering::Relaxed),
    2,
    "distinct params evaluate, repeats hit"
  );
}

#[test]
fn invalidation_by_plan_cache_key() {
  let evals = Arc::new(AtomicU32::new(0));
  let rt = runtime(Arc::clone(&evals), DataSources::new());
  let plan = cached_leaf(None);

  block_on(assemble(
    &rt,
    &plan,
    &RequestCtx::anonymous(Params::new()),
    &Node::raw(""),
  ))
  .unwrap();
  block_on(rt.cache.invalidate("page"));
  block_on(assemble(
    &rt,
    &plan,
    &RequestCtx::anonymous(Params::new()),
    &Node::raw(""),
  ))
  .unwrap();

  assert_eq!(evals.load(Ordering::Relaxed), 2);
}

#[test]
fn a_subtree_that_used_the_head_slot_is_never_cached() {
  let evals = Arc::new(AtomicU32::new(0));
  let mut evaluators = Evaluators::new();
  evaluators.register(
    |m: &ModuleId| m.path == "shell.tera",
    Arc::new(HeadShell(Arc::clone(&evals))),
  );
  let rt = Runtime::builder()
    .evaluators(evaluators)
    .cache(Arc::new(MemoryCache::new()))
    .build();

  let mut plan = PlanNode::new(NodeId(0), ModuleId::new("shell.tera", "default"));
  plan.cache_key = Some(CacheKey("shell".into()));

  let a = block_on(assemble(
    &rt,
    &plan,
    &RequestCtx::anonymous(Params::new()),
    &Node::raw("<title>a</title>"),
  ))
  .unwrap();
  let b = block_on(assemble(
    &rt,
    &plan,
    &RequestCtx::anonymous(Params::new()),
    &Node::raw("<title>b</title>"),
  ))
  .unwrap();

  assert_eq!(
    evals.load(Ordering::Relaxed),
    2,
    "head content must never bake into a cache entry"
  );
  assert_ne!(a.tree.fingerprint(), b.tree.fingerprint());
}

#[test]
fn a_module_that_placed_the_head_leaves_another_module_under_the_same_node_id_cached() {
  let evals = Arc::new(AtomicU32::new(0));
  let shell_evals = Arc::new(AtomicU32::new(0));
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(CountingEval(Arc::clone(&evals))));
  evaluators.register(|m: &ModuleId| m.path == "shell.tera", Arc::new(HeadShell(Arc::clone(&shell_evals))));
  let rt = Runtime::builder().evaluators(evaluators).cache(Arc::new(MemoryCache::new())).build();

  let mut shell = PlanNode::new(NodeId(0), ModuleId::new("shell.tera", "default"));
  shell.cache_key = Some(CacheKey("shell".into()));
  let page = cached_leaf(None);

  block_on(assemble(&rt, &shell, &RequestCtx::anonymous(Params::new()), &Node::raw(""))).unwrap();
  block_on(assemble(&rt, &page, &RequestCtx::anonymous(Params::new()), &Node::raw(""))).unwrap();
  block_on(assemble(&rt, &page, &RequestCtx::anonymous(Params::new()), &Node::raw(""))).unwrap();

  assert_eq!(evals.load(Ordering::Relaxed), 1, "the page's second render is a hit, whatever another route's node 0 placed");
}

struct KeepsNothing;

impl NodeCache for KeepsNothing {
  fn get(&self, key: &str) -> futures_util::future::BoxFuture<'_, Option<CacheEntry>> {
    panic!("a cache that keeps nothing was asked for {key}")
  }

  fn put(&self, key: String, _entry: CacheEntry) -> futures_util::future::BoxFuture<'_, ()> {
    panic!("a cache that keeps nothing was given {key}")
  }

  fn invalidate(&self, _cache_key: &str) -> futures_util::future::BoxFuture<'_, usize> {
    Box::pin(async { 0 })
  }

  fn keeps(&self) -> bool {
    false
  }
}

#[test]
fn a_cache_that_keeps_nothing_is_never_asked() {
  let evals = Arc::new(AtomicU32::new(0));
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(CountingEval(Arc::clone(&evals))));
  let rt = Runtime::builder().evaluators(evaluators).cache(Arc::new(KeepsNothing)).build();
  let page = cached_leaf(None);
  for _ in 0..2 {
    block_on(assemble(&rt, &page, &RequestCtx::anonymous(Params::new()), &Node::raw(""))).unwrap();
  }
  assert_eq!(evals.load(Ordering::Relaxed), 2);
}

#[test]
fn warm_renders_keep_while_recording_or_holding_entries_over_a_live_cache_that_keeps_nothing() {
  let empty = snapfire_fsr_runtime::WarmRenders::new(Default::default(), Arc::new(snapfire_fsr_runtime::NoCache));
  assert!(!empty.keeps());
  empty.record(true);
  assert!(empty.keeps());
  block_on(empty.put("k".to_owned(), CacheEntry::new(Node::raw("<p>"), Vec::new(), 0)));
  empty.record(false);
  assert!(empty.keeps(), "an entry recorded is still answered");
  empty.replace(Default::default());
  assert!(!empty.keeps());
  assert!(MemoryCache::new().keeps());
}

#[test]
fn a_deferred_descendant_bypasses_the_cache() {
  let evals = Arc::new(AtomicU32::new(0));
  struct SlotShell(Arc<AtomicU32>);
  impl Evaluator for SlotShell {
    fn evaluate(&self, _module: &ModuleId, _props: &Data) -> NodeChunks {
      self.0.fetch_add(1, Ordering::Relaxed);
      Box::pin(stream::iter([Ok(Chunk::Slot(SlotName("late".into())))]))
    }
  }
  struct Leaf;
  impl Evaluator for Leaf {
    fn evaluate(&self, _module: &ModuleId, _props: &Data) -> NodeChunks {
      Box::pin(stream::iter([Ok(Chunk::Node(Node::raw("<late>")))]))
    }
  }

  let mut evaluators = Evaluators::new();
  evaluators.register(
    |m: &ModuleId| m.path == "shell.tera",
    Arc::new(SlotShell(Arc::clone(&evals))),
  );
  evaluators.register(|m: &ModuleId| m.path == "late.tera", Arc::new(Leaf));
  let rt = Runtime::builder()
    .evaluators(evaluators)
    .cache(Arc::new(MemoryCache::new()))
    .build();

  let mut late = PlanNode::new(NodeId(1), ModuleId::new("late.tera", "default"));
  late.deferred = true;
  let mut plan = PlanNode::new(NodeId(0), ModuleId::new("shell.tera", "default"));
  plan.cache_key = Some(CacheKey("shell".into()));
  plan.children.push((SlotName("late".into()), late));

  block_on(assemble(
    &rt,
    &plan,
    &RequestCtx::anonymous(Params::new()),
    &Node::raw(""),
  ))
  .unwrap();
  block_on(assemble(
    &rt,
    &plan,
    &RequestCtx::anonymous(Params::new()),
    &Node::raw(""),
  ))
  .unwrap();
  assert_eq!(
    evals.load(Ordering::Relaxed),
    2,
    "slot ids are per response, so no caching around Pending"
  );
}

#[test]
fn identity_is_part_of_the_key() {
  let evals = Arc::new(AtomicU32::new(0));
  let rt = runtime(Arc::clone(&evals), DataSources::new());
  let plan = cached_leaf(None);

  let user = |subject: &str| {
    let cell = SessionCell::default();
    cell.set_identity(Some(Identity::new(subject.to_owned(), ValueMap::default())));
    let mut ctx = RequestCtx::default();
    ctx.session = cell;
    ctx
  };

  block_on(assemble(
    &rt,
    &plan,
    &RequestCtx::anonymous(Params::new()),
    &Node::raw(""),
  ))
  .unwrap();
  block_on(assemble(&rt, &plan, &user("alice"), &Node::raw(""))).unwrap();
  block_on(assemble(&rt, &plan, &user("bob"), &Node::raw(""))).unwrap();
  block_on(assemble(&rt, &plan, &user("alice"), &Node::raw(""))).unwrap();

  assert_eq!(
    evals.load(Ordering::Relaxed),
    3,
    "anon, alice and bob each evaluate once; alice repeats hit"
  );
}

#[test]
fn a_tuned_shard_count_changes_nothing_a_caller_can_observe() {
  let entry = CacheEntry::new(Node::raw("<p>one</p>"), Vec::new(), 0);
  let tuned = FibreCache::bounded_sharded(64, Duration::from_secs(60), 4);
  let custom = FibreCache::new(
    fibre_cache::CacheBuilder::default()
      .capacity(64)
      .time_to_live(Duration::from_secs(60))
      .shards(2)
      .build()
      .unwrap(),
  );

  for cache in [&tuned, &custom] {
    block_on(cache.put("page|a".to_owned(), entry.clone()));
    assert_eq!(block_on(cache.get("page|a")), Some(entry.clone()));
    block_on(cache.invalidate("page"));
    assert_eq!(block_on(cache.get("page|a")), None);
  }
}

#[test]
fn the_csrf_token_is_part_of_the_key() {
  let evals = Arc::new(AtomicU32::new(0));
  let rt = runtime(Arc::clone(&evals), DataSources::new());
  let plan = cached_leaf(None);
  let with = |token: &str| {
    let mut ctx = RequestCtx::default();
    ctx.csrf = CsrfHandle::fixed(token);
    ctx
  };

  block_on(assemble(
    &rt,
    &plan,
    &RequestCtx::anonymous(Params::new()),
    &Node::raw(""),
  ))
  .unwrap();
  block_on(assemble(&rt, &plan, &with("t1"), &Node::raw(""))).unwrap();
  block_on(assemble(&rt, &plan, &with("t2"), &Node::raw(""))).unwrap();
  block_on(assemble(&rt, &plan, &with("t1"), &Node::raw(""))).unwrap();

  assert_eq!(
    evals.load(Ordering::Relaxed),
    3,
    "a token is injected into props, so an entry never serves another session's"
  );
}

#[test]
fn invalidation_says_how_many_entries_went() {
  let entry = CacheEntry::new(Node::raw("<p>one</p>"), Vec::new(), 0);
  let memory = MemoryCache::new();
  let fibre = FibreCache::bounded(64, Duration::from_secs(60));
  let caches: [&dyn NodeCache; 2] = [&memory, &fibre];
  for cache in caches {
    block_on(cache.put("page|a".to_owned(), entry.clone()));
    block_on(cache.put("page|b".to_owned(), entry.clone()));
    block_on(cache.put("other|a".to_owned(), entry.clone()));
    assert_eq!(block_on(cache.invalidate("page")), 2);
    assert_eq!(block_on(cache.invalidate("page")), 0);
    assert_eq!(block_on(cache.get("other|a")), Some(entry.clone()));
  }
}

struct PropsEval(Arc<AtomicU32>);

impl Evaluator for PropsEval {
  fn evaluate(&self, _module: &ModuleId, props: &Data) -> NodeChunks {
    self.0.fetch_add(1, Ordering::Relaxed);
    let who = match props.get("identity") {
      Some(Value::Map(m)) => match m.get("subject") {
        Some(Value::Str(s)) => format!("<{s}>"),
        _ => "<?>".to_owned(),
      },
      _ => "<nobody>".to_owned(),
    };
    let token = if props.contains_key("csrf_token") { "<token>" } else { "" };
    Box::pin(stream::iter([Ok(Chunk::Node(Node::raw(format!("{who}{token}"))))]))
  }
}

fn user(subject: &str) -> RequestCtx {
  let cell = SessionCell::default();
  cell.set_identity(Some(Identity::new(subject.to_owned(), ValueMap::default())));
  let mut ctx = RequestCtx::default();
  ctx.session = cell;
  ctx.csrf = CsrfHandle::fixed("t0k");
  ctx
}

#[test]
fn a_fixed_subtree_is_memoized_once_for_everyone_and_carries_no_visitor() {
  use snapfire_fsr_runtime::{subtree_shape, Reads, Static, SubtreeReads};
  let evals = Arc::new(AtomicU32::new(0));
  let plan = cached_leaf(None);
  let mut reads = Reads::new();
  reads.insert(subtree_shape(&plan), SubtreeReads::default().class(Static::Fixed).store_keys(Vec::new()).path(false).csrf(false));
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(PropsEval(Arc::clone(&evals))));
  let rt = Runtime::builder().evaluators(evaluators).cache(Arc::new(MemoryCache::new())).reads(reads).build();

  let first = block_on(assemble(&rt, &plan, &user("alice"), &Node::raw(""))).unwrap();
  let second = block_on(assemble(&rt, &plan, &user("bob"), &Node::raw(""))).unwrap();
  let third = block_on(assemble(&rt, &plan, &RequestCtx::anonymous(Params::new()), &Node::raw(""))).unwrap();
  assert_eq!(evals.load(Ordering::Relaxed), 1, "alice's render serves bob and the anonymous visitor");
  assert_eq!(first.tree, Node::raw("<nobody>"), "a fixed subtree's props name no identity and no token");
  assert_eq!(second.tree, first.tree);
  assert_eq!(third.tree, first.tree);
}

struct PathEval(Arc<AtomicU32>);

impl Evaluator for PathEval {
  fn evaluate(&self, _module: &ModuleId, props: &snapfire_fsr_core::Data) -> snapfire_fsr_runtime::evaluator::NodeChunks {
    self.0.fetch_add(1, Ordering::Relaxed);
    let at = match props.get(snapfire_fsr_runtime::PATH_PROP) {
      Some(Value::Str(s)) => s.to_string(),
      _ => "-".to_owned(),
    };
    Box::pin(stream::iter([Ok(Chunk::Node(Node::raw(at)))]))
  }
}

fn at(path: &str) -> RequestCtx {
  let mut ctx = RequestCtx::default();
  ctx.path = path.to_owned();
  ctx
}

#[test]
fn a_subtree_rendering_the_path_is_memoized_per_path() {
  use snapfire_fsr_runtime::{subtree_shape, Reads, Static, SubtreeReads};
  let evals = Arc::new(AtomicU32::new(0));
  let plan = cached_leaf(None);
  let mut reads = Reads::new();
  reads.insert(subtree_shape(&plan), SubtreeReads::default().class(Static::Fixed).store_keys(Vec::new()).path(true).csrf(false));
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(PathEval(Arc::clone(&evals))));
  let rt = Runtime::builder().evaluators(evaluators).cache(Arc::new(MemoryCache::new())).reads(reads).build();

  let first = block_on(assemble(&rt, &plan, &at("/billing"), &Node::raw(""))).unwrap();
  let second = block_on(assemble(&rt, &plan, &at("/billing/overdue"), &Node::raw(""))).unwrap();
  let again = block_on(assemble(&rt, &plan, &at("/billing"), &Node::raw(""))).unwrap();
  assert_eq!(first.tree, Node::raw("/billing"));
  assert_eq!(second.tree, Node::raw("/billing/overdue"), "the second path is rendered rather than served the first one's marks");
  assert_eq!(again.tree, first.tree);
  assert_eq!(evals.load(Ordering::Relaxed), 2, "one render per path; the repeat is a hit");
}

#[test]
fn a_subtree_that_renders_no_path_is_memoized_across_paths() {
  use snapfire_fsr_runtime::{subtree_shape, Reads, Static, SubtreeReads};
  let evals = Arc::new(AtomicU32::new(0));
  let plan = cached_leaf(None);
  let mut reads = Reads::new();
  reads.insert(subtree_shape(&plan), SubtreeReads::default().class(Static::Fixed).store_keys(Vec::new()).path(false).csrf(false));
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(PathEval(Arc::clone(&evals))));
  let rt = Runtime::builder().evaluators(evaluators).cache(Arc::new(MemoryCache::new())).reads(reads).build();

  let first = block_on(assemble(&rt, &plan, &at("/billing"), &Node::raw(""))).unwrap();
  let second = block_on(assemble(&rt, &plan, &at("/billing/overdue"), &Node::raw(""))).unwrap();
  assert_eq!(first.tree, Node::raw("-"), "the path is left out of the props of a subtree that renders none");
  assert_eq!(second.tree, first.tree);
  assert_eq!(evals.load(Ordering::Relaxed), 1, "one render serves both paths");
}

#[test]
fn an_anonymous_subtree_is_memoized_per_subject_without_the_token() {
  use snapfire_fsr_runtime::{subtree_shape, Reads, Static, SubtreeReads};
  let evals = Arc::new(AtomicU32::new(0));
  let plan = cached_leaf(None);
  let mut reads = Reads::new();
  reads.insert(subtree_shape(&plan), SubtreeReads::default().class(Static::Anonymous).store_keys(Vec::new()).path(false).csrf(false));
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(PropsEval(Arc::clone(&evals))));
  let rt = Runtime::builder().evaluators(evaluators).cache(Arc::new(MemoryCache::new())).reads(reads).build();

  let alice = block_on(assemble(&rt, &plan, &user("alice"), &Node::raw(""))).unwrap();
  block_on(assemble(&rt, &plan, &user("bob"), &Node::raw(""))).unwrap();
  block_on(assemble(&rt, &plan, &user("alice"), &Node::raw(""))).unwrap();
  assert_eq!(evals.load(Ordering::Relaxed), 2, "alice and bob each once; alice repeats hit");
  assert_eq!(alice.tree, Node::raw("<alice>"), "the identity is a prop, the token is not");

  let dynamic = block_on(assemble(&runtime(Arc::new(AtomicU32::new(0)), DataSources::new()), &plan, &user("alice"), &Node::raw(""))).unwrap();
  assert_eq!(dynamic.tree, Node::raw("<page>"), "the counting evaluator ignores props");
}

struct PassThrough;

impl snapfire_fsr_runtime::Seeds for PassThrough {
  fn seed(&self, _ctx: &RequestCtx, data: &Data) -> futures_util::future::BoxFuture<'static, Result<Data, snapfire_fsr_runtime::LoadError>> {
    let data = data.clone();
    Box::pin(async move { Ok(data) })
  }
}

struct ContentShell;

impl Evaluator for ContentShell {
  fn evaluate(&self, _module: &ModuleId, _props: &Data) -> NodeChunks {
    Box::pin(stream::iter([Ok(Chunk::Slot(SlotName("content".into())))]))
  }
}

struct StoreEval(Arc<AtomicU32>);

impl Evaluator for StoreEval {
  fn evaluate(&self, _module: &ModuleId, props: &Data) -> NodeChunks {
    self.0.fetch_add(1, Ordering::Relaxed);
    let text = match props.get("$store") {
      Some(Value::Map(store)) => format!("<{:?}>", store.keys().collect::<Vec<_>>()),
      _ => "<no store>".to_owned(),
    };
    Box::pin(stream::iter([Ok(Chunk::Node(Node::raw(text)))]))
  }
}

#[test]
fn a_fixed_subtree_is_keyed_by_the_store_keys_it_reads_and_sees_only_those() {
  use snapfire_fsr_runtime::{subtree_shape, Reads, Static, SubtreeReads};
  let evals = Arc::new(AtomicU32::new(0));
  let count = Arc::new(AtomicU32::new(1));
  let other = Arc::new(AtomicU32::new(1));
  let mut sources = DataSources::new();
  let (c, o) = (Arc::clone(&count), Arc::clone(&other));
  sources.insert_fn("seeds", move |_p| {
    let (c, o) = (c.load(Ordering::Relaxed), o.load(Ordering::Relaxed));
    async move {
      let mut data = ValueMap::default();
      data.insert("cart/count".to_owned(), Value::int(c as i64));
      data.insert("other".to_owned(), Value::int(o as i64));
      Ok(data)
    }
  });
  let mut root = PlanNode::new(NodeId(0), ModuleId::new("layout.tera", "default"));
  root.data_source = Some(DataSourceId("seeds".into()));
  let mut leaf = cached_leaf(None);
  leaf.id = NodeId(1);
  let shape = subtree_shape(&leaf);
  root.children.push((SlotName("content".into()), leaf));
  let mut reads = Reads::new();
  reads.insert(shape, SubtreeReads::default().class(Static::Fixed).store_keys(vec!["cart/count".to_owned()]).path(false).csrf(false));
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(StoreEval(Arc::clone(&evals))));
  evaluators.register(|m: &ModuleId| m.path == "layout.tera", Arc::new(ContentShell));
  let rt = Runtime::builder().sources(sources).evaluators(evaluators).cache(Arc::new(MemoryCache::new())).store("seeds", Arc::new(PassThrough)).reads(reads).build();

  let render = |rt: &Arc<Runtime>| block_on(assemble(rt, &root, &RequestCtx::anonymous(Params::new()), &Node::raw(""))).unwrap();
  let first = render(&rt);
  assert!(format!("{:?}", first.tree).contains("[\\\"cart/count\\\"]"), "the page sees the key it reads and not `other`: {:?}", first.tree);
  other.store(2, Ordering::Relaxed);
  render(&rt);
  assert_eq!(evals.load(Ordering::Relaxed), 1, "a key the page does not read changing is a hit");
  count.store(2, Ordering::Relaxed);
  render(&rt);
  assert_eq!(evals.load(Ordering::Relaxed), 2, "the key it reads changing is a miss");
}

#[test]
fn warm_renders_record_a_build_and_answer_before_the_live_cache() {
  use snapfire_fsr_runtime::WarmRenders;
  let live = Arc::new(MemoryCache::new());
  let warm = WarmRenders::new(std::collections::HashMap::new(), live.clone());
  let entry = |text: &str| CacheEntry::new(Node::raw(text), Vec::new(), 1);

  block_on(live.put("k|a".to_owned(), entry("live")));
  assert_eq!(block_on(warm.get("k|a")).map(|e| e.node), Some(Node::raw("live")), "nothing warm, the live cache answers");

  warm.record(true);
  assert_eq!(block_on(warm.get("k|a")), None, "while recording every lookup misses");
  block_on(warm.put("k|a".to_owned(), entry("built")));
  warm.record(false);
  assert_eq!(block_on(warm.get("k|a")).map(|e| e.node), Some(Node::raw("built")), "the build's entry answers before the live one");
  assert_eq!(warm.len(), 1);

  block_on(warm.put("k|b".to_owned(), entry("request")));
  assert_eq!(warm.len(), 1, "a request's put reaches the live cache alone");
  assert_eq!(block_on(live.get("k|b")).map(|e| e.node), Some(Node::raw("request")));
  assert_eq!(block_on(warm.invalidate("k")), 2, "invalidation reaches the live cache alone");
  assert_eq!(block_on(warm.get("k|a")).map(|e| e.node), Some(Node::raw("built")));
}

/// A shell placing a deferred page and a memoized aside beside it, the aside reading `k`.
struct TwoSlots;

impl Evaluator for TwoSlots {
  fn evaluate(&self, _module: &ModuleId, _props: &Data) -> NodeChunks {
    Box::pin(stream::iter([Ok(Chunk::Slot(SlotName("content".into()))), Ok(Chunk::Slot(SlotName("aside".into())))]))
  }
}

struct PendingAside(Arc<AtomicU32>);

impl Evaluator for PendingAside {
  fn evaluate(&self, _module: &ModuleId, props: &Data) -> NodeChunks {
    self.0.fetch_add(1, Ordering::Relaxed);
    let pending = matches!(props.get(snapfire_fsr_runtime::PENDING_PROP), Some(Value::Seq(keys)) if !keys.is_empty());
    Box::pin(stream::iter([Ok(Chunk::Node(Node::raw(format!("<aside pending=\"{pending}\">"))))]))
  }
}

struct SeedsK;

impl snapfire_fsr_runtime::Seeds for SeedsK {
  fn seed(&self, _ctx: &RequestCtx, _data: &Data) -> futures_util::future::BoxFuture<'static, Result<Data, snapfire_fsr_runtime::LoadError>> {
    Box::pin(async move { Ok([("k".to_owned(), Value::Int(1))].into_iter().collect()) })
  }

  fn keys(&self) -> Option<Vec<String>> {
    Some(vec!["k".to_owned()])
  }
}

/// The shell and the page seed `k` the same, so the store a subtree reads is one value either way
/// and only whether `k` is pending tells the two renders apart.
#[test]
fn a_memoized_subtree_rendered_while_a_key_it_reads_was_pending_is_not_served_once_it_is_not() {
  use snapfire_fsr_runtime::{subtree_shape, Reads, Static, SubtreeReads};
  let plan = |deferred: bool| {
    let mut page = PlanNode::new(NodeId(1), ModuleId::new("page", "default"));
    page.data_source = Some(DataSourceId("page".into()));
    page.deferred = deferred;
    let mut aside = PlanNode::new(NodeId(2), ModuleId::new("aside", "default"));
    aside.cache_key = Some(CacheKey("aside".into()));
    let mut shell = PlanNode::new(NodeId(0), ModuleId::new("shell", "document"));
    shell.data_source = Some(DataSourceId("shell".into()));
    shell.children.push((SlotName("content".into()), page));
    shell.children.push((SlotName("aside".into()), aside));
    shell
  };
  let evals = Arc::new(AtomicU32::new(0));
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "shell", Arc::new(TwoSlots));
  evaluators.register(|m: &ModuleId| m.path == "page", Arc::new(CountingEval(Arc::new(AtomicU32::new(0)))));
  evaluators.register(|m: &ModuleId| m.path == "aside", Arc::new(PendingAside(evals.clone())));
  let mut sources = DataSources::new();
  sources.insert_fn("page", |_p| async move { Ok(ValueMap::default()) });
  sources.insert_fn("shell", |_p| async move { Ok(ValueMap::default()) });
  let mut reads = Reads::new();
  reads.insert(subtree_shape(&plan(true).children[1].1), SubtreeReads::default().class(Static::Fixed).store_keys(vec!["k".to_owned()]).path(false).csrf(false));
  let rt = Runtime::builder().sources(sources).evaluators(evaluators).store("shell", Arc::new(SeedsK)).store("page", Arc::new(SeedsK)).cache(Arc::new(MemoryCache::new())).reads(reads).build();
  let ctx = RequestCtx::anonymous(Params::new());
  let render = |deferred: bool| {
    let assembly = block_on(assemble(&rt, &plan(deferred), &ctx, snapfire_fsr_runtime::Head::new("t", Node::raw("")))).unwrap();
    let html: String = block_on(futures_util::StreamExt::collect::<Vec<_>>(snapfire_fsr_runtime::html_stream(assembly))).concat();
    html
  };

  assert!(render(true).contains("<aside pending=\"true\">"));
  assert_eq!(evals.load(Ordering::Relaxed), 1);
  assert!(render(false).contains("<aside pending=\"false\">"), "with the page in the same wave nothing is pending, so the entry taken while it was is not reused");
  assert_eq!(evals.load(Ordering::Relaxed), 2);
  assert!(render(true).contains("<aside pending=\"true\">"));
  assert_eq!(evals.load(Ordering::Relaxed), 2, "the entry taken while `k` was pending serves the next request where it is");
}

/// Renders the prop it is named for, `-` when the props carry none.
struct EchoEval(Arc<AtomicU32>, &'static str);

impl Evaluator for EchoEval {
  fn evaluate(&self, _module: &ModuleId, props: &snapfire_fsr_core::Data) -> snapfire_fsr_runtime::evaluator::NodeChunks {
    self.0.fetch_add(1, Ordering::Relaxed);
    let said = match props.get(self.1) {
      Some(Value::Str(s)) => s.to_string(),
      Some(other) => format!("{other:?}"),
      None => "-".to_owned(),
    };
    Box::pin(stream::iter([Ok(Chunk::Node(Node::raw(said)))]))
  }
}

fn echoing(evals: &Arc<AtomicU32>, prop: &'static str, reads: snapfire_fsr_runtime::SubtreeReads) -> (Arc<Runtime>, PlanNode) {
  use snapfire_fsr_runtime::{subtree_shape, Reads};
  let plan = cached_leaf(None);
  let mut table = Reads::new();
  table.insert(subtree_shape(&plan), reads);
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(EchoEval(Arc::clone(evals), prop)));
  (Runtime::builder().evaluators(evaluators).cache(Arc::new(MemoryCache::new())).reads(table).build(), plan)
}

#[test]
fn a_single_use_token_keeps_the_subtree_out_of_the_memo() {
  use snapfire_fsr_runtime::{Static, SubtreeReads};
  let evals = Arc::new(AtomicU32::new(0));
  let (rt, plan) = echoing(&evals, "csrf_token", SubtreeReads::default().class(Static::Dynamic).csrf(true));
  let minted = Arc::new(AtomicU32::new(0));
  let render = || {
    let mut ctx = RequestCtx::default();
    let minted = Arc::clone(&minted);
    ctx.csrf = CsrfHandle::new(None, move || format!("t{}", minted.fetch_add(1, Ordering::Relaxed)));
    block_on(assemble(&rt, &plan, &ctx, &Node::raw(""))).unwrap().tree
  };
  let first = render();
  let second = render();
  assert_eq!(evals.load(Ordering::Relaxed), 2, "a token good for one form is never shared");
  assert_ne!(first, second, "each render carries its own token: {first:?}");
}

#[test]
fn a_subtree_reading_the_nonce_is_never_served_another_responses() {
  use snapfire_fsr_runtime::{Static, SubtreeReads};
  let evals = Arc::new(AtomicU32::new(0));
  let (rt, plan) = echoing(&evals, "csp_nonce", SubtreeReads::default().class(Static::Dynamic).nonce(true));
  let render = |nonce: &str| {
    let mut ctx = RequestCtx::default();
    ctx.csp_nonce = Some(nonce.to_owned());
    block_on(assemble(&rt, &plan, &ctx, &Node::raw(""))).unwrap().tree
  };
  assert_eq!(render("n1"), Node::raw("n1"));
  assert_eq!(render("n2"), Node::raw("n2"), "the second response renders its own nonce");
  assert_eq!(evals.load(Ordering::Relaxed), 2);
}

#[test]
fn a_dynamic_subtree_reading_no_nonce_is_still_memoized_under_a_policy() {
  use snapfire_fsr_runtime::{Static, SubtreeReads};
  let evals = Arc::new(AtomicU32::new(0));
  let (rt, plan) = echoing(&evals, "params", SubtreeReads::default().class(Static::Dynamic));
  for nonce in ["n1", "n2"] {
    let mut ctx = RequestCtx::default();
    ctx.csp_nonce = Some(nonce.to_owned());
    block_on(assemble(&rt, &plan, &ctx, &Node::raw(""))).unwrap();
  }
  assert_eq!(evals.load(Ordering::Relaxed), 1, "a nonce it never renders keeps it out of nothing");
}

#[test]
fn a_subtree_reading_the_action_failure_shows_it_on_the_one_request_that_carries_it() {
  use snapfire_fsr_runtime::{Static, SubtreeReads};
  let evals = Arc::new(AtomicU32::new(0));
  let (rt, plan) = echoing(&evals, "action_failure", SubtreeReads::default().class(Static::Dynamic).failure(true));
  let render = |failure: Option<&str>| {
    let mut ctx = RequestCtx::default();
    ctx.failure = failure.map(Value::str);
    block_on(assemble(&rt, &plan, &ctx, &Node::raw(""))).unwrap().tree
  };
  assert_eq!(render(None), Node::raw("-"));
  assert_eq!(render(Some("taken")), Node::raw("taken"), "the request after a failed post shows the failure");
  assert_eq!(render(None), Node::raw("-"), "and the next does not show it again");
}

const SECRET: &str = "sk_live_51HqT9v2eZvKYlo2C";

struct BySource;

impl snapfire_fsr_runtime::LoadKeyer for BySource {
  fn key(&self, source: &DataSourceId, _ctx: &RequestCtx) -> Option<String> {
    Some(source.0.clone())
  }
}

/// A source that marks the secret and answers it under `shown` when `shows` holds, a plan alone otherwise, counting its runs.
fn marking_runtime(runs: Arc<AtomicU32>, shows: bool) -> Arc<Runtime> {
  let mut sources = DataSources::new();
  sources.insert_fn("account", move |ctx: RequestCtx| {
    runs.fetch_add(1, Ordering::Relaxed);
    ctx.taints.mark(SECRET, "the payments key").unwrap();
    async move {
      let mut data = ValueMap::default();
      data.insert("shown".to_owned(), Value::str(if shows { SECRET } else { "professional" }));
      Ok(data)
    }
  });
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(CountingEval(Arc::new(AtomicU32::new(0)))));
  Runtime::builder().sources(sources).evaluators(evaluators).load_keyer(Arc::new(BySource)).loads(Arc::new(snapfire_fsr_runtime::MemoryLoadCache::new())).build()
}

fn loading_leaf() -> PlanNode {
  let mut plan = PlanNode::new(NodeId(0), ModuleId::new("page.tera", "default"));
  plan.data_source = Some(DataSourceId("account".into()));
  plan
}

#[test]
fn a_load_answered_from_the_load_cache_marks_again_the_values_its_data_holds() {
  let runs = Arc::new(AtomicU32::new(0));
  let rt = marking_runtime(Arc::clone(&runs), true);
  block_on(assemble(&rt, &loading_leaf(), &RequestCtx::anonymous(Params::new()), &Node::raw(""))).unwrap();
  let second = RequestCtx::anonymous(Params::new());
  block_on(assemble(&rt, &loading_leaf(), &second, &Node::raw(""))).unwrap();
  assert_eq!(runs.load(Ordering::Relaxed), 1, "the second load is a hit");
  assert_eq!(second.taints.marked(), [(SECRET.to_owned(), "the payments key".to_owned())], "the hit marks what the data holds for the request it answers");
}

#[test]
fn a_load_answered_from_the_load_cache_marks_nothing_its_data_does_not_hold() {
  let runs = Arc::new(AtomicU32::new(0));
  let rt = marking_runtime(Arc::clone(&runs), false);
  block_on(assemble(&rt, &loading_leaf(), &RequestCtx::anonymous(Params::new()), &Node::raw(""))).unwrap();
  let second = RequestCtx::anonymous(Params::new());
  block_on(assemble(&rt, &loading_leaf(), &second, &Node::raw(""))).unwrap();
  assert_eq!(runs.load(Ordering::Relaxed), 1);
  assert!(second.taints.is_empty(), "{:?}", second.taints.marked());
}

struct Keeping(snapfire_fsr_runtime::Keep);

impl snapfire_fsr_runtime::LoadKeyer for Keeping {
  fn key(&self, source: &DataSourceId, _ctx: &RequestCtx) -> Option<String> {
    Some(source.0.clone())
  }

  fn keep(&self, _source: &DataSourceId) -> snapfire_fsr_runtime::Keep {
    self.0
  }
}

fn counting_runtime(runs: Arc<AtomicU32>, keyer: Keeping, loads: Arc<dyn snapfire_fsr_runtime::LoadCache>) -> Arc<Runtime> {
  let mut sources = DataSources::new();
  sources.insert_fn("account", move |_ctx: RequestCtx| {
    runs.fetch_add(1, Ordering::Relaxed);
    async move { Ok(ValueMap::default()) }
  });
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(CountingEval(Arc::new(AtomicU32::new(0)))));
  Runtime::builder().sources(sources).evaluators(evaluators).load_keyer(Arc::new(keyer)).loads(loads).build()
}

fn load_twice(rt: &Arc<Runtime>) {
  for _ in 0..2 {
    block_on(assemble(rt, &loading_leaf(), &RequestCtx::anonymous(Params::new()), &Node::raw(""))).unwrap();
  }
}

#[test]
fn a_load_its_keyer_says_never_to_keep_runs_on_every_request() {
  let runs = Arc::new(AtomicU32::new(0));
  let loads = Arc::new(snapfire_fsr_runtime::MemoryLoadCache::new());
  load_twice(&counting_runtime(Arc::clone(&runs), Keeping(snapfire_fsr_runtime::Keep::Never), loads.clone()));
  assert_eq!(runs.load(Ordering::Relaxed), 2);
  assert!(loads.snapshot().is_empty());
}

#[test]
fn a_load_kept_for_a_while_is_gone_once_that_while_has_passed() {
  let runs = Arc::new(AtomicU32::new(0));
  let loads = Arc::new(snapfire_fsr_runtime::FibreLoadCache::bounded(100, Duration::from_secs(1)));
  let rt = counting_runtime(Arc::clone(&runs), Keeping(snapfire_fsr_runtime::Keep::For(Duration::from_millis(50))), loads);
  load_twice(&rt);
  assert_eq!(runs.load(Ordering::Relaxed), 1, "the second request is a hit");
  std::thread::sleep(Duration::from_millis(200));
  load_twice(&rt);
  assert_eq!(runs.load(Ordering::Relaxed), 2, "the entry outlived the shorter lifetime it was put under, so it expired");
}

#[test]
fn warm_loads_answer_a_request_from_the_live_memo_behind_them_and_a_replace_empties_it() {
  let runs = Arc::new(AtomicU32::new(0));
  let live = Arc::new(snapfire_fsr_runtime::MemoryLoadCache::new());
  let warm = Arc::new(snapfire_fsr_runtime::WarmLoads::with_live(std::collections::HashMap::new(), live.clone()));
  let rt = counting_runtime(Arc::clone(&runs), Keeping(snapfire_fsr_runtime::Keep::Memo), warm.clone());
  load_twice(&rt);
  assert_eq!(runs.load(Ordering::Relaxed), 1, "the request wrote the live memo behind the warmed entries");
  assert_eq!(live.snapshot().len(), 1);
  warm.replace(std::collections::HashMap::new());
  assert!(live.snapshot().is_empty(), "a rebuild drops every live entry");
  load_twice(&rt);
  assert_eq!(runs.load(Ordering::Relaxed), 2);
}

#[test]
fn a_render_entry_is_gone_soon_after_its_lifetime() {
  let entry = CacheEntry::new(Node::raw("<p>one</p>"), Vec::new(), 0);
  let cache = FibreCache::bounded(64, Duration::from_millis(100));
  block_on(cache.put("page|a".to_owned(), entry.clone()));
  assert_eq!(block_on(cache.get("page|a")), Some(entry));
  std::thread::sleep(Duration::from_millis(300));
  assert_eq!(block_on(cache.get("page|a")), None, "an entry put for 100 ms answers 300 ms later");
}

#[test]
fn a_function_answer_is_gone_after_the_shorter_of_its_policy_ttl_and_the_memos_and_a_clear_drops_every_one() {
  use snapfire_fsr_runtime::{CachedCall, CallMemo, FibreCallMemo};
  let memo = FibreCallMemo::bounded(100, Duration::from_millis(400));
  memo.put("short".to_owned(), CachedCall::new(Value::Int(1), Vec::new()), Duration::from_millis(50));
  memo.put("long".to_owned(), CachedCall::new(Value::Int(2), Vec::new()), Duration::from_secs(3600));
  memo.put("kept".to_owned(), CachedCall::new(Value::Int(3), Vec::new()), Duration::from_secs(3600));
  assert_eq!(memo.get("short").map(|call| call.value), Some(Value::Int(1)));
  std::thread::sleep(Duration::from_millis(200));
  assert_eq!(memo.get("short"), None, "its own ttl passed");
  assert_eq!(memo.get("long").map(|call| call.value), Some(Value::Int(2)));
  std::thread::sleep(Duration::from_millis(400));
  assert_eq!(memo.get("long"), None, "the memo's own ttl bounds a longer policy");
  memo.put("kept".to_owned(), CachedCall::new(Value::Int(3), Vec::new()), Duration::from_secs(3600));
  memo.clear();
  assert_eq!(memo.get("kept"), None);
}

#[test]
fn a_function_answer_put_with_a_stale_window_is_fresh_for_its_ttl_then_stale_then_gone() {
  use snapfire_fsr_runtime::{CachedCall, CallMemo, FibreCallMemo};
  let memo = FibreCallMemo::bounded(100, Duration::from_secs(2));
  memo.put_stale("k".to_owned(), CachedCall::new(Value::Int(1), Vec::new()), Duration::from_millis(100), Duration::from_millis(400));
  assert!(memo.get("k").is_some_and(|call| !call.is_stale()), "fresh inside its ttl");
  std::thread::sleep(Duration::from_millis(200));
  assert!(memo.get("k").is_some_and(|call| call.is_stale() && call.value == Value::Int(1)), "stale past its ttl, inside its window");
  std::thread::sleep(Duration::from_millis(500));
  assert_eq!(memo.get("k"), None, "gone past its ttl and its window");
}

#[test]
fn a_stale_window_starts_where_the_memos_own_lifetime_cuts_a_longer_ttl() {
  use snapfire_fsr_runtime::{CachedCall, CallMemo, FibreCallMemo};
  let memo = FibreCallMemo::bounded(100, Duration::from_millis(100));
  memo.put_stale("k".to_owned(), CachedCall::new(Value::Int(1), Vec::new()), Duration::from_secs(3600), Duration::from_secs(5));
  std::thread::sleep(Duration::from_millis(200));
  assert!(memo.get("k").is_some_and(|call| call.is_stale()), "fresh for the memo's 100 ms, then stale");
}

#[test]
fn a_refresher_runs_one_refresh_per_key_at_a_time_and_none_without_a_spawn() {
  use std::sync::atomic::{AtomicUsize, Ordering};
  use snapfire_fsr_runtime::{Refresher, Spawn};
  struct Hold(parking_lot::Mutex<Vec<snapfire_fsr_runtime::BoxFuture<'static, ()>>>);
  impl Spawn for Hold {
    fn spawn(&self, work: snapfire_fsr_runtime::BoxFuture<'static, ()>) -> bool {
      self.0.lock().push(work);
      true
    }
  }
  assert!(!Refresher::default().refresh("k".to_owned(), Box::pin(async {})), "nothing to run it on");
  let held = Arc::new(Hold(parking_lot::Mutex::new(Vec::new())));
  let refresher = Refresher::new(held.clone());
  let runs = Arc::new(AtomicUsize::new(0));
  for _ in 0..3 {
    let runs = runs.clone();
    assert!(refresher.refresh("k".to_owned(), Box::pin(async move {
      runs.fetch_add(1, Ordering::SeqCst);
    })));
  }
  assert!(refresher.is_refreshing("k"));
  let work: Vec<_> = held.0.lock().drain(..).collect();
  assert_eq!(work.len(), 1, "one refresh for three stale reads");
  for work in work {
    block_on(work);
  }
  assert_eq!(runs.load(Ordering::SeqCst), 1);
  assert!(!refresher.is_refreshing("k"), "a finished refresh lets the next one run");
}

#[test]
fn a_render_put_under_a_policy_is_fresh_for_the_shorter_ttl_then_stale_then_gone_and_stays_indexed() {
  let entry = CacheEntry::new(Node::raw("<p>one</p>"), Vec::new(), 0);
  let cache = FibreCache::bounded(64, Duration::from_millis(100));
  block_on(cache.put_for("page|a".to_owned(), entry, Duration::from_secs(3600), Some(Duration::from_millis(400))));
  assert_eq!(cache.indexed("page"), 1, "a policy's entry is invalidated by its plan key like any other");
  assert!(block_on(cache.get("page|a")).is_some_and(|hit| !hit.is_stale()));
  std::thread::sleep(Duration::from_millis(200));
  assert!(block_on(cache.get("page|a")).is_some_and(|hit| hit.is_stale()), "fresh for the cache's 100 ms, then stale");
  std::thread::sleep(Duration::from_millis(500));
  assert_eq!(block_on(cache.get("page|a")), None, "gone past its stale window");
}

#[test]
fn a_short_policy_ttl_ends_on_time_under_a_long_memo_lifetime() {
  use snapfire_fsr_runtime::{CachedCall, CallMemo, FibreCallMemo, FibreLoadCache, LoadCache, CachedLoad};
  let calls = FibreCallMemo::bounded(100, Duration::from_secs(300));
  calls.put("plain".to_owned(), CachedCall::new(Value::Int(1), Vec::new()), Duration::from_millis(100));
  calls.put_stale("stale".to_owned(), CachedCall::new(Value::Int(2), Vec::new()), Duration::from_millis(100), Duration::from_millis(100));
  let loads = FibreLoadCache::bounded(100, Duration::from_secs(300));
  block_on(loads.put_for("load".to_owned(), CachedLoad::new(Data::default(), Vec::new()), Duration::from_millis(100)));
  assert!(calls.get("plain").is_some() && calls.get("stale").is_some() && block_on(loads.get("load")).is_some());
  std::thread::sleep(Duration::from_millis(350));
  assert_eq!(calls.get("plain"), None, "a function answer kept for 100 ms answers 350 ms later");
  assert_eq!(calls.get("stale"), None, "a function answer fresh for 100 ms and stale for 100 more answers 350 ms later");
  assert_eq!(block_on(loads.get("load")), None, "a load kept for 100 ms answers 350 ms later");
}
