//! Route files written as Svelte and Vue components: `page`, `layout`, `loading`, `error` and `not-found`.

use bytes::Bytes;
use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::{build, write, Built, Options};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;

const LOADER: &str = "export async function load() {\n  return { name: \"shelf\", items: [\"first\", \"second\"] };\n}\n";

const SVELTE: &[(&str, &str)] = &[
  ("routes/layout.svelte", "<script lang=\"ts\">\n  let { children } = $props();\n</script>\n\n<div class=\"frame\">{@render children()}</div>\n"),
  ("routes/page.svelte", "<script lang=\"ts\">\n  let { name, items }: { name: string; items: string[] } = $props();\n</script>\n\n<h1>{name}</h1>\n<ul>\n  {#each items as item}\n    <li>{item}</li>\n  {/each}\n</ul>\n"),
  ("routes/page.loader.ts", LOADER),
  ("routes/not-found.svelte", "<p class=\"lost\">Nothing is here</p>\n"),
  ("routes/error.svelte", "<p class=\"failed\">That did not load</p>\n"),
  ("routes/slow/page.svelte", "<p>slow page</p>\n"),
  ("routes/slow/loading.svelte", "<p>soon</p>\n"),
];

const VUE: &[(&str, &str)] = &[
  ("routes/layout.vue", "<template>\n  <div class=\"frame\"><slot /></div>\n</template>\n"),
  ("routes/page.vue", "<script setup lang=\"ts\">\ndefineProps<{ name: string; items: string[] }>();\n</script>\n\n<template>\n  <h1>{{ name }}</h1>\n  <ul>\n    <li v-for=\"item in items\" :key=\"item\">{{ item }}</li>\n  </ul>\n</template>\n"),
  ("routes/page.loader.ts", LOADER),
  ("routes/not-found.vue", "<template>\n  <p class=\"lost\">Nothing is here</p>\n</template>\n"),
  ("routes/error.vue", "<template>\n  <p class=\"failed\">That did not load</p>\n</template>\n"),
  ("routes/slow/page.vue", "<template>\n  <p>slow page</p>\n</template>\n"),
  ("routes/slow/loading.vue", "<template>\n  <p>soon</p>\n</template>\n"),
];

