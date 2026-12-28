use std::path::{Path, PathBuf};

use snapfire_fsr_cli::typecheck::{self, Typecheck};

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn root(tag: &str) -> PathBuf {
  snapfire_fsr_test_internal::use_build_tools();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-typecheck-{}-{n}-{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

/// A stand-in checker: prints one report and exits.
#[cfg(unix)]
fn fake_checker(dir: &Path, report: &str) -> PathBuf {
  use std::os::unix::fs::PermissionsExt;
  let path = dir.join("snapfiretc");
  std::fs::write(&path, format!("#!/bin/sh\ncat <<'END'\n{report}\nEND\n")).unwrap();
  std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
  path
}

#[cfg(unix)]
fn app_with_tsconfig(dir: &Path) -> PathBuf {
  let app = dir.join("app");
  std::fs::create_dir_all(&app).unwrap();
  std::fs::write(app.join("tsconfig.json"), "{}\n").unwrap();
  app
}

#[cfg(unix)]
#[test]
fn a_report_is_read_back() {
  let dir = root("records");
  let app = app_with_tsconfig(&dir);
  let checker = fake_checker(&dir, r#"{"tsc":"/c/tsc","version":"7.0.2","source":"cache","sha512":null,"pinned":true,"diagnostics":[{"file":"routes/page.tsx","line":1,"column":15,"code":"TS2305","severity":"error","message":"no such member"}]}"#);
  let options = Typecheck::default().enabled(true).checker(Some(checker));

  let checked = typecheck::run(&app, &options).unwrap().expect("the checker ran");
  assert_eq!(checked.errors(), 1);
  assert_eq!(checked.row(), "tsc 7.0.2 from cache, 1 error");
  assert_eq!(checked.diagnostics[0].to_string(), "routes/page.tsx(1,15): error TS2305: no such member");
}

/// `fsr new`, `fsr use`, `fsr add` and `fsr types` pin the checker's default version where the configuration names none.
#[cfg(unix)]
#[test]
fn pin_records_the_checkers_default_version_once() {
  use std::os::unix::fs::PermissionsExt;
  let dir = root("pins");
  let app = dir.join("app");
  std::fs::create_dir_all(&app).unwrap();
  std::fs::create_dir_all(dir.join("config")).unwrap();
  let config = dir.join("config/fsr.common.toml");
  std::fs::write(&config, "[app]\ndir = \"app\"\n\n[server]\nlisten = \"127.0.0.1:8080\"\n").unwrap();
  let checker = dir.join("snapfiretc");
  std::fs::write(&checker, "#!/bin/sh\necho 'snapfiretc 0.4.0 (TypeScript 7.0.2 by default)'\n").unwrap();
  std::fs::set_permissions(&checker, std::fs::Permissions::from_mode(0o755)).unwrap();

  let pinned = typecheck::pin(&app, Some(&checker)).unwrap();
  assert_eq!(pinned.as_ref().map(|(_, v)| v.as_str()), Some("7.0.2"));
  assert!(std::fs::read_to_string(&config).unwrap().contains("[typecheck]\nversion = \"7.0.2\""));
  assert_eq!(typecheck::pin(&app, Some(&checker)).unwrap(), None, "a version already recorded is not written twice");
}

#[cfg(unix)]
#[test]
fn nothing_runs_when_typechecking_is_off_or_no_checker_is_installed() {
  let dir = root("off");
  let app = app_with_tsconfig(&dir);
  let off = Typecheck::default().enabled(false);
  assert!(typecheck::run(&app, &off).unwrap().is_none());

  let missing = Typecheck::default().enabled(true).checker(Some(dir.join("nothing-here")));
  assert!(typecheck::run(&app, &missing).unwrap().is_none());

  let bare = dir.join("bare");
  std::fs::create_dir_all(&bare).unwrap();
  let checker = fake_checker(&dir, "{}");
  let no_tsconfig = Typecheck::default().enabled(true).checker(Some(checker));
  assert!(typecheck::run(&bare, &no_tsconfig).unwrap().is_none());
}

/// `check` typechecks the `generated/` its own build produced, not what an earlier command left on disk.
#[cfg(unix)]
#[test]
fn check_typechecks_the_generated_files_of_the_build_it_holds() {
  use std::os::unix::fs::PermissionsExt;
  use snapfire_fsr_cli::{build, check, write_generated, Options};
  let dir = root("fresh");
  let app = app_with_tsconfig(&dir);
  std::fs::create_dir_all(app.join("routes/index")).unwrap();
  std::fs::write(app.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  std::fs::write(app.join("routes/index/page.tsx"), "export default function Page() {\n  return <p>page</p>;\n}\n").unwrap();
  let loader = app.join("routes/index/actions.ts");
  std::fs::write(&loader, "import { action } from \"@snapfire/fsr/host\";\n\nexport const count = action(async () => 2);\n").unwrap();
  let earlier = build(&app, &Options::default()).unwrap();
  write_generated(&app, &earlier).unwrap();
  assert!(std::fs::read_to_string(app.join("generated/client.ts")).unwrap().contains("count"));

  std::fs::write(&loader, "import { action } from \"@snapfire/fsr/host\";\n\nexport const total = action(async () => 2);\n").unwrap();
  let checker = dir.join("snapfiretc");
  std::fs::write(&checker, "#!/bin/sh\ncp \"$2/generated/client.ts\" \"$2/seen.ts\"\necho '{\"tsc\":\"/c/tsc\",\"version\":\"7.0.2\",\"source\":\"cache\",\"sha512\":null,\"pinned\":true,\"diagnostics\":[]}'\n").unwrap();
  std::fs::set_permissions(&checker, std::fs::Permissions::from_mode(0o755)).unwrap();
  let options = Typecheck::default().enabled(true).checker(Some(checker));
  let (built, checked) = check(&app, &Options::default(), &options, |_| {}).unwrap();
  assert!(built.files.iter().any(|(name, text)| name == "generated/client.ts" && text.contains("total")));
  assert_eq!(checked.expect("the checker ran").errors(), 0);
  let seen = std::fs::read_to_string(app.join("seen.ts")).unwrap();
  assert!(seen.contains("total") && !seen.contains("count"), "the checker read the build's own types: {seen}");
}


fn shadowed_app(tag: &str, page: &str) -> PathBuf {
  use snapfire_fsr_cli::new::{create, NewOptions};
  let dir = root(tag);
  std::fs::remove_dir_all(&dir).unwrap();
  create(&dir, NewOptions::default().fetch(false).with(vec!["svelte".to_owned()])).unwrap();
  let app = dir.join("app");
  let svelte = snapfire_fsr_cli::direction::SVELTE;
  for (name, text) in [
    ("vendor/.fsr-vendor.json", format!(r#"{{"packages":{{"svelte":{{"version":"{svelte}","published":true,"entries":{{"svelte":"svelte/src/index-client.js","svelte/internal/client":"svelte/src/internal/client/index.js"}}}}}}}}"#)),
    (&format!(".fsr/compilers/svelte/{svelte}/index.js"), "globalThis.svelte = {};\n".to_owned()),
    ("tsconfig.json", "{}\n".to_owned()),
    ("routes/page.tsx", page.to_owned()),
    ("src/ui/Card.svelte", "<script lang=\"ts\">\n  import { held } from \"./Card.svelte.js\";\n</script>\n\n<p>{held.n}</p>\n".to_owned()),
    ("src/ui/Card.svelte.ts", "export const held = { n: 1 };\n".to_owned()),
  ] {
    let path = app.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  let mut map: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(app.join("importmap.json")).unwrap()).unwrap();
  map["imports"]["svelte"] = serde_json::Value::String("/static/js/vendor/svelte/src/index-client.js".to_owned());
  map["imports"]["svelte/internal/client"] = serde_json::Value::String("/static/js/vendor/svelte/src/internal/client/index.js".to_owned());
  std::fs::write(app.join("importmap.json"), map.to_string()).unwrap();
  snapfire_fsr_cli::types::refresh_embedded(&app).unwrap();
  app
}

/// Needs `snapfiretc` and `snapfirec-svelte` on PATH, as `fsr build` does.
#[test]
fn a_component_beside_a_module_of_its_own_name_typechecks_as_the_component() {
  use snapfire_fsr_cli::{build, write, Options};
  let page = "import { Island } from \"@snapfire/fsr/template\";\nimport Card from \"@src/ui/Card.svelte\";\n\nexport default function Page() {\n  return (\n    <Island when=\"load\">\n      <Card />\n    </Island>\n  );\n}\n";
  let app = shadowed_app("shadowed", page);
  let built = build(&app, &Options::default()).unwrap();
  write(&app, &built).unwrap();
  let checked = typecheck::run(&app, &Typecheck::default().enabled(true)).unwrap().expect("snapfiretc is on PATH");
  let errors: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
  assert_eq!(checked.errors(), 0, "{errors:#?}");
  let islands = built.files.iter().find(|(name, _)| name == "generated/islands.ts").map(|(_, text)| text.clone()).unwrap();
  assert!(islands.contains("import(\"@app/src/ui/Card.svelte\")"), "{islands}");
  std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
}

#[test]
fn a_relative_import_of_a_component_beside_a_module_of_its_own_name_is_refused_naming_the_alias() {
  use snapfire_fsr_cli::{build, Options};
  let page = "import { Island } from \"@snapfire/fsr/template\";\nimport Card from \"../src/ui/Card.svelte\";\n\nexport default function Page() {\n  return (\n    <Island when=\"load\">\n      <Card />\n    </Island>\n  );\n}\n";
  let app = shadowed_app("shadowed-relative", page);
  let refused = match build(&app, &Options::default()) {
    Err(e) => e.to_string(),
    Ok(_) => panic!("built"),
  };
  assert!(refused.contains("routes/page.tsx imports `../src/ui/Card.svelte`"), "{refused}");
  assert!(refused.contains("`src/ui/Card.svelte.ts`"), "{refused}");
  assert!(refused.contains("`@src/ui/Card.svelte`"), "{refused}");
  std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
}

/// `check` typechecks with the configuration its own build writes, not one an earlier `fsr build` left or none at all.
#[cfg(unix)]
#[test]
fn check_typechecks_with_the_configuration_of_the_build_it_holds() {
  use std::os::unix::fs::PermissionsExt;
  use snapfire_fsr_cli::{check, Options};
  let dir = root("config");
  let app = dir.join("app");
  std::fs::create_dir_all(app.join("routes/index")).unwrap();
  std::fs::write(app.join("importmap.json"), r#"{"imports":{}}"#).unwrap();
  std::fs::write(app.join("routes/index/page.tsx"), "export default function Page() {\n  return <p>page</p>;\n}\n").unwrap();
  let checker = dir.join("snapfiretc");
  std::fs::write(&checker, "#!/bin/sh\necho '{\"tsc\":\"/c/tsc\",\"version\":\"7.0.2\",\"source\":\"cache\",\"sha512\":null,\"pinned\":true,\"diagnostics\":[]}'\n").unwrap();
  std::fs::set_permissions(&checker, std::fs::Permissions::from_mode(0o755)).unwrap();
  let options = Typecheck::default().enabled(true).checker(Some(checker));
  let (built, checked) = check(&app, &Options::default(), &options, |_| {}).unwrap();
  assert!(checked.is_some(), "an app no build has written a tsconfig for is still checked");
  let written = std::fs::read_to_string(app.join("tsconfig.json")).unwrap();
  let own = built.files.iter().find(|(name, _)| name == "tsconfig.json").map(|(_, text)| text.clone()).unwrap();
  assert_eq!(written, own);
  std::fs::remove_dir_all(&dir).unwrap();
}

/// `fsr check` writes what the checker reads and nothing else: the version the checker resolved is pinned by `fsr new` and `fsr types`, never by a check.
#[cfg(unix)]
#[test]
fn check_leaves_the_configuration_as_it_found_it() {
  use snapfire_fsr_cli::new::{create, NewOptions};
  use snapfire_fsr_cli::{check, Options};
  let dir = root("untouched");
  create(&dir.join("project"), NewOptions::default().fetch(false)).unwrap();
  let app = dir.join("project/app");
  let config = dir.join("project/config/fsr.common.toml");
  let before = std::fs::read_to_string(&config).unwrap();
  assert!(!before.contains("[typecheck]"), "{before}");
  let checker = fake_checker(&dir, r#"{"tsc":"/c/tsc","version":"7.0.2","source":"cache","sha512":null,"pinned":true,"diagnostics":[]}"#);
  let options = Typecheck::beside(&app).checker(Some(checker));
  let (_, checked) = check(&app, &Options::beside(&app), &options, |_| {}).unwrap();
  assert_eq!(checked.expect("the checker ran").errors(), 0);
  assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
}

const SPEC: &str = "import { expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the spec runs\", () => {\n  expect(1 + 1).toEqual(2);\n});\n";

/// DEFECTS 1.288: `fsr test` typechecks with the configuration its own build writes, which includes `tests/` once a spec exists, not the one an earlier build left.
#[cfg(unix)]
#[test]
fn test_typechecks_with_the_configuration_of_the_build_it_holds() {
  use std::os::unix::fs::PermissionsExt;
  use snapfire_fsr_cli::new::{create, NewOptions};
  use snapfire_fsr_cli::{build, write, Options};
  let dir = root("test-config");
  create(&dir.join("project"), NewOptions::default().fetch(false)).unwrap();
  let app = dir.join("project/app");
  write(&app, &build(&app, &Options::beside(&app)).unwrap()).unwrap();
  assert!(!std::fs::read_to_string(app.join("tsconfig.json")).unwrap().contains("tests/"));
  std::fs::create_dir_all(app.join("tests")).unwrap();
  std::fs::write(app.join("tests/page.test.ts"), SPEC).unwrap();
  let checker = dir.join("snapfiretc");
  std::fs::write(&checker, "#!/bin/sh\ncp \"$2/tsconfig.json\" \"$2/seen.json\"\necho '{\"tsc\":\"/c/tsc\",\"version\":\"7.0.2\",\"source\":\"cache\",\"sha512\":null,\"pinned\":true,\"diagnostics\":[]}'\n").unwrap();
  std::fs::set_permissions(&checker, std::fs::Permissions::from_mode(0o755)).unwrap();
  let options = Typecheck::beside(&app).checker(Some(checker));
  let summary = snapfire_fsr_cli::test::run(&app, &Options::beside(&app), &options, None).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!(summary.failed, 0, "{summary}");
  let seen = std::fs::read_to_string(app.join("seen.json")).expect("the checker ran");
  assert!(seen.contains("\"tests/**/*\""), "the checker read the build's own configuration: {seen}");
  std::fs::remove_dir_all(&dir).unwrap();
}

const SHOP: &str = r##"{
  "openapi": "3.0.0",
  "info": { "title": "shop", "version": "1" },
  "paths": {
    "/products/{id}": {
      "get": {
        "operationId": "getProduct",
        "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
        "responses": { "200": { "description": "ok", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Product" } } } } }
      }
    }
  },
  "components": { "schemas": { "Product": { "type": "object", "required": ["id", "name"], "properties": { "id": { "type": "string" }, "name": { "type": "string" } } } } }
}
"##;

/// DEFECTS 1.288: a spec that mocks a method the contract does not declare fails `fsr test` with the checker's diagnostic, as it fails `fsr check`.
#[test]
fn test_fails_on_a_spec_that_mocks_a_method_the_contract_does_not_declare() {
  use snapfire_fsr_cli::new::{create, NewOptions};
  use snapfire_fsr_cli::{build, write, Options};
  let checker = snapfire_fsr_test_internal::snapfiretc();
  if !checker.is_file() {
    snapfire_fsr_test_internal::skipped("test_fails_on_a_spec_that_mocks_a_method_the_contract_does_not_declare", &format!("no checker at {}", checker.display()));
    return;
  }
  let dir = root("test-undeclared");
  create(&dir.join("project"), NewOptions::default().fetch(false)).unwrap();
  let app = dir.join("project/app");
  let config = dir.join("project/config/fsr.common.toml");
  let toml = std::fs::read_to_string(&config).unwrap();
  std::fs::write(&config, format!("{toml}\n[clients.shop]\nbase_url = \"http://127.0.0.1:9\"\n")).unwrap();
  std::fs::create_dir_all(app.join("clients")).unwrap();
  std::fs::write(app.join("clients/shop.openapi.json"), SHOP).unwrap();
  std::fs::write(app.join("routes/page.loader.ts"), "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ services }: Ctx<\"/\">) {\n  const product = await services.shop.getProduct({ id: \"1\" });\n  return { greeting: product.name };\n}\n").unwrap();
  write(&app, &build(&app, &Options::beside(&app)).unwrap()).unwrap();
  std::fs::create_dir_all(app.join("tests")).unwrap();
  std::fs::write(app.join("tests/page.test.ts"), "import { load } from \"@routes/page.loader\";\nimport { assert, ctx, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the loader greets with the product\", async () => {\n  const c = ctx({\n    services: { shop: { getProduct: () => ({ id: \"1\", name: \"coat\" }), listProducts: () => [] } },\n  });\n  const { greeting } = await load(c);\n  assert.equal(greeting, \"coat\");\n});\n").unwrap();
  let options = Typecheck::beside(&app).checker(Some(checker));
  let refused = match snapfire_fsr_cli::test::run(&app, &Options::beside(&app), &options, None) {
    Err(e) => e.to_string(),
    Ok(summary) => panic!("the run passed: {summary}"),
  };
  assert!(refused.contains("tests/page.test.ts(6,") && refused.contains("'listProducts' does not exist"), "{refused}");
  std::fs::remove_dir_all(&dir).unwrap();
}

/// DEFECTS 1.302: the configuration a pin was recorded in is named through the path the caller gave the app, as every other file a command writes is.
#[cfg(unix)]
#[test]
fn pin_names_the_configuration_by_the_path_the_app_was_given() {
  use std::os::unix::fs::PermissionsExt;
  let dir = root("pin-given");
  let project = dir.join("project");
  std::fs::create_dir_all(project.join("app")).unwrap();
  std::fs::create_dir_all(project.join("config")).unwrap();
  std::fs::write(project.join("config/fsr.common.toml"), "[app]\ndir = \"app\"\n\n[server]\nlisten = \"127.0.0.1:8080\"\n").unwrap();
  std::os::unix::fs::symlink(&project, dir.join("linked")).unwrap();
  let checker = dir.join("snapfiretc");
  std::fs::write(&checker, "#!/bin/sh\necho 'snapfiretc 0.4.0 (TypeScript 7.0.2 by default)'\n").unwrap();
  std::fs::set_permissions(&checker, std::fs::Permissions::from_mode(0o755)).unwrap();

  let pinned = typecheck::pin(&dir.join("linked/app"), Some(&checker)).unwrap();
  assert_eq!(pinned, Some((dir.join("linked/config/fsr.common.toml"), "7.0.2".to_owned())));
  assert!(std::fs::read_to_string(project.join("config/fsr.common.toml")).unwrap().contains("[typecheck]\nversion = \"7.0.2\""));
}

/// What the converted components and svelte2tsx's shims read of `svelte` and `svelte/elements`, standing in for Svelte's own declarations so the test fetches nothing.
const SVELTE_DECLARATIONS: &[(&str, &str)] = &[
  ("types/svelte/package.json", "{ \"name\": \"svelte\", \"version\": \"5.57.2\", \"types\": \"index.d.ts\" }\n"),
  (
    "types/svelte/index.d.ts",
    "export type Snippet<Parameters extends unknown[] = []> = (...args: Parameters) => { '{@render ...} must be called with a Snippet': string } & typeof Symbol;\nexport interface ComponentConstructorOptions<Props = Record<string, any>> { target: unknown; props?: Props }\nexport class SvelteComponent<Props = any, Events = any, Slots = any> { constructor(options: ComponentConstructorOptions<Props>); $$prop_def: Props; $$events_def: Events; $$slot_def: Slots }\nexport interface Component<Props = {}, Exports = {}, Bindings = string> { (internal: unknown, props: Props): Exports }\ndeclare global {\n  function $props(): any;\n}\n",
  ),
  ("types/svelte/elements.d.ts", "export interface HTMLAttributes<T = any> { [name: string]: any }\nexport interface SvelteHTMLElements {\n  'svelte:boundary': { onerror?: ((error: unknown, reset: () => void) => void) | null | undefined; failed?: import('svelte').Snippet<[error: unknown, reset: () => void]> | null | undefined; pending?: import('svelte').Snippet | null | undefined };\n  [name: string]: { [name: string]: any };\n}\n"),
];

/// REQUESTS 11.109. Needs `snapfiretc` on PATH and `snapfirec-svelte` built in the root workspace.
#[test]
fn a_svelte_components_script_and_template_are_typechecked_and_named_where_they_are_written() {
  use snapfire_fsr_cli::{check, Options};
  let plugin = snapfire_fsr_test_internal::snapfire_root().join("target/debug/snapfirec-svelte");
  if !plugin.is_file() {
    snapfire_fsr_test_internal::skipped("a_svelte_components_script_and_template_are_typechecked_and_named_where_they_are_written", &format!("no plugin at {}; `cargo build -p snapfire_svelte` in the root workspace", plugin.display()));
    return;
  }
  let path = std::env::var_os("PATH").unwrap_or_default();
  let mut dirs = vec![plugin.parent().unwrap().to_path_buf()];
  dirs.extend(std::env::split_paths(&path));
  unsafe { std::env::set_var("PATH", std::env::join_paths(dirs).unwrap()) };
  let page = "export default function Page() {\n  return <p>page</p>;\n}\n";
  let app = shadowed_app("svelte-typed", page);
  std::fs::remove_file(app.join("src/ui/Card.svelte.ts")).unwrap();
  std::fs::write(app.join("src/ui/Card.svelte"), "<p>card</p>\n").unwrap();
  let table = "<script lang=\"ts\" generics=\"Row extends { id: string }\">\n  import type { Snippet } from \"svelte\";\n\n  let { rows, row }: { rows: Row[]; row: Snippet<[Row, number]> } = $props();\n</script>\n\n<table>\n  {#each rows as item, i (item.id)}\n    {@render row(item, \"not a number\")}\n  {/each}\n</table>\n";
  std::fs::write(app.join("src/ui/Table.svelte"), table).unwrap();
  for (rel, text) in SVELTE_DECLARATIONS {
    let file = app.join(rel);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  let (_, checked) = check(&app, &Options::default(), &Typecheck::default().enabled(true), |_| {}).unwrap_or_else(|e| panic!("{e}"));
  let checked = checked.expect("snapfiretc is on PATH");
  let errors: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
  assert!(errors.iter().any(|e| e.starts_with("src/ui/Table.svelte(9,") && e.contains("TS2345")), "the wrong argument is named in the component: {errors:#?}");
  assert_eq!(checked.errors(), 1, "{errors:#?}");
  std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
}

/// DEFECTS 1.335. Needs `snapfiretc` on PATH and `snapfirec-svelte` built in the root workspace.
#[test]
fn a_svelte_component_that_places_fsrs_components_typechecks_against_the_svelte_ones_the_bundle_gives_it() {
  use snapfire_fsr_cli::{check, Options};
  let plugin = snapfire_fsr_test_internal::snapfire_root().join("target/debug/snapfirec-svelte");
  if !plugin.is_file() {
    snapfire_fsr_test_internal::skipped("a_svelte_component_that_places_fsrs_components_typechecks_against_the_svelte_ones_the_bundle_gives_it", &format!("no plugin at {}; `cargo build -p snapfire_svelte` in the root workspace", plugin.display()));
    return;
  }
  let path = std::env::var_os("PATH").unwrap_or_default();
  let mut dirs = vec![plugin.parent().unwrap().to_path_buf()];
  dirs.extend(std::env::split_paths(&path));
  unsafe { std::env::set_var("PATH", std::env::join_paths(dirs).unwrap()) };
  let page = "export default function Page() {\n  return <p>page</p>;\n}\n";
  let app = shadowed_app("svelte-places", page);
  std::fs::remove_file(app.join("src/ui/Card.svelte.ts")).unwrap();
  std::fs::write(app.join("src/ui/Card.svelte"), "<p>card</p>\n").unwrap();
  let holds = "<script lang=\"ts\">\n  import { Link, Place } from \"@snapfire/fsr/components\";\n\n  let n: number = 0;\n</script>\n\n<section>\n  <p>{n}</p>\n  <Place name=\"held\" />\n  <Link href=\"/\">home</Link>\n</section>\n";
  std::fs::write(app.join("src/ui/Holds.svelte"), holds).unwrap();
  for (rel, text) in SVELTE_DECLARATIONS {
    let file = app.join(rel);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  let (_, checked) = check(&app, &Options::default(), &Typecheck::default().enabled(true), |_| {}).unwrap_or_else(|e| panic!("{e}"));
  let checked = checked.expect("snapfiretc is on PATH");
  let errors: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
  assert_eq!(checked.errors(), 0, "{errors:#?}");
  std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
}

/// DEFECTS 1.335. Needs `snapfiretc` on PATH and `snapfirec-svelte` built in the root workspace.
#[test]
fn the_snippets_of_a_svelte_boundary_are_typed_as_svelte_declares_them() {
  use snapfire_fsr_cli::{check, Options};
  let plugin = snapfire_fsr_test_internal::snapfire_root().join("target/debug/snapfirec-svelte");
  if !plugin.is_file() {
    snapfire_fsr_test_internal::skipped("the_snippets_of_a_svelte_boundary_are_typed_as_svelte_declares_them", &format!("no plugin at {}; `cargo build -p snapfire_svelte` in the root workspace", plugin.display()));
    return;
  }
  let path = std::env::var_os("PATH").unwrap_or_default();
  let mut dirs = vec![plugin.parent().unwrap().to_path_buf()];
  dirs.extend(std::env::split_paths(&path));
  unsafe { std::env::set_var("PATH", std::env::join_paths(dirs).unwrap()) };
  let page = "export default function Page() {\n  return <p>page</p>;\n}\n";
  let app = shadowed_app("svelte-boundary", page);
  std::fs::remove_file(app.join("src/ui/Card.svelte.ts")).unwrap();
  std::fs::write(app.join("src/ui/Card.svelte"), "<p>card</p>\n").unwrap();
  let guard = "<script lang=\"ts\">\n  import type { Snippet } from \"svelte\";\n\n  let { children }: { children?: Snippet } = $props();\n</script>\n\n<svelte:boundary>\n  <div>{@render children?.()}</div>\n  {#snippet failed(_error, reset)}\n    <button onclick={reset}>Try again</button>\n  {/snippet}\n</svelte:boundary>\n";
  std::fs::write(app.join("src/ui/Guard.svelte"), guard).unwrap();
  let misused = guard.replace("onclick={reset}", "onclick={() => reset(1)}");
  std::fs::write(app.join("src/ui/Misused.svelte"), misused).unwrap();
  for (rel, text) in SVELTE_DECLARATIONS {
    let file = app.join(rel);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  let (_, checked) = check(&app, &Options::default(), &Typecheck::default().enabled(true), |_| {}).unwrap_or_else(|e| panic!("{e}"));
  let checked = checked.expect("snapfiretc is on PATH");
  let errors: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
  assert!(!errors.iter().any(|e| e.starts_with("src/ui/Guard.svelte")), "{errors:#?}");
  assert!(errors.iter().any(|e| e.starts_with("src/ui/Misused.svelte(10,") && e.contains("TS2554")), "`reset` takes no argument: {errors:#?}");
  assert_eq!(checked.errors(), 1, "{errors:#?}");
  std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
}

