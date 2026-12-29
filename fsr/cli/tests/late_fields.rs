//! A loader field the loader does not wait for: the part of the page that reads it under `<Suspense>` arrives after the rest.

use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc;

use bytes::Bytes;
use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::{build, write, Options};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

/// Answers `/name` at once and `/policy` only after `release` is sent to; the address.
fn backend() -> (String, mpsc::Sender<()>) {
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  let (release, held) = mpsc::channel::<()>();
  std::thread::spawn(move || {
    for stream in listener.incoming() {
      let Ok(stream) = stream else { return };
      let mut reader = BufReader::new(stream);
      let mut first = String::new();
      let _ = reader.read_line(&mut first);
      loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
          break;
        }
      }
      let body = if first.contains("/policy") {
        let _ = held.recv_timeout(std::time::Duration::from_secs(20));
        r#"{"text":"thirty days"}"#
      } else if first.contains("/broken") {
        "no policy here"
      } else {
        r#"{"name":"shop"}"#
      };
      let mut stream = reader.into_inner();
      let _ = write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
    }
  });
  (base, release)
}

const PAGE: &str = r#"import { Suspense, use } from "react";

interface Policy {
  text: string;
}

function PolicyLine({ policy }: { policy: Promise<Policy> }) {
  const held = use(policy);
  return <p className="policy">Returns within {held.text}</p>;
}

export default function Page({ name, policy }: { name: string; policy: Promise<Policy> }) {
  return (
    <main>
      <h1>{name}</h1>
      <Suspense fallback={<p className="waiting">Reading the policy</p>}>
        <PolicyLine policy={policy} />
      </Suspense>
    </main>
  );
}
"#;

fn loader(base: &str) -> String {
  format!(
    r#"async function read(path: string) {{
  const response = await fetch(`{base}${{path}}`);
  return await response.json();
}}

export async function load() {{
  const shop = await read("/name");
  const policy = read("/policy");
  return {{ name: shop.name, policy }};
}}
"#
  )
}

fn host(name: &str, base: &str) -> (Host, std::path::PathBuf) {
  host_with(name, base, &loader(base))
}

fn host_with(name: &str, base: &str, loader: &str) -> (Host, std::path::PathBuf) {
  host_of(name, base, PAGE, loader)
}

fn host_of(name: &str, base: &str, page: &str, loader: &str) -> (Host, std::path::PathBuf) {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-late-{name}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  std::fs::write(root.join("app/routes/page.tsx"), page).unwrap();
  std::fs::write(root.join("app/routes/page.loader.ts"), loader).unwrap();
  let config = root.join("config/fsr.common.toml");
  let mut text = std::fs::read_to_string(&config).unwrap();
  text.push_str(&format!("\n[fetch]\norigins = [\"{base}\"]\n"));
  std::fs::write(&config, text).unwrap();
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  (Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap(), root)
}

/// REQUESTS 11.140.
#[test]
fn a_field_the_loader_does_not_wait_for_arrives_after_the_rest_of_the_page() {
  let (base, release) = backend();
  let (host, root) = host("streams", &base);
  let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
  runtime.block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(http::Request::get("/").body(Bytes::new()).unwrap()).await;
    assert_eq!(response.status().as_u16(), 200);
    let mut body = response.into_body();
    let mut first = String::new();
    while !first.contains("</h1>") {
      let frame = tokio::time::timeout(std::time::Duration::from_secs(10), body.frame()).await.expect("the page starts before the policy answers").expect("a first part").unwrap();
      if let Ok(data) = frame.into_data() {
        first.push_str(&String::from_utf8_lossy(&data));
      }
    }
    assert!(first.contains("<h1>shop</h1>"), "the part that waits for nothing is sent: {first}");
    assert!(first.contains("Reading the policy"), "with the fallback where the late part goes: {first}");
    assert!(!first.contains("thirty days"), "{first}");
    release.send(()).unwrap();
    let rest = String::from_utf8_lossy(&body.collect().await.unwrap().to_bytes()).into_owned();
    assert!(rest.contains("Returns within thirty days"), "the late part is streamed in when its field is ready: {rest}");
  });
  std::fs::remove_dir_all(&root).unwrap();
}

