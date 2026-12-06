//! `taint(value, why)`: a value a body marks as server only never reaches the browser. A response that would carry it is refused with the reason.

use std::path::PathBuf;

use bytes::Bytes;
use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::{build, write, Options};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

const SECRET: &str = "sk_live_51HqT9v2eZvKYlo2C";

const PAGE: &str = "export default function Page({ shown }: { shown: string }) {\n  return <main><p>{shown}</p></main>;\n}\n";

fn loader(body: &str) -> String {
  format!("import {{ taint }} from \"@snapfire/fsr/host\";\n\nexport async function load() {{\n  const key = taint(\"{SECRET}\", \"the payments key\");\n  {body}\n}}\n")
}

fn project(tag: &str, files: &[(&str, &str)]) -> PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-taint-{}-{n}-{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  for (path, text) in files {
    let file = root.join("app").join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  root
}

fn boot(root: &std::path::Path) -> Host {
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  Host::from_config(Config::load(root).unwrap()).unwrap().build().unwrap_or_else(|e| panic!("boots: {e}"))
}

fn get(host: &Host, path: &str) -> (u16, String) {
  let req = http::Request::get(path).body(Bytes::new()).unwrap();
  tokio::runtime::Runtime::new().unwrap().block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(req).await;
    let status = response.status().as_u16();
    let bytes = response.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, String::from_utf8_lossy(&bytes).into_owned())
  })
}

fn page_with(tag: &str, body: &str) -> (PathBuf, Host) {
  let root = project(tag, &[("routes/page.tsx", PAGE), ("routes/page.loader.ts", &loader(body))]);
  let host = boot(&root);
  (root, host)
}

fn refused(status: u16, body: &str) {
  assert_eq!(status, 500, "{body}");
  assert!(body.contains("the payments key"), "the refusal names the reason: {body}");
  assert!(!body.contains(SECRET), "the refusal does not carry the value: {body}");
}

