//! A cache tag two sites share through `@`: a drop in one site reaches the
//! other's cached answers, a prefixed tag stays the site's own and the boot
//! report names the sharing.

use std::path::PathBuf;
use std::sync::Arc;

use snapfire_fsr_core::Value;
use snapfire_fsr_host::{Host, Loader, Mount, RenderMode};
use snapfire_fsr_runtime::SessionCell;
use snapfire_fsr_service::{MockTransport, Recording};

fn dir(tag: &str) -> PathBuf {
  static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-tags-{tag}-{}-{nanos}-{n}", std::process::id()));
  std::fs::create_dir_all(dir.join("generated/contracts")).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  dir
}

fn write_plan(dir: &std::path::Path, manifest: &snapfire_fsr_plan::Manifest) {
  std::fs::write(dir.join("generated/plan.sexp"), manifest.to_sexpr()).unwrap();
}

const SHELL_PLAN: &str = r#"(plan 2)
(route /
  (node 0
    shell#document
    (slot content
      (node 1 routes/layout.tsx#default (slot content (node 2 routes/index/page.tsx#default))))))
"#;

/// Site a: a page whose loader reads a method cached under the shared tag.
const A_PLAN: &str = r#"(plan 2)
(route /
  (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default (source index)))))
(source index lowered (module routes/page.loader.ts) (body (ret (obj (items (call cat list))))))
"#;
const A_CONTRACT: &str = r#"{ "services": { "cat": { "methods": { "list": { "params": [], "returns": { "list": "str" },
  "cache": { "ttl": "5m", "scope": "shared", "tags": ["@catalog"] } } } } } }"#;

/// Site b: one action drops the shared tag, the other a tag of its own.
const B_PLAN: &str = r#"(plan 2)
(route / (node 0 shell#document (slot content (node 1 routes/index/page.tsx#default))))
(action index.drop_shared lowered (module routes/actions.ts) (body (ret (call ledger pay))))
(action index.drop_own lowered (module routes/actions.ts) (body (ret (call ledger touch))))
"#;
const B_CONTRACT: &str = r#"{ "services": { "ledger": { "methods": {
  "pay": { "params": [], "returns": "str", "writes": ["@catalog"] },
  "touch": { "params": [], "returns": "str", "writes": ["catalog"] } } } } }"#;

fn site(name: &str, plan: &str, contract: &str) -> PathBuf {
  let dir = dir(name);
  let manifest = snapfire_fsr_plan::Manifest::from_text(plan).unwrap().namespaced(name, &format!("/{name}"), "shell#document");
  write_plan(&dir, &manifest);
  let contract = snapfire_fsr_service::Contract::from_json(contract).unwrap().namespaced(name);
  std::fs::write(dir.join(format!("generated/contracts/{name}.json")), contract.to_json()).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    format!("[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"site-key\"\n\n[site]\nname = \"{name}\"\nat = \"/{name}\"\n"),
  )
  .unwrap();
  dir
}

fn shell() -> PathBuf {
  let dir = dir("shell");
  write_plan(&dir, &snapfire_fsr_plan::Manifest::from_text(SHELL_PLAN).unwrap());
  std::fs::write(dir.join("generated/contracts/shell.json"), "{}").unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    "[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"shell-key\"\n\n[cache]\ncapacity = 100\nttl = \"1m\"\n\n[cache.data]\ncapacity = 50\n",
  )
  .unwrap();
  dir
}

#[tokio::test]
async fn a_drop_of_a_shared_tag_in_one_site_reaches_another_sites_cached_answer_and_a_prefixed_tag_does_not() {
  let transport = Arc::new(
    Recording::over(MockTransport::new()
      .returns("a:cat.list", Value::seq(vec![Value::str("socks")]))
      .returns("b:ledger.pay", Value::str("paid"))
      .returns("b:ledger.touch", Value::str("touched"))),
  );
  let a = site("a", A_PLAN, A_CONTRACT);
  let b = site("b", B_PLAN, B_CONTRACT);
  let host = Host::from(shell().join("fsr.common.toml"))
    .unwrap()
    .services_over(transport.clone())
    .mount(Mount::new("a", "dev", "-", false, Loader::at(&a).load().unwrap()))
    .mount(Mount::new("b", "dev", "-", false, Loader::at(&b).load().unwrap()))
    .build()
    .unwrap();
  let report = host.report().to_string();
  assert!(report.contains("cached    a:cat.list             ttl 5m shared [@catalog]"), "{report}");
  assert!(report.contains("b:ledger.touch         [b:catalog]"), "a bare tag takes the site's prefix: {report}");
  assert!(report.contains("shared    @catalog               cached by [a:cat.list], dropped by [b:ledger.pay]"), "{report}");

  let list_calls = || transport.calls().iter().filter(|(p, _, _)| p == "a:cat.list").count();
  let render = || host.render_to_string("/a", RenderMode::Html, SessionCell::default());
  assert!(render().await.unwrap().contains("socks"));
  render().await.unwrap();
  assert_eq!(list_calls(), 1, "the second render read the entry");

  host.call_action("b:index.drop_own", SessionCell::default(), Value::Null).await.unwrap();
  render().await.unwrap();
  assert_eq!(list_calls(), 1, "b's own tag is b:catalog and touches nothing of a's");

  host.call_action("b:index.drop_shared", SessionCell::default(), Value::Null).await.unwrap();
  render().await.unwrap();
  assert_eq!(list_calls(), 2, "the shared tag dropped a's answer");
}