/// REQUESTS 11.140.
#[test]
fn a_late_field_that_fails_shows_the_error_boundary_in_its_place_and_the_rest_of_the_page_stands() {
  let (base, _release) = backend();
  let (host, root) = host_with("fails", &base, &loader(&base).replace("read(\"/policy\")", "read(\"/broken\")"));
  let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
  runtime.block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(http::Request::get("/").body(Bytes::new()).unwrap()).await;
    assert_eq!(response.status().as_u16(), 200, "the page had answered before the field failed");
    let whole = String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned();
    assert!(whole.contains("<h1>shop</h1>"), "{whole}");
    assert!(whole.contains("That did not load"), "the route's error boundary takes the late part's place: {whole}");
    assert!(!whole.contains("Returns within"), "{whole}");
  });
  std::fs::remove_dir_all(&root).unwrap();
}

/// REQUESTS 11.140.
#[test]
fn a_migrated_component_that_awaited_under_suspense_arrives_after_the_rest_of_the_page() {
  let (base, release) = backend();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-late-migrated-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  let policy = format!("async function getPolicy() {{\n  const response = await fetch(\"{base}/policy\");\n  return await response.json();\n}}\n\nexport default async function Policy() {{\n  const policy = await getPolicy();\n  return <p className=\"policy\">Returns within {{policy.text}}</p>;\n}}\n");
  let files = [
    ("package.json", r#"{ "dependencies": { "next": "15", "react": "19" } }"#.to_owned()),
    ("app/layout.tsx", "export default function RootLayout({ children }) {\n  return (\n    <html lang=\"en\">\n      <body>{children}</body>\n    </html>\n  );\n}\n".to_owned()),
    ("app/page.tsx", "import { Suspense } from \"react\";\nimport Policy from \"../components/Policy\";\n\nexport default function Page() {\n  return (\n    <main>\n      <h1>shop</h1>\n      <Suspense fallback={<p className=\"waiting\">Reading the policy</p>}>\n        <Policy />\n      </Suspense>\n    </main>\n  );\n}\n".to_owned()),
    ("components/Policy.tsx", policy),
  ];
  for (name, text) in &files {
    let path = dir.join("next").join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  let root = dir.join("fsr");
  snapfire_fsr_cli::migrate::run(&dir.join("next"), &root, false, None).unwrap();
  let loader = std::fs::read_to_string(root.join("app/routes/page.loader.ts")).unwrap();
  assert!(loader.contains("const policyPolicy = getPolicy();"), "the loader does not wait for the policy: {loader}");
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
  let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
  runtime.block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(http::Request::get("/").body(Bytes::new()).unwrap()).await;
    assert_eq!(response.status().as_u16(), 200);
    let mut body = response.into_body();
    let mut first = String::new();
    while !first.contains("</h1>") {
      let frame = tokio::time::timeout(std::time::Duration::from_secs(10), body.frame()).await.expect("the page starts before the policy answers").expect("a first part").unwrap();
      if let Ok(data) = frame.into_data() {
        first.push_str(&String::from_utf8_lossy(&data));
      }
    }
    assert!(first.contains("Reading the policy") && !first.contains("thirty days"), "the fallback stands where the migrated component goes: {first}");
    release.send(()).unwrap();
    let rest = String::from_utf8_lossy(&body.collect().await.unwrap().to_bytes()).into_owned();
    assert!(rest.contains("Returns within thirty days"), "{rest}");
  });
  std::fs::remove_dir_all(&dir).unwrap();
}

const AWAITED: &str = r#"import { Suspense } from "react";
import { Await } from "@snapfire/fsr/client/react";

interface Policy {
  text: string;
}

export default function Page({ name, policy }: { name: string; policy: Promise<Policy> }) {
  return (
    <main>
      <h1>{name}</h1>
      <Suspense fallback={<p className="waiting">Reading the policy</p>}>
        <Await resolve={policy}>{(held) => <p className="policy">Returns within {held.text}</p>}</Await>
      </Suspense>
    </main>
  );
}
"#;

