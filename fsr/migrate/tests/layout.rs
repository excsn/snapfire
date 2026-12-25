//! An FSR application on the old specifiers, rewritten onto `@snapfire/fsr/client`, `/host`, `/terminal`, `/template` and `/components`.

use snapfire_fsr_migrate::{is_old_layout, relayout, Tree};

fn rewritten(files: &[(&str, &str)]) -> Tree {
  let mut tree = Tree::new();
  for (path, text) in files {
    tree.insert(*path, text.as_bytes().to_vec());
  }
  assert!(is_old_layout(&tree));
  relayout(&tree, &[]).0
}

fn text<'a>(tree: &'a Tree, path: &str) -> &'a str {
  tree.text(path).unwrap()
}

#[test]
fn a_component_takes_the_client_side_and_a_loader_the_host_side() {
  let tree = rewritten(&[
    ("app/routes/page.tsx", "import { intl, text } from \"@snapfire/fsr-client/std\";\nimport { useStore } from \"@snapfire/fsr-client/react\";\nimport { set } from \"@snapfire/fsr-client\";\nexport default function P({ n }: { n: number }) {\n  return <p>{intl.number(n)} {text.slug(\"A b\")}</p>;\n}\n"),
    ("app/routes/page.loader.ts", "import type { Ctx } from \"@snapfire/fsr\";\nimport { fail } from \"@snapfire/fsr\";\nimport { intl, time } from \"@snapfire/fsr-client/std\";\nexport async function load(ctx: Ctx<\"/\">) {\n  return { n: intl.number(1), at: time.now() };\n}\n"),
  ]);
  let page = text(&tree, "app/routes/page.tsx");
  assert!(page.contains("import { intl, text } from \"@snapfire/fsr/client\";"), "{page}");
  assert!(page.contains("from \"@snapfire/fsr/client/react\"") && page.contains("import { set } from \"@snapfire/fsr/client\";"), "{page}");
  let loader = text(&tree, "app/routes/page.loader.ts");
  assert!(loader.contains("import type { Ctx } from \"@snapfire/fsr/host\";") && loader.contains("import { fail } from \"@snapfire/fsr/host\";"), "{loader}");
  assert!(loader.contains("import { intl, time } from \"@snapfire/fsr/host\";"), "{loader}");
}

#[test]
fn a_helper_reading_a_host_member_takes_the_host_side_and_others_the_client_side() {
  let tree = rewritten(&[(
    "app/src/clock.ts",
    "import { crypto, intl, native } from \"@snapfire/fsr-client/std\";\nexport const token = () => crypto.random(8);\nexport const label = (n: number) => intl.number(n);\nexport const pretty = native(\"fmt.pretty\", (n: number) => String(n));\n",
  )]);
  let clock = text(&tree, "app/src/clock.ts");
  assert!(clock.contains("import { native } from \"@snapfire/fsr\";"), "{clock}");
  assert!(clock.contains("import { intl } from \"@snapfire/fsr/client\";"), "{clock}");
  assert!(clock.contains("import { crypto } from \"@snapfire/fsr/host\";"), "{clock}");
}

#[test]
fn a_terminal_page_takes_the_host_side_and_the_terminal_root() {
  let tree = rewritten(&[(
    "app/routes/page.tsx",
    "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport { system, intl, type FileStat } from \"@snapfire/fsr-client/std\";\nexport default function P() {\n  return <Text>{intl.number(system.memory())}</Text>;\n}\n",
  )]);
  let page = text(&tree, "app/routes/page.tsx");
  assert!(page.contains("import { system } from \"@snapfire/fsr/terminal\";"), "{page}");
  assert!(page.contains("import { intl } from \"@snapfire/fsr/host\";"), "{page}");
  assert!(page.contains("import { type FileStat } from \"@snapfire/fsr/host/file\";"), "{page}");
}

fn noted(files: &[(&str, &str)]) -> (Tree, Vec<String>) {
  let mut tree = Tree::new();
  for (path, text) in files {
    tree.insert(*path, text.as_bytes().to_vec());
  }
  let (out, report) = relayout(&tree, &[]);
  (out, report.notes.iter().map(ToString::to_string).collect())
}

