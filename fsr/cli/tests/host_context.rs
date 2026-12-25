//! The host gives each kind of body the context its row in the table of kinds says it has, and `fsr test` gives it the same: one application whose bodies each read `params`, `query` and `path` is asked over HTTP and run by its own body test, against one expectation.

use std::path::{Path, PathBuf};

use bytes::Bytes;
use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::{build, test, write, Options};
use snapfire_fsr_core::context::{BodyKind, ContextField};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

const SEEN: &str = "3|sold|/probe/3";

const PAGE: &str = "export default function Page({ seen }: { seen: string }) {\n  return <main><p id=\"loader\">loader {seen}</p></main>;\n}\n";

const LOADER: &str = "export async function load({ params, query, path }) {\n  return { seen: `${params.id}|${query.tab}|${path}` };\n}\n\nexport const meta = ({ data, params, query, path }) => ({ title: `meta ${params.id}|${query.tab}|${path}`, description: data.seen });\n\nexport const store = ({ data, params, query, path }) => ({ \"probe/store\": `store ${params.id}|${query.tab}|${path}`, \"probe/data\": data.seen });\n\nexport const defaults = ({ data, params, query, path }) => ({ \"probe/defaults\": `defaults ${params.id}|${query.tab}|${path}`, \"probe/first\": data.seen });\n";

const ROUTE: &str = "export async function GET({ params, query, path }) {\n  return { seen: `${params.id}|${query.tab}|${path}` };\n}\n";

const MIDDLEWARE: &str = "export async function middleware({ request, query, path, next }) {\n  if (request.path === \"/mw\") {\n    return new Response(`middleware ${query.tab}|${path}`);\n  }\n  return next();\n}\n";

const TESTS: &str = "import { defaults, load, meta, store } from \"@routes/probe/[id]/page.loader\";\nimport { GET } from \"@routes/api/[id]/route\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"each body reads the request the context stands for\", async () => {\n  const c = ctx({ params: { id: \"3\" }, query: { tab: \"sold\" }, path: \"/probe/3\" });\n  const data = await load(c);\n  expect(data.seen).toEqual(\"3|sold|/probe/3\");\n  const head = meta({ ...c, data });\n  expect(head.title).toEqual(\"meta 3|sold|/probe/3\");\n  const seeded = store({ ...c, data });\n  expect(seeded[\"probe/store\"]).toEqual(\"store 3|sold|/probe/3\");\n  const first = defaults({ ...c, data });\n  expect(first[\"probe/defaults\"]).toEqual(\"defaults 3|sold|/probe/3\");\n  const answered = await GET(c);\n  expect(answered.seen).toEqual(\"3|sold|/probe/3\");\n});\n";

fn project(tag: &str, files: &[(&str, &str)]) -> PathBuf {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-host-context-{tag}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  for (path, text) in files {
    let file = root.join("app").join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  root
}

fn boot(root: &Path) -> Host {
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  Host::from_config(Config::load(root).unwrap()).unwrap().build().unwrap_or_else(|e| panic!("boots: {e}"))
}

fn get(host: &Host, path: &str) -> String {
  tokio::runtime::Runtime::new().unwrap().block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(http::Request::get(path).body(Bytes::new()).unwrap()).await;
    String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap()
  })
}

/// What the host answers for a body of `kind` that reads `params`, `query` and `path`, as the page, the handler or the middleware of the application shows it. `None` for a kind no request reaches with a route: a `paths` and a card image list run at build time and an action is called by its id.
fn shown(kind: BodyKind, host: &Host) -> Option<(String, String)> {
  let page = || get(host, "/probe/3?tab=sold");
  Some(match kind {
    BodyKind::Loader => (page(), format!("loader {SEEN}")),
    BodyKind::Meta => (page(), format!("<title>meta {SEEN}")),
    BodyKind::Store => (page(), format!("store {SEEN}")),
    BodyKind::Defaults => (page(), format!("defaults {SEEN}")),
    BodyKind::Handler => (get(host, "/api/3?tab=sold"), "3|sold|/api/3".to_owned()),
    BodyKind::Middleware => (get(host, "/mw?tab=sold"), "middleware sold|/mw".to_owned()),
    BodyKind::Theme | BodyKind::Paths | BodyKind::Images | BodyKind::Action => return None,
  })
}