const MEMO_PLAN: &str = r#"(plan 2)
(route / (node 0 routes/index/page.tsx#default (source index)))
(source index lowered (module routes/page.loader.ts) (body (ret (obj (items (call cat list))))))
"#;
const MEMO_CONTRACT: &str = r#"{ "services": {
  "cat": { "methods": { "list": { "params": [], "returns": { "list": "str" }, "cache": { "ttl": "5m", "scope": "shared", "tags": ["catalog"] } } } },
  "ledger": { "methods": { "pay": { "params": [], "returns": "str", "writes": ["catalog"] } } } } }"#;

#[tokio::test]
async fn a_write_to_a_tag_makes_the_next_request_run_the_loader_that_read_under_it() {
  use snapfire_fsr_core::{Node, Params, ValueMap};
  let transport = Arc::new(MockTransport::new().returns("cat.list", Value::seq(vec![Value::str("socks")])).returns("ledger.pay", Value::str("paid")));
  let services = snapfire_fsr_service::Services::builder()
    .contract(snapfire_fsr_service::Contract::from_json(MEMO_CONTRACT).unwrap())
    .default_transport(transport)
    .data_cache(10)
    .build();
  let app = snapfire_fsr::App::from_manifest(MEMO_PLAN)
    .unwrap()
    .services(services)
    .loads(Arc::new(snapfire_fsr_runtime::MemoryLoadCache::new()))
    .evaluator(|_: &snapfire_fsr_core::ModuleId| true, Arc::new(snapfire_fsr_runtime::NullEvaluator))
    .build()
    .unwrap();
  let plan = snapfire_fsr_runtime::Resolver::resolve(&app.resolver, snapfire_fsr_runtime::EntryId(0), &Params::new()).unwrap();
  let cache = app.services.data_cache().unwrap();
  let loader_runs = || cache.hits() + cache.misses();
  let render = || async {
    let mut ctx = snapfire_fsr_runtime::RequestCtx::anonymous(Params::new());
    ctx.services = app.services.bind_anonymous();
    snapfire_fsr_runtime::assemble(&app.runtime, &plan, &ctx, &Node::raw("")).await.unwrap();
  };
  render().await;
  render().await;
  assert_eq!(loader_runs(), 1, "the second request is answered by the load memo");
  app.services.bind_anonymous().call("ledger", "pay", ValueMap::default()).await.unwrap();
  render().await;
  assert_eq!(loader_runs(), 2, "the write moved catalog, so the loader ran again");
  assert_eq!(cache.misses(), 2, "and its call missed the data cache");
}

