//! A `cached` function under `[cache]`: its answer is kept by its id, its arguments, the request parts it reads and the generations of its tags, under its policy's scope.

use std::path::PathBuf;
use std::sync::Arc;

use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_host::{Host, RenderMode};
use snapfire_fsr_runtime::{Identity, SessionCell};
use snapfire_fsr_service::{MockTransport, Recording};

const ID: &str = "src/lib/search.ts#search@00000000000000aa";

fn plan(function: &str, call: &str, cache: &str) -> String {
  format!(
    r#"(plan 8)
(route / (node 0 routes/index/page.tsx#default (source index)))
(source index lowered (module routes/page.loader.ts) (body (ret (obj (found (apply (fn (term) (memo "{ID}" {function} term)) {call}))))))
(action index.pay lowered (module routes/actions.ts) (body (ret (call ledger pay))))
(function src/lib/search.ts search 00000000000000aa {cache})
"#
  )
}

const CALLS_RECENT: &str = "(fn (term) (call cat recent (term term)))";
const CONTRACT: &str = r#"{ "services": {
  "cat": { "methods": { "recent": { "params": [{ "name": "term", "type": "str" }], "returns": { "list": "str" } } } },
  "ledger": { "methods": { "pay": { "params": [], "returns": "str", "writes": ["catalog"] } } } } }"#;
const CACHE: &str = "\n[cache]\ncapacity = 100\nttl = \"1m\"\n";

fn app(plan: &str, config: &str) -> PathBuf {
  static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cached-{}-{nanos}-{n}", std::process::id()));
  std::fs::create_dir_all(dir.join("generated/contracts")).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  std::fs::write(dir.join("generated/plan.sexp"), plan).unwrap();
  std::fs::write(dir.join("generated/contracts/app.json"), CONTRACT).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"app-key\"\n{config}")).unwrap();
  dir
}

fn host(plan: &str, config: &str) -> (Host, Arc<Recording>) {
  let transport = Arc::new(Recording::over(MockTransport::new().returns("cat.recent", Value::seq(vec![Value::str("hats")])).returns("ledger.pay", Value::str("paid"))));
  let host = Host::from(app(plan, config).join("fsr.common.toml")).unwrap().services_over(transport.clone()).build().unwrap_or_else(|e| panic!("{e}"));
  (host, transport)
}

fn runs(transport: &Recording) -> usize {
  transport.calls().iter().filter(|(p, _, _)| p == "cat.recent").count()
}

async fn render(host: &Host, path: &str) -> String {
  host.render_to_string(path, RenderMode::Html, SessionCell::default()).await.unwrap_or_else(|e| panic!("{e}"))
}

#[tokio::test]
async fn under_cache_a_cached_function_called_again_with_the_same_arguments_runs_once() {
  let (host, transport) = host(&plan(CALLS_RECENT, "(query n)", "(cache (ttl 5m) (scope shared))"), CACHE);
  let page = render(&host, "/?n=1").await;
  assert!(page.contains("hats"), "{page}");
  render(&host, "/?n=1").await;
  assert_eq!(runs(&transport), 1, "the second call was answered by the function memo");
  render(&host, "/?n=2").await;
  assert_eq!(runs(&transport), 2, "other arguments are a call of their own");
  render(&host, "/?n=1").await;
  render(&host, "/?n=2").await;
  assert_eq!(runs(&transport), 2, "and both are kept");
}

#[tokio::test]
async fn under_cache_a_cached_function_runs_again_after_an_action_writes_its_tag() {
  let (host, transport) = host(&plan(CALLS_RECENT, "\"socks\"", "(cache (ttl 5m) (scope shared) (tags \"catalog\"))"), CACHE);
  render(&host, "/").await;
  render(&host, "/").await;
  assert_eq!(runs(&transport), 1);
  host.call_action("index.pay", SessionCell::default(), Value::Null).await.unwrap();
  render(&host, "/").await;
  assert_eq!(runs(&transport), 2, "the write moved catalog, so the function ran again");
  render(&host, "/").await;
  assert_eq!(runs(&transport), 2, "and its new answer is kept");
  host.invalidate_tags(["catalog"]);
  render(&host, "/").await;
  assert_eq!(runs(&transport), 3, "an explicit invalidation moves the same generation");
}

#[tokio::test]
async fn under_cache_a_cached_function_reading_a_query_key_runs_once_per_value_of_it() {
  let reads_q = "(fn (term) (call cat recent (term (query q))))";
  let (host, transport) = host(&plan(reads_q, "\"socks\"", "(cache (ttl 5m) (scope shared))"), CACHE);
  render(&host, "/?q=a").await;
  render(&host, "/?q=a").await;
  assert_eq!(runs(&transport), 1);
  render(&host, "/?q=b").await;
  assert_eq!(runs(&transport), 2, "q=b is a call of its own");
  render(&host, "/?q=a&page=2").await;
  assert_eq!(runs(&transport), 2, "a key the function does not read changes nothing");
}

#[tokio::test]
async fn without_cache_a_cached_function_runs_on_every_call() {
  let (host, transport) = host(&plan(CALLS_RECENT, "\"socks\"", "(cache (ttl 5m) (scope shared))"), "");
  for _ in 0..3 {
    render(&host, "/").await;
  }
  assert_eq!(runs(&transport), 3);
}

