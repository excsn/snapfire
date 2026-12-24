use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use futures_util::stream;
use parking_lot::Mutex;
use snapfire_fsr_core::{CacheKey, Data, DataSourceId, ModuleId, Node, NodeId, Params, PlanNode, Value, ValueMap};
use snapfire_fsr_runtime::{Chunk, DataSources, Evaluator, Evaluators, MemoryCache, NodeChunks, RequestCtx, Runtime, assemble};
use snapfire_fsr_service::{Contract, Field, Freshness, Method, MockTransport, Recording, Service, Services, Type};

fn map(entries: &[(&str, Value)]) -> Value {
  let mut map = ValueMap::default();
  for (key, value) in entries {
    map.insert((*key).to_owned(), value.clone());
  }
  Value::Map(map)
}

fn args(q: &Value) -> ValueMap {
  let mut args = ValueMap::default();
  args.insert("q".to_owned(), q.clone());
  args
}

async fn data_cache_shares(a: &Value, b: &Value) -> bool {
  let contract = Contract::new().service("s", Service::new().method("m", Method::new(vec![Field::new("q", Type::Dynamic)], Type::Str).cached(Freshness::ttl("30s").shared())));
  let transport = Arc::new(Recording::over(MockTransport::new().returns("s.m", Value::str("answer"))));
  let services = Services::builder().contract(contract).default_transport(transport.clone()).data_cache(100).build();
  let anon = services.bind_anonymous();
  anon.call("s", "m", args(a)).await.unwrap();
  anon.call("s", "m", args(b)).await.unwrap();
  transport.calls().len() == 1
}

struct CountingEval(Arc<AtomicU32>);

impl Evaluator for CountingEval {
  fn evaluate(&self, _module: &ModuleId, _props: &Data) -> NodeChunks {
    self.0.fetch_add(1, Ordering::Relaxed);
    Box::pin(stream::iter([Ok(Chunk::Node(Node::raw("<page>")))]))
  }
}

async fn render_memo_shares(a: &Value, b: &Value) -> bool {
  let evals = Arc::new(AtomicU32::new(0));
  let mut evaluators = Evaluators::new();
  evaluators.register(|m: &ModuleId| m.path == "page.tera", Arc::new(CountingEval(Arc::clone(&evals))));
  let answers = Arc::new(Mutex::new(vec![args(b), args(a)]));
  let mut sources = DataSources::new();
  sources.insert_fn("q", move |_p| {
    let answer = answers.lock().pop().expect("one answer per request");
    async move { Ok(answer) }
  });
  let rt = Runtime::builder().sources(sources).evaluators(evaluators).cache(Arc::new(MemoryCache::new())).build();
  let mut plan = PlanNode::new(NodeId(0), ModuleId::new("page.tera", "default"));
  plan.cache_key = Some(CacheKey("page".into()));
  plan.data_source = Some(DataSourceId("q".into()));
  for _ in 0..2 {
    assemble(&rt, &plan, &RequestCtx::anonymous(Params::new()), &Node::raw("")).await.unwrap();
  }
  evals.load(Ordering::Relaxed) == 1
}

async fn sharing(a: &Value, b: &Value) -> (bool, bool) {
  (data_cache_shares(a, b).await, render_memo_shares(a, b).await)
}

fn nan(bits: u64) -> Value {
  Value::F64(f64::from_bits(bits))
}

fn variant(tag: &str, payload: Option<Value>) -> Value {
  Value::Variant { tag: tag.to_owned(), payload: payload.map(Box::new) }
}

#[tokio::test]
async fn equal_values_share_an_answer_under_the_data_cache_and_the_render_memo() {
  let cases = [
    ("maps in two key orders", map(&[("a", Value::int(1)), ("b", Value::str("x"))]), map(&[("b", Value::str("x")), ("a", Value::int(1))])),
    ("two NaN bit patterns", nan(0x7ff8_0000_0000_0000), nan(0xfff8_0000_0000_0001)),
    ("a variant built twice", variant("Up", Some(map(&[("since", Value::int(3)), ("by", Value::str("ops"))]))), variant("Up", Some(map(&[("by", Value::str("ops")), ("since", Value::int(3))])))),
    ("an unsigned and a signed int of one value", Value::UInt(7), Value::Int(7)),
  ];
  let mut wrong = Vec::new();
  for (name, a, b) in &cases {
    let got = sharing(a, b).await;
    if got != (true, true) {
      wrong.push(format!("{name}: (data cache, render memo) = {got:?}"));
    }
  }
  assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test]
async fn distinct_values_are_told_apart_under_the_data_cache_and_the_render_memo() {
  let cases = [
    ("an int and a float of one value", Value::int(1), Value::F64(1.0)),
    ("an f32 and an f64 of one value", Value::F32(1.5), Value::F64(1.5)),
    ("null and a variant tagged null", Value::Null, variant("null", None)),
    ("a key holding the separators of two keys", map(&[("a", Value::int(1)), ("b", Value::int(2))]), map(&[("a:1,b", Value::int(2))])),
    ("a payload and a tag spelling one", variant("x", Some(Value::int(1))), variant("x(1)", None)),
    ("bytes and a variant spelling them", Value::Bytes(vec![0]), variant("b:00", None)),
    ("zero and negative zero", Value::F64(0.0), Value::F64(-0.0)),
  ];
  let mut wrong = Vec::new();
  for (name, a, b) in &cases {
    let got = sharing(a, b).await;
    if got != (false, false) {
      wrong.push(format!("{name}: (data cache, render memo) = {got:?}"));
    }
  }
  assert!(wrong.is_empty(), "{wrong:#?}");
}
