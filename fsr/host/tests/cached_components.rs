//! A page marked `cached(Page, policy)` under `[cache]`: its render memo entry lives for the policy's `ttl`, folds the generations of its tags and follows its scope. The page renders the clock, so a second render shows as a new time.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_host::{Host, RenderMode};
use snapfire_fsr_runtime::{Identity, SessionCell};
use snapfire_fsr_service::MockTransport;

const PAGE: &str = "routes/index/page.tsx#default";

fn plan(render: &str, cache: Option<&str>) -> String {
  let row = cache.map(|cache| format!("(cached-component {PAGE} {cache})")).unwrap_or_default();
  format!(
    r#"(plan 8)
(route / (node 0 {PAGE} (source index) (cache-key {PAGE})))
(source index lowered (module routes/page.loader.ts) (body (ret (obj (title "hats")))))
(action index.pay lowered (module routes/actions.ts) (body (ret (call ledger pay))))
(component {PAGE} (owner react) (render {render}))
{row}
"#
  )
}

const CLOCK: &str = "(el p () {(now)})";
const CONTRACT: &str = r#"{ "services": {
  "ledger": { "methods": { "pay": { "params": [], "returns": "str", "writes": ["catalog"] } } } } }"#;
/// A `[cache]` ttl of 5 s, whose memos judge expiry to within 50 ms.
const CACHE: &str = "\n[cache]\ncapacity = 100\nttl = \"5s\"\n";

fn app(plan: &str) -> PathBuf {
  static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cached-components-{}-{nanos}-{n}", std::process::id()));
  std::fs::create_dir_all(dir.join("generated/contracts")).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  std::fs::write(dir.join("generated/plan.sexp"), plan).unwrap();
  std::fs::write(dir.join("generated/contracts/app.json"), CONTRACT).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"app-key\"\n{CACHE}")).unwrap();
  dir
}

fn host(plan: &str) -> Host {
  let transport = Arc::new(MockTransport::new().returns("ledger.pay", Value::str("paid")));
  Host::from(app(plan).join("fsr.common.toml")).unwrap().services_over(transport).build().unwrap_or_else(|e| panic!("{e}"))
}

/// The time the page rendered, read off its `<p>`.
async fn rendered_at(host: &Host, session: SessionCell) -> String {
  let page = host.render_to_string("/", RenderMode::Html, session).await.unwrap_or_else(|e| panic!("{e}"));
  let start = page.find("<p>").unwrap_or_else(|| panic!("{page}")) + 3;
  let end = start + page[start..].find("</p>").unwrap();
  page[start..end].to_owned()
}

async fn at(host: &Host) -> String {
  tokio::time::sleep(Duration::from_millis(5)).await;
  rendered_at(host, SessionCell::default()).await
}

fn signed_in(subject: &str) -> SessionCell {
  SessionCell::new(ValueMap::default(), Some(Identity::new(subject.to_owned(), ValueMap::default())))
}

#[tokio::test]
async fn under_cache_a_cached_page_renders_once_across_two_requests_and_again_after_its_ttl() {
  let host = host(&plan(CLOCK, Some("(cache (ttl 300ms) (scope shared))")));
  let first = at(&host).await;
  assert_eq!(at(&host).await, first, "the second request was answered by the render memo");
  tokio::time::sleep(Duration::from_millis(500)).await;
  let after = at(&host).await;
  assert_ne!(after, first, "past its ttl the page rendered again");
  assert_eq!(at(&host).await, after, "and that render is kept");
}

#[tokio::test]
async fn under_cache_a_cached_page_renders_again_after_an_action_writes_its_tag() {
  let host = host(&plan(CLOCK, Some("(cache (ttl 1h) (scope shared) (tags \"catalog\"))")));
  let first = at(&host).await;
  assert_eq!(at(&host).await, first);
  host.call_action("index.pay", SessionCell::default(), Value::Null).await.unwrap();
  let written = at(&host).await;
  assert_ne!(written, first, "the write moved catalog, so the page rendered again");
  assert_eq!(at(&host).await, written, "and its new render is kept");
  host.invalidate_tags(["catalog"]);
  assert_ne!(at(&host).await, written, "an explicit invalidation moves the same generation");
}

#[tokio::test]
async fn under_cache_a_page_without_cached_is_kept_as_before_past_a_short_wait_and_a_tag_write() {
  let host = host(&plan(CLOCK, None));
  let first = at(&host).await;
  tokio::time::sleep(Duration::from_millis(500)).await;
  assert_eq!(at(&host).await, first, "kept for the [cache] ttl");
  host.call_action("index.pay", SessionCell::default(), Value::Null).await.unwrap();
  assert_eq!(at(&host).await, first, "a tag it does not name changes nothing");
}