const LIVE_PLAN: &str = r#"(plan 2)
(route / (node 0 routes/index/page.tsx#default (source index)))
(route /live (node 0 routes/live/page.tsx#default (source live)))
(source index lowered (module routes/page.loader.ts) (body (ret (obj (items (call cat list))))))
(source live lowered (module routes/live/page.loader.ts) (body (ret (obj (n (session count)) (items (call cat recent))))))
(action index.pay lowered (module routes/actions.ts) (body (ret (call ledger pay))))
"#;
const LIVE_CONTRACT: &str = r#"{ "services": {
  "cat": { "methods": {
    "list": { "params": [], "returns": { "list": "str" }, "cache": { "ttl": "5m", "scope": "shared", "tags": ["catalog"] } },
    "recent": { "params": [], "returns": { "list": "str" } } } },
  "ledger": { "methods": { "pay": { "params": [], "returns": "str", "writes": ["catalog"] } } } } }"#;

fn live_app() -> PathBuf {
  let dir = dir("live");
  write_plan(&dir, &snapfire_fsr_plan::Manifest::from_text(LIVE_PLAN).unwrap());
  std::fs::write(dir.join("generated/contracts/app.json"), LIVE_CONTRACT).unwrap();
  std::fs::write(
    dir.join("fsr.common.toml"),
    "[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"app-key\"\n\n[cache]\ncapacity = 100\nttl = \"1m\"\n\n[cache.data]\ncapacity = 50\n",
  )
  .unwrap();
  dir
}

#[tokio::test]
async fn under_cache_a_fixed_loader_runs_once_across_requests_and_again_after_its_tag_moves() {
  let transport = Arc::new(Recording::over(
    MockTransport::new()
      .returns("cat.list", Value::seq(vec![Value::str("socks")]))
      .returns("cat.recent", Value::seq(vec![Value::str("hats")]))
      .returns("ledger.pay", Value::str("paid")),
  ));
  let host = Host::from(live_app().join("fsr.common.toml")).unwrap().services_over(transport.clone()).build().unwrap();
  let services = host.services();
  let cache = services.data_cache().unwrap();
  let index_runs = || cache.hits() + cache.misses();
  let render = |path: &'static str| host.render_to_string(path, RenderMode::Html, SessionCell::default());

  render("/").await.unwrap();
  render("/").await.unwrap();
  assert_eq!(index_runs(), 1, "the second request is answered by the load memo");

  host.call_action("index.pay", SessionCell::default(), Value::Null).await.unwrap();
  render("/").await.unwrap();
  assert_eq!(index_runs(), 2, "the write moved catalog, so the loader ran again");
  render("/").await.unwrap();
  assert_eq!(index_runs(), 2, "and its new answer is kept");

  host.invalidate_tags(["catalog"]);
  render("/").await.unwrap();
  assert_eq!(index_runs(), 3, "an explicit invalidation moves the same generation");
}

#[tokio::test]
async fn under_cache_a_dynamic_loader_runs_on_every_request() {
  let transport = Arc::new(Recording::over(MockTransport::new().returns("cat.list", Value::seq(vec![])).returns("cat.recent", Value::seq(vec![Value::str("hats")]))));
  let host = Host::from(live_app().join("fsr.common.toml")).unwrap().services_over(transport.clone()).build().unwrap();
  let live_runs = || transport.calls().iter().filter(|(p, _, _)| p == "cat.recent").count();
  for _ in 0..3 {
    host.render_to_string("/live", RenderMode::Html, SessionCell::default()).await.unwrap();
  }
  assert_eq!(live_runs(), 3);
}

#[tokio::test]
async fn under_cache_a_fixed_loader_calling_an_uncached_method_runs_on_every_request() {
  const PLAN: &str = r#"(plan 2)
(route / (node 0 routes/index/page.tsx#default (source index)))
(source index lowered (module routes/page.loader.ts) (body (ret (obj (items (call cat recent))))))
"#;
  let dir = live_app();
  write_plan(&dir, &snapfire_fsr_plan::Manifest::from_text(PLAN).unwrap());
  let transport = Arc::new(Recording::over(MockTransport::new().returns("cat.recent", Value::seq(vec![Value::str("hats")]))));
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport.clone()).build().unwrap();
  for _ in 0..2 {
    host.render_to_string("/", RenderMode::Html, SessionCell::default()).await.unwrap();
  }
  assert_eq!(transport.calls().len(), 2, "an answer the contract does not let anyone keep is not kept by the load memo either");
}

#[tokio::test]
async fn under_cache_a_loader_reading_a_query_key_runs_once_per_distinct_value() {
  const PLAN: &str = r#"(plan 2)
(route / (node 0 routes/index/page.tsx#default (source index)))
(source index lowered (module routes/page.loader.ts) (body (ret (obj (q (query q)) (items (call cat list))))))
"#;
  let dir = live_app();
  write_plan(&dir, &snapfire_fsr_plan::Manifest::from_text(PLAN).unwrap());
  let transport = Arc::new(Recording::over(MockTransport::new().returns("cat.list", Value::seq(vec![Value::str("socks")]))));
  let host = Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport.clone()).build().unwrap();
  let services = host.services();
  let cache = services.data_cache().unwrap();
  let index_runs = || cache.hits() + cache.misses();
  let render = |path: &'static str| host.render_to_string(path, RenderMode::Html, SessionCell::default());

  render("/?q=a").await.unwrap();
  render("/?q=a").await.unwrap();
  assert_eq!(index_runs(), 1, "the second request for q=a is answered by the load memo");
  render("/?q=b").await.unwrap();
  assert_eq!(index_runs(), 2, "q=b is a load of its own");
  render("/?q=a&page=2").await.unwrap();
  render("/?q=b").await.unwrap();
  assert_eq!(index_runs(), 2, "a key the loader does not read changes nothing");
  render("/").await.unwrap();
  assert_eq!(index_runs(), 3, "no q is a value of its own");
}