#[test]
fn a_page_that_shows_a_tainted_value_is_refused_with_the_reason() {
  let (root, host) = page_with("shown", "return { shown: key };");
  let (status, body) = get(&host, "/");
  refused(status, &body);
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_page_that_leaves_a_tainted_value_out_is_served() {
  let (root, host) = page_with("left", "return { shown: key.length > 0 ? \"a key is held\" : \"none\" };");
  let (status, body) = get(&host, "/");
  assert_eq!(status, 200, "{body}");
  assert!(body.contains("a key is held"), "{body}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_tainted_value_inside_a_longer_string_is_refused() {
  let (root, host) = page_with("inside", "return { shown: `Bearer ${key}` };");
  let (status, body) = get(&host, "/");
  refused(status, &body);
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_page_payload_carrying_a_tainted_value_is_refused() {
  let (root, host) = page_with("payload", "return { shown: key };");
  let (status, body) = get(&host, "/?__payload");
  refused(status, &body);
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_route_handler_answering_a_tainted_value_is_refused() {
  let handler = format!("import {{ taint }} from \"@snapfire/fsr/host\";\n\nexport async function GET() {{\n  const key = taint(\"{SECRET}\", \"the payments key\");\n  return {{ key }};\n}}\n");
  let root = project("handler", &[("routes/api/key/route.ts", &handler)]);
  let host = boot(&root);
  let (status, body) = get(&host, "/api/key");
  refused(status, &body);
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_tainted_object_marks_its_long_strings_and_leaves_the_short_ones() {
  let marked = format!("import {{ taint }} from \"@snapfire/fsr/host\";\n\nexport async function load({{ params }}: {{ params: {{ part: string }} }}) {{\n  const account = taint({{ id: \"a1\", token: \"{SECRET}\" }}, \"the payments key\");\n  return {{ shown: params.part === \"token\" ? account.token : account.id }};\n}}\n");
  let root = project("object", &[("routes/[part]/page.tsx", PAGE), ("routes/[part]/page.loader.ts", &marked)]);
  let host = boot(&root);
  let (status, body) = get(&host, "/id");
  assert_eq!(status, 200, "a string shorter than eight characters is not marked: {body}");
  let (status, body) = get(&host, "/token");
  refused(status, &body);
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn taint_refuses_a_string_shorter_than_eight_characters() {
  let short = "import { taint } from \"@snapfire/fsr/host\";\n\nexport async function load() {\n  taint(\"short\", \"a word\");\n  return { shown: \"never\" };\n}\n";
  let root = project("short", &[("routes/page.tsx", PAGE), ("routes/page.loader.ts", short)]);
  let host = boot(&root);
  let (status, body) = get(&host, "/");
  assert_eq!(status, 500, "{body}");
  assert!(body.contains("8 characters"), "the refusal names the rule: {body}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_page_whose_loader_marks_a_value_is_never_prerendered() {
  let root = project("prerender", &[("routes/page.tsx", PAGE), ("routes/page.loader.ts", &loader("return { shown: key };"))]);
  let config = root.join("config/app.toml");
  let text = std::fs::read_to_string(&config).unwrap().replacen("[server]\n", "[server]\nprerender = \"dist/prerender\"\n", 1);
  std::fs::write(&config, text).unwrap();
  let host = boot(&root);
  let prerendered: Vec<String> = host.prerenderable().into_iter().chain(host.prerenderable_anonymous()).collect();
  assert!(!prerendered.iter().any(|pattern| pattern == "/"), "a loader that marks a value runs on every request, so the mark is made each time: {prerendered:?}");
  let (status, body) = get(&host, "/");
  refused(status, &body);
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_component_that_calls_taint_is_refused_by_the_build() {
  let page = format!("import {{ taint }} from \"@snapfire/fsr/host\";\n\nexport default function Page() {{\n  const key = taint(\"{SECRET}\", \"the payments key\");\n  return <main>{{key.length}}</main>;\n}}\n");
  let root = project("component", &[("routes/page.tsx", &page)]);
  let app = root.join("app");
  let refused = build(&app, &Options::beside(&app)).err().expect("the build refuses the page").to_string();
  assert!(refused.contains("`taint`"), "{refused}");
  std::fs::remove_dir_all(&root).unwrap();
}

const BILLING_OPENAPI: &str = r##"{
  "openapi": "3.1.0",
  "info": { "title": "billing", "version": "1" },
  "paths": {
    "/account": { "get": { "operationId": "getAccount", "responses": { "200": { "description": "the account", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Account" } } } } } } }
  },
  "components": { "schemas": {
    "Account": { "type": "object", "required": ["plan", "key"], "properties": {
      "plan": { "type": "string" },
      "key": { "type": "string", "x-sf-server-only": true }
    } }
  } }
}"##;

fn billing(tag: &str, shown: &str) -> (PathBuf, Host) {
  let mock = format!("{{ \"getAccount\": {{ \"plan\": \"professional\", \"key\": \"{SECRET}\" }} }}");
  let loader = format!("import type {{ Ctx }} from \"@snapfire/fsr/host\";\n\nexport async function load({{ services }}: Ctx) {{\n  const account = await services.billing.getAccount({{}});\n  return {{ shown: {shown} }};\n}}\n");
  let root = project(tag, &[("routes/page.tsx", PAGE), ("routes/page.loader.ts", &loader), ("clients/billing.openapi.json", BILLING_OPENAPI), ("clients/billing.mock.json", &mock)]);
  let config = root.join("config/app.toml");
  let text = std::fs::read_to_string(&config).unwrap() + "\n[clients.billing]\ntransport = \"mock\"\n";
  std::fs::write(&config, text).unwrap();
  let host = boot(&root);
  (root, host)
}

#[test]
fn a_page_that_shows_a_field_its_contract_marks_server_only_is_refused() {
  let (root, host) = billing("contract", "account.key");
  let (status, body) = get(&host, "/");
  assert_eq!(status, 500, "{body}");
  assert!(body.contains("`Account.key`") && !body.contains(SECRET), "the refusal names the field and not the value: {body}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_page_that_shows_the_other_fields_of_a_marked_answer_is_served() {
  let (root, host) = billing("contract-plan", "account.plan");
  let (status, body) = get(&host, "/");
  assert_eq!(status, 200, "{body}");
  assert!(body.contains("professional"), "{body}");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_loader_whose_answer_can_hold_a_server_only_field_is_never_prerendered_or_warmed() {
  let (root, _) = billing("contract-prerender", "account.key");
  let config = root.join("config/app.toml");
  let text = std::fs::read_to_string(&config).unwrap().replacen("[server]\n", "[server]\nprerender = \"dist/prerender\"\n", 1);
  std::fs::write(&config, text).unwrap();
  let host = boot(&root);
  let prerendered: Vec<String> = host.prerenderable().into_iter().chain(host.prerenderable_anonymous()).collect();
  assert!(!prerendered.iter().any(|pattern| pattern == "/"), "the call runs on every request, so what it answers is marked each time: {prerendered:?}");
  let dir = root.join("app/dist/prerender");
  let written = tokio::runtime::Runtime::new().unwrap().block_on(host.prerender(&dir)).unwrap();
  assert!(written.iter().all(|(served, _)| served != "/"), "{written:?}");
  for (_, file) in &written {
    let text = std::fs::read(file).unwrap();
    assert!(!String::from_utf8_lossy(&text).contains(SECRET), "{} holds the value", file.display());
  }
  let (status, body) = get(&host, "/");
  assert_eq!(status, 500, "{body}");
  std::fs::remove_dir_all(&root).unwrap();
}