/// A scaffolded application whose routes are `files` and nothing else, built. No framework is vendored.
fn built(name: &str, files: &[(&str, &str)]) -> (std::path::PathBuf, Built) {
  snapfire_fsr_test_internal::use_build_tools();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-route-languages-{name}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let app = root.join("app");
  std::fs::remove_dir_all(app.join("routes")).unwrap();
  for (path, text) in files {
    let file = app.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  (root, built)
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

fn static_routes_render(name: &str, ext: &str, files: &[(&str, &str)]) {
  let (root, built) = built(name, files);
  let page = format!("routes/page.{ext}#default");
  let home = built.manifest.routes.iter().find(|route| route.pattern == "/").unwrap_or_else(|| panic!("a route for `/`: {}", built.report));
  let layout = &home.plan.children[0].node;
  assert_eq!(layout.module, format!("routes/layout.{ext}#default"), "the layout is the root's own file");
  assert_eq!(layout.children[0].node.module, page, "and the page under it");
  assert_eq!(layout.children[0].node.error.as_deref(), Some(format!("routes/error.{ext}#default").as_str()));
  let slow = built.manifest.routes.iter().find(|route| route.pattern == "/slow").unwrap();
  let slow = &slow.plan.children[0].node.children[0].node;
  assert_eq!((slow.deferred, slow.fallback.as_deref()), (true, Some(format!("routes/slow/loading.{ext}#default").as_str())), "a loading file defers its page");

  let islands = built.files.iter().find(|(file, _)| file == "generated/islands.ts").map(|(_, text)| text.clone()).unwrap_or_default();
  assert!(!islands.contains(&format!("page.{ext}")) && !islands.contains(&format!("layout.{ext}")), "a route file with nothing for the browser is registered nowhere: {islands}");
  assert!(!islands.contains("react"), "and brings no framework in: {islands}");

  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
  let (status, body) = get(&host, "/");
  assert_eq!(status, 200, "{body}");
  assert!(body.contains("class=\"frame\""), "the layout renders: {body}");
  assert!(body.contains("<h1>shelf</h1>") && body.contains("first") && body.contains("second"), "the page renders the loader's fields inside it: {body}");
  let (status, body) = get(&host, "/nowhere");
  assert_eq!(status, 404, "{body}");
  assert!(body.contains("Nothing is here"), "the not-found file answers a path no route has: {body}");
  std::fs::remove_dir_all(&root).unwrap();
}

/// REQUESTS 11.143.
#[test]
fn route_files_written_in_svelte_render_with_nothing_sent_to_the_browser() {
  static_routes_render("svelte", "svelte", SVELTE);
}

/// REQUESTS 11.143.
#[test]
fn route_files_written_in_vue_render_with_nothing_sent_to_the_browser() {
  static_routes_render("vue", "vue", VUE);
}

const COUNT_LOADER: &str = "export async function load() {\n  return { start: 3 };\n}\n";

const SVELTE_COUNTER: &str = "<script lang=\"ts\">\n  let { start }: { start: number } = $props();\n  let count = $state(start);\n</script>\n\n<h1>Counter</h1>\n<button onclick={() => (count += 1)}>{count}</button>\n";

const VUE_COUNTER: &str = "<script setup lang=\"ts\">\nimport { ref } from \"vue\";\nconst props = defineProps<{ start: number }>();\nconst count = ref(props.start);\n</script>\n\n<template>\n  <h1>Counter</h1>\n  <button @click=\"count += 1\">{{ count }}</button>\n</template>\n";

/// A scaffolded application with `files` as its routes and `framework` vendored the way `fsr use` records it.
fn built_with(name: &str, framework: &str, files: &[(&str, &str)]) -> Result<(std::path::PathBuf, Built), String> {
  snapfire_fsr_test_internal::use_build_tools();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-route-languages-{name}-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let app = root.join("app");
  std::fs::remove_dir_all(app.join("routes")).unwrap();
  for (path, text) in files {
    let file = app.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  match framework {
    "svelte" => {
      std::fs::write(app.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/svelte":"/s","svelte":"/s","svelte/":"/s/"}}"#).unwrap();
      std::fs::create_dir_all(app.join("vendor")).unwrap();
      std::fs::write(app.join("vendor/.fsr-vendor.json"), r#"{"packages":{"svelte":{"version":"5.57.2"}}}"#).unwrap();
    }
    "vue" => {
      std::fs::write(app.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/vue":"/v","vue":"/v"}}"#).unwrap();
      std::fs::create_dir_all(app.join("vendor")).unwrap();
      std::fs::write(app.join("vendor/.fsr-vendor.json"), r#"{"packages":{"vue":{"version":"3.5.44"}}}"#).unwrap();
    }
    _ => {}
  }
  let built = build(&app, &Options::beside(&app)).map_err(|e| e.to_string())?;
  write(&app, &built).unwrap();
  Ok((root, built))
}

fn a_page_with_state_mounts_whole(ext: &str, page: &str) {
  let file = format!("routes/page.{ext}");
  let files = [(file.as_str(), page), ("routes/page.loader.ts", COUNT_LOADER)];
  let refused = built_with(&format!("bare-{ext}"), "", &files).err().expect("a page the browser mounts needs its framework");
  assert!(refused.contains(&format!("`routes/page.{ext}#default` mounts through `@snapfire/fsr/client/{ext}`")) && refused.contains(&format!("fsr use <app dir> {ext}")), "{refused}");
  assert!(!refused.contains("react"), "and the direction names no other framework: {refused}");

  let (root, built) = built_with(&format!("counter-{ext}"), ext, &files).unwrap_or_else(|e| panic!("builds: {e}"));
  let islands = built.files.iter().find(|(file, _)| file == "generated/islands.ts").map(|(_, text)| text.clone()).unwrap_or_default();
  assert!(islands.contains(&format!("routes/page.{ext}")), "the page is registered for the browser to mount: {islands}");
  assert!(!islands.contains("react"), "{islands}");
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
  let (status, body) = get(&host, "/");
  assert_eq!(status, 200, "{body}");
  assert!(body.contains("<h1>Counter</h1>") && body.contains(">3<"), "the server renders the page with its first state: {body}");
  std::fs::remove_dir_all(&root).unwrap();
}

/// REQUESTS 11.143.
#[test]
fn a_svelte_page_with_state_is_mounted_whole_by_svelte() {
  a_page_with_state_mounts_whole("svelte", SVELTE_COUNTER);
}

/// REQUESTS 11.143.
#[test]
fn a_vue_page_with_state_is_mounted_whole_by_vue() {
  a_page_with_state_mounts_whole("vue", VUE_COUNTER);
}

/// DEFECTS 1.426.
#[test]
fn a_route_file_its_compiler_could_not_read_is_refused_with_the_compilers_reason() {
  for (name, file, text) in [("broken-vue", "routes/page.vue", "<template>\n  <div>\n</template>\n"), ("broken-svelte", "routes/page.svelte", "<div>\n  {#if open}\n</div>\n")] {
    let refused = built_with(name, "", &[(file, text)]).err().unwrap_or_else(|| panic!("{file} builds"));
    assert!(refused.contains(file), "{refused}");
    assert!(!refused.contains("Expected `>`") && !refused.contains("Unexpected token"), "it is not read as TypeScript: {refused}");
  }
}

/// DEFECTS 1.427.
#[test]
fn a_svelte_route_file_with_constants_and_nothing_for_the_browser_is_static() {
  let page = "<script>\n  const n = 3;\n  const { a } = { a: 1 };\n</script>\n\n<h1>{n} and {a}</h1>\n";
  let (root, built) = built_with("const-svelte", "", &[("routes/page.svelte", page)]).unwrap_or_else(|e| panic!("builds with no framework vendored: {e}"));
  let islands = built.files.iter().find(|(file, _)| file == "generated/islands.ts").map(|(_, text)| text.clone()).unwrap_or_default();
  assert!(!islands.contains("routes/page.svelte"), "the page is not registered for the browser: {islands}");
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
  let (status, body) = get(&host, "/");
  assert_eq!(status, 200, "{body}");
  assert!(body.contains("<h1>3 and 1</h1>"), "{}", &body[body.find("<body").unwrap_or(0)..]);
  std::fs::remove_dir_all(&root).unwrap();
}

/// REQUESTS 11.141.
#[test]
fn a_svelte_and_a_vue_route_file_read_a_message_with_t() {
  let loader = ("routes/page.loader.ts", "export async function load() {\n  return { count: 2 };\n}\n");
  let catalog = ("locales/en.yaml", "shelf:\n  title: \"The shelf\"\n  books: \"{count, plural, one {# book} other {# books}}\"\n");
  for (name, page) in [
    ("svelte", ("routes/page.svelte", "<script lang=\"ts\">\n  import { t } from \"@snapfire/fsr/client\";\n  let { count }: { count: number } = $props();\n</script>\n\n<h1>{t(\"shelf.title\")}</h1>\n<p>{t(\"shelf.books\", { count })}</p>\n")),
    ("vue", ("routes/page.vue", "<script setup lang=\"ts\">\nimport { t } from \"@snapfire/fsr/client\";\ndefineProps<{ count: number }>();\n</script>\n\n<template>\n  <h1>{{ t(\"shelf.title\") }}</h1>\n  <p>{{ t(\"shelf.books\", { count }) }}</p>\n</template>\n")),
  ] {
    let (root, _) = built(&format!("t-{name}"), &[page, loader, catalog]);
    let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
    let (status, body) = get(&host, "/");
    assert_eq!(status, 200, "{name}: {body}");
    assert!(body.contains("<h1>The shelf</h1>") && body.contains("2 books"), "{name}: {}", &body[body.find("<body").unwrap_or(0)..]);
    std::fs::remove_dir_all(&root).unwrap();
  }
}

/// REQUESTS 11.141.
#[test]
fn a_svelte_and_a_vue_route_file_walk_the_pieces_of_a_tagged_message() {
  let loader = ("routes/page.loader.ts", "export async function load() {\n  return { name: \"Ada\" };\n}\n");
  let catalog = ("locales/en.yaml", "about:\n  lead: \"Hello <b>{name}</b>, read <link>the terms</link>.\"\n");
  let svelte = "<script lang=\"ts\">\n  import { rich } from \"@snapfire/fsr/client\";\n  let { name }: { name: string } = $props();\n</script>\n\n<p>{#each rich(\"about.lead\", { name }) as piece}{#if typeof piece === \"string\"}{piece}{:else if piece.tag === \"b\"}<b>{piece.children.join(\"\")}</b>{:else}<a href=\"/terms\">{piece.children.join(\"\")}</a>{/if}{/each}</p>\n";
  let vue = "<script setup lang=\"ts\">\nimport { rich } from \"@snapfire/fsr/client\";\ndefineProps<{ name: string }>();\n</script>\n\n<template>\n  <p><template v-for=\"(piece, at) in rich('about.lead', { name })\" :key=\"at\"><template v-if=\"typeof piece === 'string'\">{{ piece }}</template><b v-else-if=\"piece.tag === 'b'\">{{ piece.children.join('') }}</b><a v-else href=\"/terms\">{{ piece.children.join('') }}</a></template></p>\n</template>\n";
  for (name, page) in [("svelte", ("routes/page.svelte", svelte)), ("vue", ("routes/page.vue", vue))] {
    let (root, _) = built(&format!("rich-{name}"), &[page, loader, catalog]);
    let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
    let (status, body) = get(&host, "/");
    assert_eq!(status, 200, "{name}: {body}");
    let mut plain = String::new();
    let mut rest = body.as_str();
    while let Some(open) = rest.find("<!--") {
      plain.push_str(&rest[..open]);
      rest = rest[open..].find("-->").map_or("", |close| &rest[open + close + 3..]);
    }
    plain.push_str(rest);
    assert!(plain.contains("<p>Hello <b>Ada</b>, read <a href=\"/terms\">the terms</a>.</p>"), "{name}: {}", &body[body.find("<body").unwrap_or(0)..]);
    std::fs::remove_dir_all(&root).unwrap();
  }
}

/// REQUESTS 11.144.
#[test]
fn a_vue_suspense_over_a_field_the_loader_waited_for_writes_its_content() {
  let loader = ("routes/page.loader.ts", "export async function load() {\n  return { policy: { text: \"thirty days\" } };\n}\n");
  let page = ("routes/page.vue", "<script setup lang=\"ts\">\ndefineProps<{ policy: { text: string } }>();\n</script>\n\n<template>\n  <Suspense>\n    <template #default><p class=\"policy\">Returns within {{ policy.text }}</p></template>\n    <template #fallback><p class=\"waiting\">Reading the policy</p></template>\n  </Suspense>\n</template>\n");
  let (root, _) = built("suspense-vue", &[page, loader]);
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
  let (status, body) = get(&host, "/");
  assert_eq!(status, 200, "{body}");
  assert!(body.contains("<p class=\"policy\">Returns within thirty days</p>") && !body.contains("Reading the policy"), "{}", &body[body.find("<body").unwrap_or(0)..]);
  std::fs::remove_dir_all(&root).unwrap();
}

/// REQUESTS 11.143.
#[test]
fn a_static_svelte_or_vue_page_places_an_interactive_component_as_the_only_thing_the_browser_mounts() {
  let pages = [
    ("svelte", "<script lang=\"ts\">\n  import Counter from \"@src/Counter.svelte\";\n  let { start }: { start: number } = $props();\n</script>\n\n<h1>Shelf</h1>\n<Counter {start} />\n", SVELTE_COUNTER),
    ("vue", "<script setup lang=\"ts\">\nimport Counter from \"@src/Counter.vue\";\ndefineProps<{ start: number }>();\n</script>\n\n<template>\n  <h1>Shelf</h1>\n  <Counter :start=\"start\" />\n</template>\n", VUE_COUNTER),
  ];
  for (ext, page, counter) in pages {
    let (page_file, counter_file) = (format!("routes/page.{ext}"), format!("src/Counter.{ext}"));
    let files = [(page_file.as_str(), page), (counter_file.as_str(), counter), ("routes/page.loader.ts", COUNT_LOADER)];
    let (root, built) = built_with(&format!("placed-{ext}"), ext, &files).unwrap_or_else(|e| panic!("{ext} builds: {e}"));
    let islands = built.files.iter().find(|(file, _)| file == "generated/islands.ts").map(|(_, text)| text.clone()).unwrap_or_default();
    assert!(islands.contains(&counter_file), "{ext}: the component is registered for the browser to mount: {islands}");
    assert!(!islands.contains(&page_file), "{ext}: the page is not: {islands}");
    let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
    let (status, body) = get(&host, "/");
    assert_eq!(status, 200, "{ext}: {body}");
    assert!(body.contains("<h1>Shelf</h1>") && body.contains(">3<"), "{ext}: the server renders the page and the component's first state: {}", &body[body.find("<body").unwrap_or(0)..]);
    std::fs::remove_dir_all(&root).unwrap();
  }
}

/// REQUESTS 11.147.
#[test]
fn a_page_lists_the_supported_locales_with_use_locales_in_each_language() {
  snapfire_fsr_test_internal::use_build_tools();
  for (name, page) in [
    ("tsx", ("routes/page.tsx", "import { useLocales } from \"@snapfire/fsr/client/react\";\n\nexport default function Page() {\n  const locales = useLocales();\n  return (\n    <ul>\n      {locales.map((tag) => (\n        <li key={tag}>{tag}</li>\n      ))}\n    </ul>\n  );\n}\n")),
    ("svelte", ("routes/page.svelte", "<script lang=\"ts\">\n  import { useLocales } from \"@snapfire/fsr/client/svelte\";\n  const locales = useLocales();\n</script>\n\n<ul>\n  {#each $locales as tag}\n    <li>{tag}</li>\n  {/each}\n</ul>\n")),
    ("vue", ("routes/page.vue", "<script setup lang=\"ts\">\nimport { useLocales } from \"@snapfire/fsr/client/vue\";\nconst locales = useLocales();\n</script>\n\n<template>\n  <ul>\n    <li v-for=\"tag in locales\" :key=\"tag\">{{ tag }}</li>\n  </ul>\n</template>\n")),
  ] {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-route-languages-locales-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    create(&root, NewOptions::default().fetch(false)).unwrap();
    let app = root.join("app");
    std::fs::remove_dir_all(app.join("routes")).unwrap();
    std::fs::create_dir_all(app.join("routes")).unwrap();
    std::fs::write(app.join(page.0), page.1).unwrap();
    let config = root.join("config/fsr.common.toml");
    std::fs::write(&config, format!("{}\n[locales]\nsupported = [\"en\", \"fr\", \"nl\"]\n", std::fs::read_to_string(&config).unwrap())).unwrap();
    let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("{name} builds: {e}"));
    write(&app, &built).unwrap();
    let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap();
    for path in ["/", "/fr"] {
      let (status, body) = get(&host, path);
      assert_eq!(status, 200, "{name} {path}: {body}");
      let listed: String = body[body.find("<ul").unwrap_or(0)..].chars().filter(|c| !c.is_whitespace()).collect();
      assert!(listed.replace("<!---->", "").replace("<!--[-->", "").replace("<!--]-->", "").starts_with("<ul><li>en</li><li>fr</li><li>nl</li></ul>"), "{name} {path}: {}", &body[body.find("<body").unwrap_or(0)..]);
      assert!(body.contains(" data-sf-locales=\"en fr nl\""), "{name} {path}: {}", &body[..body.find("<head").unwrap_or(200)]);
    }
    std::fs::remove_dir_all(&root).unwrap();
  }
}