#[test]
fn the_host_and_a_body_test_give_each_kind_the_request_its_row_says_it_has() {
  let root = project("kinds", &[("routes/probe/[id]/page.tsx", PAGE), ("routes/probe/[id]/page.loader.ts", LOADER), ("routes/api/[id]/route.ts", ROUTE), ("middleware.ts", MIDDLEWARE), ("tests/probe.test.ts", TESTS)]);
  let host = boot(&root);
  for kind in BodyKind::ALL {
    let Some((answer, expected)) = shown(*kind, &host) else { continue };
    assert!(kind.has(ContextField::Query) && kind.has(ContextField::Path), "{}", kind.label());
    assert!(answer.contains(&expected), "{} over HTTP, wanted `{expected}`:\n{answer}", kind.label());
  }
  let app = root.join("app");
  let summary = test::run(&app, &Options::beside(&app), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(&root).unwrap();
}

const THEME: &str = "export function theme({ theme, params, query }) {\n  return { name: theme.name, scheme: params.id === \"3\" && query.tab === \"sold\" ? \"dark\" : \"light\" };\n}\n";

/// DEFECTS 1.337.
#[test]
fn a_theme_reads_the_params_of_the_route_the_document_is_for() {
  assert!(BodyKind::Theme.has(ContextField::Params));
  let root = project("theme", &[("routes/probe/[id]/page.tsx", PAGE), ("routes/probe/[id]/page.loader.ts", LOADER), ("theme.ts", THEME)]);
  let host = boot(&root);
  let document = get(&host, "/probe/3?tab=sold");
  assert!(document.contains("data-sf-scheme=\"dark\""), "{}", &document[..document.len().min(600)]);
  std::fs::remove_dir_all(&root).unwrap();
}

const LINE: &str = "export async function middleware({ request, next }) {\n  if (request.path === \"/line\") {\n    return Response.redirect(`/seen/${request.method}/${request.search}/${request.payload}/${request.site}/${Object.keys(request.headers).length}`, 307);\n  }\n  if (request.path === \"/fwd\") return next({ ...request, path: \"/probe/3\" });\n  if (request.path === \"/probe/3\") return next(request);\n  return next();\n}\n";

const LINE_TESTS: &str = "import { middleware } from \"../middleware\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"a request that sets its method and path is the whole line\", async () => {\n  const c = ctx({ request: { method: \"GET\", path: \"/line\", search: \"?tab=sold\" } });\n  await middleware(c);\n  expect(c.trace.redirect).toEqual(\"/seen/GET/?tab=sold/false/null/0\");\n});\n\ntest(\"the request handed back to next keeps its query\", async () => {\n  const c = ctx({ request: { method: \"GET\", path: \"/fwd\", search: \"?tab=sold\" } });\n  await middleware(c);\n  const same = ctx({ request: { method: \"GET\", path: \"/probe/3\", search: \"?tab=sold\" } });\n  await middleware(same);\n  expect(c.trace.next).toEqual([\"/probe/3?tab=sold\"]);\n  expect(same.trace.next).toEqual([\"/probe/3?tab=sold\"]);\n});\n";

fn location(host: &Host, path: &str) -> String {
  tokio::runtime::Runtime::new().unwrap().block_on(async {
    let response = host.handle(http::Request::get(path).body(Bytes::new()).unwrap()).await;
    response.headers().get(http::header::LOCATION).map(|v| v.to_str().unwrap().to_owned()).unwrap_or_else(|| format!("no location, {}", response.status()))
  })
}

/// DEFECTS 1.345.
#[test]
fn a_middleware_reads_one_request_line_from_the_host_and_from_a_body_test_and_next_keeps_its_query() {
  let root = project("line", &[("routes/probe/[id]/page.tsx", PAGE), ("routes/probe/[id]/page.loader.ts", LOADER), ("middleware.ts", LINE), ("tests/line.test.ts", LINE_TESTS)]);
  let host = boot(&root);
  assert_eq!(location(&host, "/line?tab=sold"), "/seen/GET/?tab=sold/false/null/0");
  for path in ["/fwd?tab=sold", "/probe/3?tab=sold"] {
    let page = get(&host, path);
    assert!(page.contains(&format!("loader {SEEN}")), "{path}:\n{}", &page[..page.len().min(600)]);
  }
  let app = root.join("app");
  let summary = test::run(&app, &Options::beside(&app), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (2, 0), "{summary}");
  std::fs::remove_dir_all(&root).unwrap();
}

const HEAD_LOADER: &str = "export async function load() {\n  return { seen: \"x\" };\n}\n\nexport const meta = () => ({ title: \"head\", head: [{ tag: \"link\", rel: \"icon\", href: \"/i.png\", sizes: 32, crossorigin: true, disabled: false }, { tag: \"meta\", name: \"note\", content: \"\" }] });\n";

/// DEFECTS 1.358.
#[test]
fn a_head_attribute_takes_a_number_as_text_and_a_boolean_as_present_or_absent() {
  let root = project("head", &[("routes/probe/[id]/page.tsx", PAGE), ("routes/probe/[id]/page.loader.ts", HEAD_LOADER)]);
  let host = boot(&root);
  let document = get(&host, "/probe/3");
  assert!(document.contains("<link rel=\"icon\" href=\"/i.png\" sizes=\"32\" crossorigin>"), "{}", &document[..document.len().min(1500)]);
  assert!(document.contains("<meta name=\"note\" content>"), "{}", &document[..document.len().min(1500)]);
  std::fs::remove_dir_all(&root).unwrap();
}

const SEPIA: &str = "export function theme({ theme, query }) {\n  return { name: theme.name, scheme: query.tab === \"sold\" ? \"sepia\" : \"dark\" };\n}\n";

/// DEFECTS 1.359.
#[test]
fn a_theme_that_answers_a_scheme_other_than_light_or_dark_fails_the_render() {
  let root = project("scheme", &[("routes/probe/[id]/page.tsx", PAGE), ("routes/probe/[id]/page.loader.ts", LOADER), ("theme.ts", SEPIA)]);
  let host = boot(&root);
  let dark = get(&host, "/probe/3?tab=open");
  assert!(dark.contains("data-sf-scheme=\"dark\""), "{}", &dark[..dark.len().min(600)]);
  let refused = get(&host, "/probe/3?tab=sold");
  assert!(refused.contains("`sepia`") && refused.contains("`light`") && refused.contains("`dark`"), "{}", &refused[..refused.len().min(600)]);
  assert!(!refused.contains("data-sf-scheme"), "{}", &refused[..refused.len().min(600)]);
  std::fs::remove_dir_all(&root).unwrap();
}
