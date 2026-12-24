//! A render memo hit: one cached leaf whose loader answers a prebuilt map of
//! `rows` records, assembled again and again after the first request filled
//! the memo. Each cell runs for a fixed time and prints how many hits it got.
//!
//! `cargo bench -p snapfire_fsr_runtime --bench memo_hit -- <rows> <seconds>`

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use futures_util::stream;
use snapfire_fsr_core::{CacheKey, Data, DataSourceId, ModuleId, Node, NodeId, Params, PlanNode, Value, ValueMap};
use snapfire_fsr_runtime::{Chunk, DataSources, Evaluator, Evaluators, MemoryCache, NodeChunks, RequestCtx, Runtime, assemble};

struct CountingEval(Arc<AtomicU32>);

impl Evaluator for CountingEval {
  fn evaluate(&self, _module: &ModuleId, _props: &Data) -> NodeChunks {
    self.0.fetch_add(1, Ordering::Relaxed);
    Box::pin(stream::iter([Ok(Chunk::Node(Node::raw("<page>")))]))
  }
}

fn record(i: i64) -> Value {
  let mut row = ValueMap::default();
  row.insert("id".to_owned(), Value::int(i));
  row.insert("name".to_owned(), Value::str(format!("server-{i:04}")));
  row.insert("load".to_owned(), Value::F64(i as f64 * 0.37));
  row.insert("tags".to_owned(), Value::seq(vec![Value::str("eu"), Value::str("prod")]));
  row.insert("status".to_owned(), Value::Variant { tag: "Up".to_owned(), payload: Some(Box::new(Value::int(i * 3))) });
  Value::Map(row)
}

fn data(rows: usize) -> ValueMap {
  let mut data = ValueMap::default();
  data.insert("rows".to_owned(), Value::seq((0..rows as i64).map(record).collect::<Vec<_>>()));
  data.insert("title".to_owned(), Value::str("Servers"));
  data
}

fn main() {
  let mut args = std::env::args().skip(1).filter(|a| a != "--bench");
  let rows: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(100);
  let seconds: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(10);

  let evals = Arc::new(AtomicU32::new(0));
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(CountingEval(Arc::clone(&evals))));
  let answer = data(rows);
  let mut sources = DataSources::new();
  sources.insert_fn("rows", move |_p| {
    let answer = answer.clone();
    async move { Ok(answer) }
  });
  let rt = Runtime::builder().sources(sources).evaluators(evaluators).cache(Arc::new(MemoryCache::new())).build();
  let mut plan = PlanNode::new(NodeId(0), ModuleId::new("page.tera", "default"));
  plan.cache_key = Some(CacheKey("page".into()));
  plan.data_source = Some(DataSourceId("rows".into()));
  let shell = Node::raw("");

  block_on(assemble(&rt, &plan, &RequestCtx::anonymous(Params::new()), &shell)).expect("the first request fills the memo");
  let limit = Duration::from_secs(seconds);
  let start = Instant::now();
  let mut hits: u64 = 0;
  while start.elapsed() < limit {
    for _ in 0..64 {
      let out = block_on(assemble(&rt, &plan, &RequestCtx::anonymous(Params::new()), &shell)).expect("a hit");
      std::hint::black_box(out);
    }
    hits += 64;
  }
  let elapsed = start.elapsed();
  let evaluated = evals.load(Ordering::Relaxed);
  assert_eq!(evaluated, 1, "every request after the first is a memo hit");
  println!("rows={rows} seconds={seconds} hits={hits} ops_per_s={:.0} ns_per_op={:.1} evaluations={evaluated}", hits as f64 / elapsed.as_secs_f64(), elapsed.as_nanos() as f64 / hits as f64);
}