#[tokio::test]
async fn under_cache_a_private_cached_page_keeps_no_render_for_a_signed_in_visitor_and_a_subject_one_keeps_one_per_subject() {
  let private = host(&plan(CLOCK, Some("(cache (ttl 1h) (scope private))")));
  let ada = rendered_at(&private, signed_in("ada")).await;
  tokio::time::sleep(Duration::from_millis(5)).await;
  assert_ne!(rendered_at(&private, signed_in("ada")).await, ada, "a signed-in request renders every time");
  let anonymous = at(&private).await;
  assert_eq!(at(&private).await, anonymous, "an anonymous one is kept");

  let subject = host(&plan(CLOCK, Some("(cache (ttl 1h) (scope subject))")));
  let ada = rendered_at(&subject, signed_in("ada")).await;
  tokio::time::sleep(Duration::from_millis(5)).await;
  let bo = rendered_at(&subject, signed_in("bo")).await;
  assert_ne!(bo, ada, "each subject has a render of its own");
  tokio::time::sleep(Duration::from_millis(5)).await;
  assert_eq!(rendered_at(&subject, signed_in("ada")).await, ada);
  assert_eq!(rendered_at(&subject, signed_in("bo")).await, bo);
}

#[tokio::test]
async fn under_cache_a_cached_page_past_its_ttl_inside_its_stale_window_is_served_and_rendered_again_behind_it() {
  let host = host(&plan(CLOCK, Some("(cache (ttl 300ms) (stale 30s) (scope shared))")));
  let first = at(&host).await;
  tokio::time::sleep(Duration::from_millis(500)).await;
  assert_eq!(at(&host).await, first, "the stale render was served");
  let deadline = std::time::Instant::now() + Duration::from_secs(5);
  let mut next = at(&host).await;
  while next == first && std::time::Instant::now() < deadline {
    tokio::time::sleep(Duration::from_millis(20)).await;
    next = at(&host).await;
  }
  assert_ne!(next, first, "the render behind it replaced it");
  assert_eq!(at(&host).await, next, "and is served fresh");
}

#[tokio::test]
async fn under_cache_a_cached_page_past_its_ttl_and_its_stale_window_renders_before_it_answers() {
  let host = host(&plan(CLOCK, Some("(cache (ttl 200ms) (stale 200ms) (scope shared))")));
  let first = at(&host).await;
  tokio::time::sleep(Duration::from_millis(700)).await;
  assert_ne!(at(&host).await, first);
}

#[test]
fn a_shared_cached_page_reading_the_identity_is_refused_at_boot_naming_the_page_and_the_read() {
  let dir = app(&plan("(el p () {(. $props identity)})", Some("(cache (ttl 5m) (scope shared))")));
  let refused = match Host::from(dir.join("fsr.common.toml")).unwrap().build() {
    Ok(_) => panic!("booted"),
    Err(e) => e.to_string(),
  };
  assert!(refused.contains(PAGE), "{refused}");
  assert!(refused.contains("the `identity` prop"), "{refused}");
}

#[test]
fn a_shared_cached_page_whose_loader_reads_the_session_is_refused_at_boot_naming_the_loader_and_the_key() {
  let plan = plan(CLOCK, Some("(cache (ttl 5m) (scope shared))")).replace("(ret (obj (title \"hats\")))", "(ret (obj (title (session user))))");
  let refused = match Host::from(app(&plan).join("fsr.common.toml")).unwrap().build() {
    Ok(_) => panic!("booted"),
    Err(e) => e.to_string(),
  };
  assert!(refused.contains("the session key `user` in the loader `index`"), "{refused}");
}