/// DEFECTS 1.350.
#[test]
fn a_member_the_platform_spells_is_noted_where_it_is_read() {
  let (_, notes) = noted(&[
    ("app/src/ui/Price.tsx", "import { intl } from \"@snapfire/fsr-client/std\";\nexport function Price({ n }: { n: number }) {\n  return <b>{intl.number(n)}</b>;\n}\n"),
    ("app/routes/page.loader.ts", "import { time } from \"@snapfire/fsr-client/std\";\nexport async function load() {\n  return { at: time.now() };\n}\n"),
  ]);
  let price = notes.iter().find(|note| note.starts_with("app/src/ui/Price.tsx:3:")).unwrap_or_else(|| panic!("{notes:?}"));
  assert!(price.contains("`intl.number`") && price.contains("new Intl.NumberFormat(locale, options).format(n)"), "{price}");
  let loader = notes.iter().find(|note| note.starts_with("app/routes/page.loader.ts:3:")).unwrap_or_else(|| panic!("{notes:?}"));
  assert!(loader.contains("`time.now`") && loader.contains("Date.now()"), "{loader}");
}

#[test]
fn every_member_the_old_table_gave_the_browser_is_one_the_client_has_or_is_noted() {
  for (module, name) in [("intl", "number"), ("intl", "currency"), ("intl", "date"), ("intl", "plural"), ("intl", "list"), ("intl", "compare"), ("intl", "localeTag"), ("text", "slug"), ("time", "format"), ("crypto", "digest"), ("log", "info"), ("path", "join")] {
    let source = format!("import {{ {module} }} from \"@snapfire/fsr-client/std\";\nexport const read = () => {module}.{name};\n");
    let (tree, notes) = noted(&[("app/src/ui/read.ts", &source)]);
    let declared = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../client/src/{module}.ts"))).unwrap();
    let has = declared.contains(&format!("export const {name}:")) || declared.contains(&format!("export {{ {name} }}"));
    assert!(text(&tree, "app/src/ui/read.ts").contains(&format!("import {{ {module} }} from \"@snapfire/fsr/client\";")), "{module}.{name}");
    assert_eq!(has, notes.is_empty(), "{module}.{name}: client/src/{module}.ts has it: {has}; notes: {notes:?}");
  }
}

/// DEFECTS 1.351.
#[test]
fn deep_is_the_clients_in_a_browser_file() {
  let (tree, notes) = noted(&[("app/src/ui/Same.tsx", "import { deep } from \"@snapfire/fsr-client/std\";\nexport const same = (a: unknown, b: unknown) => deep.equal(a, b);\n")]);
  assert!(text(&tree, "app/src/ui/Same.tsx").contains("import { deep } from \"@snapfire/fsr/client\";"), "{}", text(&tree, "app/src/ui/Same.tsx"));
  assert!(notes.is_empty(), "{notes:?}");
}

/// DEFECTS 1.351.
#[test]
fn a_body_is_a_file_the_build_reads_one_from() {
  let source = "import { text } from \"@snapfire/fsr-client/std\";\nexport const slug = (s: string) => text.slug(s);\n";
  let (tree, _) = noted(&[("app/sitemap.ts", source), ("app/routes/opengraph-image.loader.ts", source), ("app/routes/actions.ts", source)]);
  assert!(text(&tree, "app/sitemap.ts").contains("from \"@snapfire/fsr/client\";"), "the build reads no body from sitemap.ts: {}", text(&tree, "app/sitemap.ts"));
  assert!(text(&tree, "app/routes/opengraph-image.loader.ts").contains("from \"@snapfire/fsr/host\";"), "{}", text(&tree, "app/routes/opengraph-image.loader.ts"));
  assert!(text(&tree, "app/routes/actions.ts").contains("from \"@snapfire/fsr/host\";"), "{}", text(&tree, "app/routes/actions.ts"));
}

/// DEFECTS 1.398.
#[test]
fn a_type_no_module_exports_keeps_its_import_and_is_noted() {
  let (tree, notes) = noted(&[("app/src/ui/price.ts", "import { text, type NumberOptions, type FrontMatterOptions } from \"@snapfire/fsr-client/std\";\nexport const options: NumberOptions = {};\nexport const front: FrontMatterOptions = {};\nexport const slug = text.slug(\"a\");\n")]);
  let price = text(&tree, "app/src/ui/price.ts");
  assert!(price.contains("import { type FrontMatterOptions } from \"@snapfire/fsr/host/text\";"), "{price}");
  assert!(price.contains("import { text } from \"@snapfire/fsr/client\";"), "{price}");
  assert!(price.contains("import { type NumberOptions } from \"@snapfire/fsr-client/std\";") && !price.contains("@snapfire/fsr/client/intl"), "{price}");
  assert!(notes.iter().any(|note| note.starts_with("app/src/ui/price.ts:1:") && note.contains("`NumberOptions`")), "{notes:?}");
}