/// REQUESTS 11.140.
#[test]
fn a_field_read_through_await_arrives_after_the_rest_of_the_page() {
  let (base, release) = backend();
  let (host, root) = host_of("awaited", &base, AWAITED, &loader(&base));
  let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
  runtime.block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(http::Request::get("/").body(Bytes::new()).unwrap()).await;
    assert_eq!(response.status().as_u16(), 200);
    let mut body = response.into_body();
    let mut first = String::new();
    while !first.contains("</h1>") {
      let frame = tokio::time::timeout(std::time::Duration::from_secs(10), body.frame()).await.expect("the page starts before the policy answers").expect("a first part").unwrap();
      if let Ok(data) = frame.into_data() {
        first.push_str(&String::from_utf8_lossy(&data));
      }
    }
    assert!(first.contains("Reading the policy") && !first.contains("thirty days"), "{first}");
    release.send(()).unwrap();
    let rest = String::from_utf8_lossy(&body.collect().await.unwrap().to_bytes()).into_owned();
    assert!(rest.contains("Returns within thirty days"), "{rest}");
  });
  std::fs::remove_dir_all(&root).unwrap();
}

const SETTLED_LOADER: &str = "async function readPolicy() {\n  return { text: \"thirty days\" };\n}\n\nexport async function load() {\n  const policy = readPolicy();\n  return { name: \"shop\", policy };\n}\n";

const SETTLED_TEST: &str = "import { load } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"a late field is its value in a body test\", async () => {\n  const c = ctx({});\n  const data = await load(c);\n  expect(data.name).toEqual(\"shop\");\n  expect(data.policy).toEqual({ text: \"thirty days\" });\n});\n";