fn signed_in(subject: &str) -> SessionCell {
  SessionCell::new(ValueMap::default(), Some(Identity::new(subject.to_owned(), ValueMap::default())))
}

#[tokio::test]
async fn under_cache_a_private_cached_function_serves_no_identified_call_and_a_subject_one_keeps_one_answer_per_subject() {
  let (private, transport) = host(&plan(CALLS_RECENT, "\"socks\"", "(cache (ttl 5m) (scope private))"), CACHE);
  for _ in 0..2 {
    private.render_to_string("/", RenderMode::Html, signed_in("ada")).await.unwrap();
  }
  assert_eq!(runs(&transport), 2, "an identified call neither reads nor writes a private entry");
  render(&private, "/").await;
  render(&private, "/").await;
  assert_eq!(runs(&transport), 3, "an anonymous one does");

  let (subject, transport) = host(&plan(CALLS_RECENT, "\"socks\"", "(cache (ttl 5m) (scope subject))"), CACHE);
  for who in ["ada", "ada", "bo", "bo", "ada"] {
    subject.render_to_string("/", RenderMode::Html, signed_in(who)).await.unwrap();
  }
  assert_eq!(runs(&transport), 2, "one answer per subject");
}

#[test]
fn a_cached_function_reading_the_session_is_refused_at_boot_naming_the_function_and_the_key() {
  let reads_session = "(fn (term) (concat term (session user)))";
  let dir = app(&plan(reads_session, "\"socks\"", "(cache (ttl 5m) (scope shared))"), CACHE);
  let refused = match Host::from(dir.join("fsr.common.toml")).unwrap().build() {
    Ok(_) => panic!("booted"),
    Err(e) => e.to_string(),
  };
  assert!(refused.contains(ID), "{refused}");
  assert!(refused.contains("the session key `user`"), "{refused}");
}

/// A `[cache]` ttl of 5 s, whose memos judge expiry to within 50 ms.
const SHORT_CACHE: &str = "\n[cache]\ncapacity = 100\nttl = \"5s\"\n";

const COUNTED: &str = "(fn (term) (call cat recent (term term)))";

/// A host whose `cat.recent` answers `v1`, `v2` and so on, one more on each call, every call after the first taking 150 ms.
fn counting_host(plan: &str) -> (Host, Arc<std::sync::atomic::AtomicUsize>) {
  let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
  let counter = count.clone();
  let transport = snapfire_fsr_service::LocalTransport::new().method("cat.recent", move |_| {
    let n = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    async move {
      if n > 1 {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
      }
      Ok(Value::seq(vec![Value::str(format!("v{n}"))]))
    }
  });
  let host = Host::from(app(plan, SHORT_CACHE).join("fsr.common.toml")).unwrap().services_over(Arc::new(transport)).build().unwrap_or_else(|e| panic!("{e}"));
  (host, count)
}

fn ran(count: &std::sync::atomic::AtomicUsize) -> usize {
  count.load(std::sync::atomic::Ordering::SeqCst)
}

/// Renders `/` until the page holds `text` or five seconds pass, answering the last render.
async fn until_renders(host: &Host, text: &str) -> String {
  let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
  loop {
    let page = render(host, "/").await;
    if page.contains(text) || std::time::Instant::now() >= deadline {
      return page;
    }
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
  }
}

#[tokio::test]
async fn under_cache_a_cached_function_past_its_ttl_inside_its_stale_window_answers_the_last_value_and_refreshes_behind_it() {
  let (host, count) = counting_host(&plan(COUNTED, "\"socks\"", "(cache (ttl 300ms) (stale 30s) (scope shared))"));
  assert!(render(&host, "/").await.contains("v1"));
  tokio::time::sleep(std::time::Duration::from_millis(500)).await;
  let started = std::time::Instant::now();
  let stale = render(&host, "/").await;
  assert!(stale.contains("v1") && !stale.contains("v2"), "the stale answer was served: {stale}");
  assert!(started.elapsed() < std::time::Duration::from_millis(150), "without waiting on the run behind it: {:?}", started.elapsed());
  let fresh = until_renders(&host, "v2").await;
  assert!(fresh.contains("v2"), "the refreshed answer replaced it: {fresh}");
  assert_eq!(ran(&count), 2, "one refresh ran, however many reads saw the stale answer");
  render(&host, "/").await;
  assert_eq!(ran(&count), 2, "and the refreshed answer is fresh");
}

#[tokio::test]
async fn under_cache_a_cached_function_past_its_ttl_and_its_stale_window_runs_before_it_answers() {
  let (host, count) = counting_host(&plan(COUNTED, "\"socks\"", "(cache (ttl 200ms) (stale 200ms) (scope shared))"));
  assert!(render(&host, "/").await.contains("v1"));
  tokio::time::sleep(std::time::Duration::from_millis(700)).await;
  let page = render(&host, "/").await;
  assert!(page.contains("v2"), "{page}");
  assert_eq!(ran(&count), 2);
}

#[test]
fn a_loader_kept_no_longer_than_a_cached_function_is_not_warmed_by_the_build() {
  let (host, _) = host(&plan(CALLS_RECENT, "\"hats\"", "(cache (ttl 5m) (scope shared))"), CACHE);
  let warmable = &host.report().app.warmable;
  assert!(!warmable.iter().any(|source| source == "index"), "a warmed load is kept for the life of the process, past the function's ttl: {warmable:?}");
}