#[test]
fn every_type_the_layout_gives_a_home_is_exported_there() {
  let client = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../client/src");
  for name in ["FrontMatterOptions", "FileStat", "SpawnOptions", "Spawned", "SpawnedInput", "SpawnedOutput"] {
    let source = format!("import type {{ {name} }} from \"@snapfire/fsr-client/std\";\nexport type T = {name};\n");
    let (tree, notes) = noted(&[("app/src/t.ts", &source)]);
    let out = text(&tree, "app/src/t.ts");
    let home = out.split('"').nth(1).unwrap();
    let file = client.join(format!("{}.ts", home.strip_prefix("@snapfire/fsr/").unwrap()));
    let declared = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{name} goes to {home}, {}: {e}", file.display()));
    assert!(declared.contains(name) && notes.is_empty(), "{name} goes to {home}; notes: {notes:?}");
  }
}

#[test]
fn island_goes_to_the_components_and_the_rest_of_the_template_dialect_to_its_own_path() {
  let tree = rewritten(&[("app/routes/layout.tsx", "import { Island, type Children } from \"@snapfire/fsr-authoring/template\";\nexport default function L({ children }: { children: Children }) {\n  return <main><Island>{children}</Island></main>;\n}\n")]);
  let layout = text(&tree, "app/routes/layout.tsx");
  assert!(layout.contains("import { Island } from \"@snapfire/fsr/components\";") && layout.contains("import { type Children } from \"@snapfire/fsr/template\";"), "{layout}");
}

#[test]
fn a_vue_file_takes_the_client_side() {
  let tree = rewritten(&[("app/src/ui/Card.vue", "<script setup lang=\"ts\">\nimport { intl } from \"@snapfire/fsr-client/std\";\nimport { useStore } from \"@snapfire/fsr-client/vue\";\n</script>\n")]);
  let card = text(&tree, "app/src/ui/Card.vue");
  assert!(card.contains("from \"@snapfire/fsr/client\";") && card.contains("from \"@snapfire/fsr/client/vue\";") && !card.contains("fsr-client"), "{card}");
}

#[test]
fn the_import_map_renames_its_keys_and_lists_each_client_module() {
  let tree = rewritten(&[(
    "app/importmap.json",
    "{\n  \"imports\": {\n    \"@snapfire/fsr-client\": \"/static/js/fsr/index.js\",\n    \"@snapfire/fsr-client/std\": \"/static/js/fsr/std.js\",\n    \"@snapfire/fsr-client/react\": \"/static/js/fsr/react.js\"\n  }\n}\n",
  )]);
  let map: serde_json::Value = serde_json::from_str(text(&tree, "app/importmap.json")).unwrap();
  let imports = map["imports"].as_object().unwrap();
  assert_eq!(imports["@snapfire/fsr/client"], "/static/js/fsr/index.js");
  assert_eq!(imports["@snapfire/fsr/client/react"], "/static/js/fsr/react.js");
  assert_eq!(imports["@snapfire/fsr/client/intl"], "/static/js/fsr/intl.js");
  assert_eq!(imports["@snapfire/fsr"], "/static/js/fsr/native.js");
  assert!(!imports.keys().any(|k| k.contains("fsr-client")), "{map}");
}

#[test]
fn the_import_map_drops_the_entries_the_host_supplies_and_keeps_its_own() {
  let mut tree = Tree::new();
  tree.insert(
    "app/importmap.json",
    b"{\n  \"imports\": {\n    \"react\": \"/v/react.js\",\n    \"@snapfire/fsr-client\": \"/static/js/fsr/index.js\",\n    \"@snapfire/fsr-client/std\": \"/static/js/fsr/std.js\",\n    \"@snapfire/fsr-client/react\": \"/mine/react.js\"\n  }\n}\n".to_vec(),
  );
  let mut supplied: Vec<(String, String)> = vec![("@snapfire/fsr/client".to_owned(), "/static/js/fsr/index.js".to_owned()), ("@snapfire/fsr".to_owned(), "/static/js/fsr/native.js".to_owned())];
  for module in ["intl", "text", "time", "crypto", "i18n", "log", "path", "deep", "react"] {
    supplied.push((format!("@snapfire/fsr/client/{module}"), format!("/static/js/fsr/{module}.js")));
  }
  let (tree, _) = relayout(&tree, &supplied);
  let map: serde_json::Value = serde_json::from_str(text(&tree, "app/importmap.json")).unwrap();
  let imports = map["imports"].as_object().unwrap();
  assert_eq!(imports.keys().collect::<Vec<_>>(), ["react", "@snapfire/fsr/client/react"], "{map}");
  assert_eq!(imports["@snapfire/fsr/client/react"], "/mine/react.js", "an entry pointing elsewhere is the app's own");
}