/// REQUESTS 11.140.
#[test]
fn a_body_test_reads_a_late_field_with_the_rest_of_what_the_loader_returns() {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-late-tested-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  for (path, text) in [("app/routes/page.tsx", PAGE), ("app/routes/page.loader.ts", SETTLED_LOADER), ("app/tests/late.test.ts", SETTLED_TEST)] {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  assert_eq!(built.report.late.len(), 1, "the policy line is a late part: {:?}", built.report.waits);
  write(&app, &built).unwrap();
  let summary = snapfire_fsr_cli::test::run(&app, &Options::beside(&app), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(&root).unwrap();
}

/// REQUESTS 11.140.
#[test]
fn a_prerendered_page_holds_its_late_part_and_shows_no_fallback() {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-late-prerendered-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  std::fs::write(root.join("app/routes/page.tsx"), PAGE).unwrap();
  std::fs::write(root.join("app/routes/page.loader.ts"), SETTLED_LOADER).unwrap();
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap().replacen("[server]\n", "[server]\nprerender = \"dist/prerender\"\n", 1);
  std::fs::write(&config, text).unwrap();
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
  let written = tokio::runtime::Runtime::new().unwrap().block_on(host.prerender(&root.join("app/dist/prerender"))).unwrap_or_else(|e| panic!("prerenders: {e}"));
  let (_, file) = written.iter().find(|(path, _)| path == "/").unwrap_or_else(|| panic!("the page is prerendered: {written:?}"));
  let page = std::fs::read_to_string(file).unwrap();
  assert!(page.contains("<h1>shop</h1>") && page.contains("Returns within thirty days"), "{page}");
  assert!(!page.contains("Reading the policy"), "a file written once has nothing to wait for: {page}");
  std::fs::remove_dir_all(&root).unwrap();
}

/// REQUESTS 11.140.
#[test]
fn a_svelte_pages_await_block_shows_its_pending_branch_until_the_field_arrives() {
  let page = "<script lang=\"ts\">\n  let { name, policy }: { name: string; policy: Promise<{ text: string }> } = $props();\n</script>\n\n<main>\n  <h1>{name}</h1>\n  {#await policy}\n    <p class=\"waiting\">Reading the policy</p>\n  {:then held}\n    <p class=\"policy\">Returns within {held.text}</p>\n  {/await}\n</main>\n";
  a_page_in_its_own_language_streams("svelte", page);
}

/// REQUESTS 11.144.
#[test]
fn a_vue_pages_suspense_shows_its_fallback_until_the_field_arrives() {
  let page = "<script setup lang=\"ts\">\ndefineProps<{ name: string; policy: { text: string } }>();\n</script>\n\n<template>\n  <main>\n    <h1>{{ name }}</h1>\n    <Suspense>\n      <p class=\"policy\">Returns within {{ policy.text }}</p>\n      <template #fallback><p class=\"waiting\">Reading the policy</p></template>\n    </Suspense>\n  </main>\n</template>\n";
  a_page_in_its_own_language_streams("vue", page);
}

/// A page written as a `.svelte` or a `.vue` file ships with the fallback of its late part and the part arrives when the backend answers. Nothing of the page is mounted by the browser.
fn a_page_in_its_own_language_streams(ext: &str, page: &str) {
  snapfire_fsr_test_internal::use_build_tools();
  let (base, release) = backend();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-late-{ext}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let app = root.join("app");
  std::fs::remove_dir_all(app.join("routes")).unwrap();
  std::fs::create_dir_all(app.join("routes")).unwrap();
  std::fs::write(app.join(format!("routes/page.{ext}")), page).unwrap();
  std::fs::write(app.join("routes/page.loader.ts"), loader(&base)).unwrap();
  let config = root.join("config/fsr.common.toml");
  let mut text = std::fs::read_to_string(&config).unwrap();
  text.push_str(&format!("\n[fetch]\norigins = [\"{base}\"]\n"));
  std::fs::write(&config, text).unwrap();
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let islands = built.files.iter().find(|(file, _)| file == "generated/islands.ts").map(|(_, text)| text.clone()).unwrap_or_default();
  assert!(!islands.contains(&format!(".{ext}")), "nothing of the page is mounted by the browser: {islands}");
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
  let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
  runtime.block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(http::Request::get("/").body(Bytes::new()).unwrap()).await;
    assert_eq!(response.status().as_u16(), 200);
    let mut body = response.into_body();
    let mut first = String::new();
    while !first.contains("</h1>") {
      let frame = tokio::time::timeout(std::time::Duration::from_secs(10), body.frame()).await.expect("the page starts before the policy answers").expect("a first part").unwrap();
      if let Ok(data) = frame.into_data() {
        first.push_str(&String::from_utf8_lossy(&data));
      }
    }
    assert!(first.contains("<h1>shop</h1>"), "the part that waits for nothing is sent: {first}");
    assert!(first.contains("Reading the policy"), "with the pending branch where the late part goes: {}", &first[first.find("<body").unwrap_or(0)..]);
    assert!(!first.contains("thirty days"), "{first}");
    release.send(()).unwrap();
    let rest = String::from_utf8_lossy(&body.collect().await.unwrap().to_bytes()).into_owned();
    assert!(rest.contains("Returns within thirty days"), "the then branch is streamed in when its field is ready: {rest}");
  });
  std::fs::remove_dir_all(&root).unwrap();
}