const ROUTES: &str = r#"(plan 8)
(route /warm (node 0 routes/warm/page.tsx#default (source warm) (cache-key routes/warm/page.tsx#default)))
(route /kept (node 0 routes/kept/page.tsx#default (source kept) (cache-key routes/kept/page.tsx#default)))
(route /mine (node 0 routes/mine/page.tsx#default (source mine) (cache-key routes/mine/page.tsx#default)))
(route /plain (node 0 routes/plain/page.tsx#default (source plain) (cache-key routes/plain/page.tsx#default)))
(source warm lowered (module routes/warm/page.loader.ts) (body (ret (obj (title "hats")))))
(source kept lowered (module routes/kept/page.loader.ts) (body (ret (obj (title "hats")))))
(source mine lowered (module routes/mine/page.loader.ts) (body (ret (obj (title "hats")))))
(source plain lowered (module routes/plain/page.loader.ts) (body (ret (obj (title "hats")))))
(component routes/warm/page.tsx#default (owner react) (render (el p () {(now)})))
(component routes/kept/page.tsx#default (owner react) (render (el p () {(now)})))
(component routes/mine/page.tsx#default (owner react) (render (el p () {(now)})))
(component routes/plain/page.tsx#default (owner react) (render (el p () {(now)})))
(cached-component routes/warm/page.tsx#default (cache (ttl 1h) (stale 1h) (scope shared) (tags "catalog")))
(cached-component routes/kept/page.tsx#default (cache (ttl 1h) (scope shared)))
(cached-component routes/mine/page.tsx#default (cache (ttl 1h) (scope subject)))
"#;

#[test]
fn the_build_renders_a_shared_cached_page_with_a_stale_window_and_leaves_every_other_cached_page_out() {
  let host = host(ROUTES);
  let report = host.report();
  assert_eq!(report.app.renderable, vec![("/warm".to_owned(), "routes/warm/page.tsx#default".to_owned())], "{report}");
  assert_eq!(report.app.prerenderable, vec!["/plain".to_owned()], "no cached page is written as a document: {report}");
  assert!(report.app.prerenderable_anonymous.is_empty(), "{report}");
}

/// `app` with `dev` off, so a boot reads the prerender directory.
fn production(plan: &str) -> PathBuf {
  let dir = app(plan);
  let config = dir.join("fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap().replacen("[server]\n", "[server]\ndev = false\n", 1);
  std::fs::write(&config, text).unwrap();
  dir
}

fn booted(dir: &std::path::Path, out: &std::path::Path) -> Host {
  let transport = Arc::new(MockTransport::new().returns("ledger.pay", Value::str("paid")));
  Host::from(dir.join("fsr.common.toml")).unwrap().services_over(transport).prerendered(out).build().unwrap_or_else(|e| panic!("{e}"))
}

async fn stamp_of(host: &Host, path: &str) -> String {
  tokio::time::sleep(Duration::from_millis(5)).await;
  let page = host.render_to_string(path, RenderMode::Html, SessionCell::default()).await.unwrap_or_else(|e| panic!("{e}"));
  let start = page.find("<p>").unwrap_or_else(|| panic!("{page}")) + 3;
  let end = start + page[start..].find("</p>").unwrap();
  page[start..end].to_owned()
}

/// Prerenders `dir` into `out` and answers what the build wrote to its renders file.
async fn prerendered(dir: &std::path::Path, out: &std::path::Path) -> String {
  booted(dir, out).prerender(out).await.unwrap_or_else(|e| panic!("{e}"));
  std::fs::read_to_string(out.join(snapfire_fsr_host::RENDERS_FILE)).unwrap_or_else(|e| panic!("no renders file: {e}"))
}

fn scratch(name: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cached-components-{name}-{}-{nanos}", std::process::id()))
}

#[tokio::test]
async fn the_first_request_after_a_boot_is_answered_by_the_builds_render_served_stale_and_a_later_one_by_the_render_behind_it() {
  let out = scratch("warm");
  let dir = production(ROUTES);
  let renders = prerendered(&dir, &out).await;
  assert!(renders.contains("routes/warm/page.tsx#default|"), "{renders}");
  assert!(!renders.contains("routes/kept/page.tsx#default|"), "{renders}");

  let host = booted(&dir, &out);
  assert_eq!(host.report().rendered, 1, "{}", host.report());
  let first = stamp_of(&host, "/warm").await;
  assert!(renders.contains(&first), "the first request is the build's render: {first} not in {renders}");
  let deadline = std::time::Instant::now() + Duration::from_secs(5);
  let mut next = stamp_of(&host, "/warm").await;
  while next == first && std::time::Instant::now() < deadline {
    tokio::time::sleep(Duration::from_millis(20)).await;
    next = stamp_of(&host, "/warm").await;
  }
  assert_ne!(next, first, "the build's render was stale, so a render ran behind it and replaced it inside its hour of ttl");
  assert_eq!(stamp_of(&host, "/warm").await, next, "the render behind it is kept and served fresh");
  let _ = std::fs::remove_dir_all(&out);
}

#[tokio::test]
async fn a_tag_write_before_the_first_request_after_a_boot_renders_that_request_fresh() {
  let out = scratch("warm-tag");
  let dir = production(ROUTES);
  let renders = prerendered(&dir, &out).await;
  let host = booted(&dir, &out);
  host.invalidate_tags(["catalog"]);
  let first = stamp_of(&host, "/warm").await;
  assert!(!renders.contains(&first), "the write moved catalog past the build's render: {first} in {renders}");
  assert_eq!(stamp_of(&host, "/warm").await, first, "and the fresh render is kept");
  let _ = std::fs::remove_dir_all(&out);
}