/// REQUESTS 11.140.
#[test]
fn a_promise_a_sveltekit_load_does_not_wait_for_still_streams_after_the_migration() {
  snapfire_fsr_test_internal::use_build_tools();
  let (base, release) = backend();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-late-kit-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  let server = format!("async function read(path) {{\n\tconst response = await fetch(`{base}${{path}}`);\n\treturn await response.json();\n}}\n\nexport async function load() {{\n\tconst shop = await read('/name');\n\treturn {{ name: shop.name, policy: read('/policy') }};\n}}\n");
  let page = "<script>\n\tlet { data } = $props();\n</script>\n\n<h1>{data.name}</h1>\n{#await data.policy}\n\t<p class=\"waiting\">Reading the policy</p>\n{:then held}\n\t<p class=\"policy\">Returns within {held.text}</p>\n{:catch error}\n\t<p>{error.message}</p>\n{/await}\n";
  for (name, text) in [("package.json", r#"{ "dependencies": { "@sveltejs/kit": "2", "svelte": "5" } }"#), ("src/routes/+page.server.js", server.as_str()), ("src/routes/+page.svelte", page)] {
    let path = dir.join("kit").join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  let root = dir.join("fsr");
  snapfire_fsr_cli::migrate::run(&dir.join("kit"), &root, false, None).unwrap();
  let loader = std::fs::read_to_string(root.join("app/routes/page.loader.ts")).unwrap();
  assert!(loader.contains("return { data: { name: shop.name, policy: read('/policy') } };"), "{loader}");
  let config = root.join("config/fsr.common.toml");
  let mut text = std::fs::read_to_string(&config).unwrap();
  text.push_str(&format!("\n[fetch]\norigins = [\"{base}\"]\n"));
  std::fs::write(&config, text).unwrap();
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
  let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
  runtime.block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(http::Request::get("/").body(Bytes::new()).unwrap()).await;
    assert_eq!(response.status().as_u16(), 200);
    let mut body = response.into_body();
    let mut first = String::new();
    while !first.contains("</h1>") {
      let frame = tokio::time::timeout(std::time::Duration::from_secs(10), body.frame()).await.expect("the page starts before the policy answers").expect("a first part").unwrap();
      if let Ok(data) = frame.into_data() {
        first.push_str(&String::from_utf8_lossy(&data));
      }
    }
    assert!(first.contains("<h1>shop</h1>") && first.contains("Reading the policy") && !first.contains("thirty days"), "the page ships with the pending branch: {}", &first[first.find("<body").unwrap_or(0)..]);
    release.send(()).unwrap();
    let rest = String::from_utf8_lossy(&body.collect().await.unwrap().to_bytes()).into_owned();
    assert!(rest.contains("Returns within thirty days"), "{rest}");
  });
  std::fs::remove_dir_all(&dir).unwrap();
}

/// REQUESTS 11.144.
#[test]
fn a_nuxt_lazy_fetch_still_shows_its_pending_element_first_after_the_migration() {
  snapfire_fsr_test_internal::use_build_tools();
  let (base, release) = backend();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-late-nuxt-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  let page = format!("<script setup>\nconst {{ data: policy, pending }} = useLazyFetch('{base}/policy')\n</script>\n\n<template>\n  <main>\n    <h1>shop</h1>\n    <p v-if=\"pending\" class=\"waiting\">Reading the policy</p>\n    <p v-else class=\"policy\">Returns within {{{{ policy.text }}}}</p>\n  </main>\n</template>\n");
  for (name, text) in [("package.json", r#"{ "dependencies": { "nuxt": "3", "vue": "3" } }"#), ("nuxt.config.ts", "export default defineNuxtConfig({})\n"), ("pages/index.vue", page.as_str())] {
    let path = dir.join("nuxt").join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  let root = dir.join("fsr");
  snapfire_fsr_cli::migrate::run(&dir.join("nuxt"), &root, false, None).unwrap();
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
  let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
  runtime.block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(http::Request::get("/").body(Bytes::new()).unwrap()).await;
    assert_eq!(response.status().as_u16(), 200);
    let mut body = response.into_body();
    let mut first = String::new();
    while !first.contains("</h1>") {
      let frame = tokio::time::timeout(std::time::Duration::from_secs(10), body.frame()).await.expect("the page starts before the policy answers").expect("a first part").unwrap();
      if let Ok(data) = frame.into_data() {
        first.push_str(&String::from_utf8_lossy(&data));
      }
    }
    assert!(first.contains("<h1>shop</h1>") && first.contains("Reading the policy") && !first.contains("thirty days"), "the page ships with its pending element: {}", &first[first.find("<body").unwrap_or(0)..]);
    release.send(()).unwrap();
    let rest = String::from_utf8_lossy(&body.collect().await.unwrap().to_bytes()).into_owned();
    assert!(rest.contains("Returns within thirty days"), "{rest}");
  });
  std::fs::remove_dir_all(&dir).unwrap();
}

/// DEFECTS 1.428.
#[test]
fn a_nuxt_fetch_moved_into_the_loader_builds_in_a_script_that_names_no_language() {
  snapfire_fsr_test_internal::use_build_tools();
  let (base, _release) = backend();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-nuxt-fetch-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  let page = format!("<script setup>\nconst {{ data: shop }} = await useFetch('{base}/name')\n</script>\n\n<template>\n  <h1>{{{{ shop.name }}}}</h1>\n</template>\n");
  for (name, text) in [("package.json", r#"{ "dependencies": { "nuxt": "3", "vue": "3" } }"#), ("nuxt.config.ts", "export default defineNuxtConfig({})\n"), ("pages/index.vue", page.as_str())] {
    let path = dir.join("nuxt").join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  let root = dir.join("fsr");
  snapfire_fsr_cli::migrate::run(&dir.join("nuxt"), &root, false, None).unwrap();
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
  let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
  let body = runtime.block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(http::Request::get("/").body(Bytes::new()).unwrap()).await;
    String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned()
  });
  assert!(body.contains("<h1>shop</h1>"), "{}", &body[body.find("<body").unwrap_or(0)..]);
  std::fs::remove_dir_all(&dir).unwrap();
}

/// DEFECTS 1.436.
#[test]
fn a_fetch_the_migration_leaves_in_a_loader_reaches_its_origin() {
  snapfire_fsr_test_internal::use_build_tools();
  let (base, release) = backend();
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-fetch-origin-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  let nuxt = |page: String| vec![("package.json".to_owned(), r#"{ "dependencies": { "nuxt": "3", "vue": "3" } }"#.to_owned()), ("nuxt.config.ts".to_owned(), "export default defineNuxtConfig({})\n".to_owned()), ("pages/index.vue".to_owned(), page)];
  let cases = [
    ("awaited", nuxt(format!("<script setup>\nconst {{ data: shop }} = await useFetch('{base}/name')\n</script>\n\n<template>\n  <h1>{{{{ shop.name }}}}</h1>\n</template>\n")), "<h1>shop</h1>"),
    ("lazy", nuxt(format!("<script setup>\nconst {{ data: policy, pending }} = useLazyFetch('{base}/policy')\n</script>\n\n<template>\n  <main>\n    <h1>shop</h1>\n    <p v-if=\"pending\" class=\"waiting\">Reading the policy</p>\n    <p v-else class=\"policy\">Returns within {{{{ policy.text }}}}</p>\n  </main>\n</template>\n")), "Returns within thirty days"),
    (
      "kit",
      vec![
        ("package.json".to_owned(), r#"{ "dependencies": { "@sveltejs/kit": "2", "svelte": "5" } }"#.to_owned()),
        ("src/routes/+page.server.js".to_owned(), format!("export async function load({{ fetch }}) {{\n\tconst response = await fetch('{base}/name');\n\tconst shop = await response.json();\n\treturn {{ name: shop.name }};\n}}\n")),
        ("src/routes/+page.svelte".to_owned(), "<script>\n\tlet { data } = $props();\n</script>\n\n<h1>{data.name}</h1>\n".to_owned()),
      ],
      "<h1>shop</h1>",
    ),
  ];
  for (tag, files, shown) in cases {
    for (name, text) in &files {
      let path = dir.join(tag).join("from").join(name);
      std::fs::create_dir_all(path.parent().unwrap()).unwrap();
      std::fs::write(path, text).unwrap();
    }
    let root = dir.join(tag).join("fsr");
    snapfire_fsr_cli::migrate::run(&dir.join(tag).join("from"), &root, false, None).unwrap();
    let config = std::fs::read_to_string(root.join("config/fsr.common.toml")).unwrap();
    assert_eq!(config.matches("[fetch]").count(), 1, "{tag}: {config}");
    assert!(config.contains(&format!("origins = [\"{base}\"]")), "{tag}: {config}");
    let app = root.join("app");
    let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("{tag} builds: {e}"));
    write(&app, &built).unwrap();
    let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
    release.send(()).unwrap();
    let body = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap().block_on(async {
      use http_body_util::BodyExt as _;
      let response = host.handle(http::Request::get("/").body(Bytes::new()).unwrap()).await;
      assert_eq!(response.status().as_u16(), 200, "{tag}");
      String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned()
    });
    assert!(body.contains(shown), "{tag}: {}", &body[body.find("<body").unwrap_or(0)..]);
  }
  std::fs::remove_dir_all(&dir).unwrap();
}
