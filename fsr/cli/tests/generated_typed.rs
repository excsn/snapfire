//! The generated `host.ts` and `client.ts` typecheck against what an application writes: every function the authoring module declares is importable from `@snapfire/fsr/host`, a loader with no `load` gives its page no data and an action's handle takes the input its declaration names. Runs the real checker; when no checker is built, each test says so on the terminal and passes.

use std::path::{Path, PathBuf};

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::typecheck::Typecheck;
use snapfire_fsr_cli::{build, check, Options};
use snapfire_fsr_test_internal::Scratch;

const AUTHORING: &str = include_str!("../embedded/authoring/index.d.ts");

fn checker(test: &str) -> Option<PathBuf> {
  let checker = snapfire_fsr_test_internal::snapfiretc();
  match checker.is_file() {
    true => Some(checker),
    false => {
      snapfire_fsr_test_internal::skipped(test, &format!("no checker at {}", checker.display()));
      None
    }
  }
}

fn project(tag: &str, files: &[(&str, &str)]) -> Scratch {
  let root = Scratch::new(tag);
  create(root.path(), NewOptions::default().fetch(false)).unwrap();
  for (path, text) in files {
    root.write(Path::new("app").join(path), text);
  }
  root
}

fn diagnostics(root: &Scratch, checker: &Path) -> Vec<String> {
  let app = root.join("app");
  let typecheck = Typecheck::beside(&app).checker(Some(checker.to_path_buf()));
  let (_, checked) = check(&app, &Options::beside(&app), &typecheck, |_| {}).unwrap_or_else(|e| panic!("{e}"));
  checked.expect("the checker ran").diagnostics.iter().map(|d| d.to_string()).collect()
}

fn generated(root: &Scratch, file: &str) -> String {
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("{e}"));
  built.files.iter().find(|(name, _)| name == file).map(|(_, text)| text.clone()).unwrap_or_else(|| panic!("no {file}"))
}

/// DEFECTS 1.280.
#[test]
fn the_host_module_exports_every_function_the_authoring_module_declares() {
  let root = project("typed-host-exports", &[]);
  let host = generated(&root, "generated/host.ts");
  let declared: Vec<&str> = AUTHORING.lines().filter_map(|line| line.strip_prefix("export function ")).filter_map(|rest| rest.split(['<', '(']).next()).collect();
  assert!(declared.contains(&"taint"), "{declared:?}");
  let exported = |name: &str| host.contains(&format!("export function {name}")) || host.lines().any(|line| line.starts_with("export {") && line.split(['{', '}', ',']).any(|item| item.trim() == name));
  for name in &declared {
    assert!(exported(name), "`{name}` is not exported from generated/host.ts:\n{host}");
  }
  // DEFECTS 1.400: the lowerer's list, the authoring declarations and the host module name the same functions.
  let mut read: Vec<&str> = snapfire_fsr_lower::meaning::HOST_FUNCTIONS.to_vec();
  let mut written: Vec<&str> = declared.iter().copied().chain(["action"]).collect();
  read.sort_unstable();
  written.sort_unstable();
  assert_eq!(read, written, "the functions the lowerer reads from `@snapfire/fsr/host` are `action` and the ones the authoring module declares");
  for name in read {
    assert!(exported(name), "the lowerer reads `{name}` from `@snapfire/fsr/host`, which generated/host.ts does not export");
  }
  let types: Vec<&str> = AUTHORING.lines().filter_map(|line| line.strip_prefix("export interface ").or_else(|| line.strip_prefix("export type "))).filter_map(|rest| rest.split(|c: char| !c.is_alphanumeric()).next()).collect();
  assert!(types.contains(&"FailureKind") && types.contains(&"CachePolicy"), "{types:?}");
  for name in types {
    let exported = host.lines().any(|line| line.starts_with("export type {") && line.split(['{', '}', ',']).any(|item| item.trim() == name));
    assert!(exported, "the type `{name}` the authoring module declares is not exported from generated/host.ts");
  }
}

/// DEFECTS 1.280.
#[test]
fn a_loader_imports_taint_from_the_host_module() {
  let Some(checker) = checker("a_loader_imports_taint_from_the_host_module") else { return };
  let loader = "import { taint } from \"@snapfire/fsr/host\";\nimport type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load(_ctx: Ctx<\"/\">) {\n  const key = taint(\"sk_live_0123456789\", \"the payments key\");\n  return { greeting: key.length > 0 ? \"held\" : \"none\" };\n}\n";
  let root = project("typed-taint", &[("routes/page.loader.ts", loader)]);
  let errors = diagnostics(&root, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
}

/// DEFECTS 1.284: a loader that exports `meta` and no `load`, for a page and for a layout, gives the props no data.
#[test]
fn a_loader_that_exports_only_meta_gives_its_props_no_data() {
  let Some(checker) = checker("a_loader_that_exports_only_meta_gives_its_props_no_data") else { return };
  let root = project(
    "typed-meta-only",
    &[
      ("routes/about/page.tsx", "import type { AboutProps } from \"@generated/client\";\n\nexport default function Page({ locale }: AboutProps) {\n  return <main><p>about {locale}</p></main>;\n}\n"),
      ("routes/about/page.loader.ts", "export function meta() {\n  return { title: \"About\" };\n}\n"),
      ("routes/layout.loader.ts", "export function meta() {\n  return { description: \"a shop\" };\n}\n"),
    ],
  );
  let client = generated(&root, "generated/client.ts");
  let errors = diagnostics(&root, &checker);
  assert!(errors.is_empty(), "{errors:#?}\n{client}");
}

const SCHEMA: &str = "export interface Refund {\n  invoice: string;\n}\n";

const ACTIONS: &str = "import { action } from \"@snapfire/fsr/host\";\nimport type { ActionCtx } from \"@snapfire/fsr/host\";\nimport type { Refund } from \"../schemas/refund\";\n\nexport const pay = action<{ invoice: string; amount: number }>(async ({ input }) => {\n  return { paid: input.invoice, amount: input.amount };\n});\n\nexport const refund = action(async ({ input }: ActionCtx<Refund>) => {\n  return { refunded: input.invoice };\n});\n\nexport const ping = action(async () => {\n  return { at: 1 };\n});\n";

/// DEFECTS 1.290: an action's handle takes the input its declaration names, typed inline, named by a schema or absent.
#[test]
fn an_actions_handle_takes_the_input_its_declaration_names() {
  let Some(checker) = checker("an_actions_handle_takes_the_input_its_declaration_names") else { return };
  let calls = "import { actions } from \"@generated/client\";\n\nexport async function go() {\n  await actions.$root.pay({ invoice: \"a\", amount: 2 });\n  const refunded = await actions.$root.refund({ invoice: \"a\" });\n  const pinged = await actions.$root.ping();\n  return [refunded.refunded, pinged.at];\n}\n";
  let root = project("typed-action-input", &[("schemas/refund.ts", SCHEMA), ("routes/actions.ts", ACTIONS), ("src/calls.ts", calls)]);
  let client = generated(&root, "generated/client.ts");
  let errors = diagnostics(&root, &checker);
  assert!(errors.is_empty(), "{errors:#?}\n{client}");
}

/// DEFECTS 1.290: the handle of an inline-typed action refuses an input of the wrong shape and a call with none.
#[test]
fn an_inline_typed_actions_handle_refuses_the_wrong_input() {
  let Some(checker) = checker("an_inline_typed_actions_handle_refuses_the_wrong_input") else { return };
  let calls = "import { actions } from \"@generated/client\";\n\nexport async function wrong() {\n  return await actions.$root.pay({ invoice: \"a\" });\n}\n\nexport async function none() {\n  return await actions.$root.pay();\n}\n";
  let root = project("typed-action-wrong", &[("schemas/refund.ts", SCHEMA), ("routes/actions.ts", ACTIONS), ("src/calls.ts", calls)]);
  let errors = diagnostics(&root, &checker);
  assert!(errors.iter().any(|e| e.starts_with("src/calls.ts(4,") && e.contains("amount")), "{errors:#?}");
  assert!(errors.iter().any(|e| e.starts_with("src/calls.ts(8,")), "{errors:#?}");
  assert_eq!(errors.len(), 2, "{errors:#?}");
}

/// DEFECTS 1.314: a body test names the path, locale and origin its context carries.
#[test]
fn a_body_test_names_the_path_locale_and_origin_of_its_context() {
  let Some(checker) = checker("a_body_test_names_the_path_locale_and_origin_of_its_context") else { return };
  let loader = "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load(ctx: Ctx<\"/\">) {\n  return { greeting: \"hello\", path: ctx.path, locale: ctx.locale, origin: ctx.origin };\n}\n";
  let body = "import { load } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the context carries what the test named\", async () => {\n  const c = ctx({ path: \"/shop\", locale: \"fr\", origin: \"https://shop.test\" });\n  const data = await load(c);\n  expect(data).toEqual({ greeting: \"hello\", path: \"/shop\", locale: \"fr\", origin: \"https://shop.test\" });\n});\n";
  let root = project("typed-mock-address", &[("routes/page.loader.ts", loader), ("tests/page.test.ts", body)]);
  let app = root.join("app");
  let typecheck = Typecheck::beside(&app).checker(Some(checker));
  let summary = snapfire_fsr_cli::test::run(&app, &Options::beside(&app), &typecheck, None).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
}

/// DEFECTS 1.332.
#[test]
fn a_body_test_calls_a_meta_typed_metactx_with_the_context_it_made_and_the_data() {
  let Some(checker) = checker("a_body_test_calls_a_meta_typed_metactx_with_the_context_it_made_and_the_data") else { return };
  let loader = "import type { Ctx, DataOf, MetaCtx } from \"@snapfire/fsr/host\";\n\nexport async function load(ctx: Ctx<\"/\">) {\n  return { greeting: \"hello\", name: \"Drill\", path: ctx.path };\n}\n\nexport const meta = ({ data, query }: MetaCtx<DataOf<typeof load>>) => ({ title: query.tab === \"sold\" ? \"Sold\" : data.name });\n";
  let body = "import { load, meta } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the title is the tool's name\", async () => {\n  const c = ctx({});\n  const data = await load(c);\n  const head = meta({ ...c, data });\n  expect(head.title).toEqual(\"Drill\");\n});\n\ntest(\"the title follows the query of the context the test made\", async () => {\n  const c = ctx({ query: { tab: \"sold\" } });\n  const data = await load(c);\n  const head = meta({ ...c, data });\n  expect(head.title).toEqual(\"Sold\");\n});\n";
  let root = project("typed-meta-call", &[("routes/page.loader.ts", loader), ("tests/page.test.ts", body)]);
  let app = root.join("app");
  let typecheck = Typecheck::beside(&app).checker(Some(checker));
  let summary = snapfire_fsr_cli::test::run(&app, &Options::beside(&app), &typecheck, None).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!((summary.passed, summary.failed), (2, 0), "{summary}");
}

/// DEFECTS 1.336.
#[test]
fn a_middleware_and_a_theme_are_type_checked_though_no_test_imports_them() {
  let Some(checker) = checker("a_middleware_and_a_theme_are_type_checked_though_no_test_imports_them") else { return };
  let middleware = "import type { MiddlewareCtx } from \"@snapfire/fsr/host\";\n\nexport async function middleware({ request, next }: MiddlewareCtx) {\n  if (request.nope === \"x\") {\n    return next(\"/x\");\n  }\n  return next();\n}\n";
  let theme = "import type { ThemeCtx } from \"@snapfire/fsr/host\";\n\nexport function theme({ theme }: ThemeCtx) {\n  return { name: theme.missing };\n}\n";
  let root = project("typed-middleware", &[("middleware.ts", middleware), ("theme.ts", theme)]);
  let found = diagnostics(&root, &checker);
  assert!(found.iter().any(|d| d.contains("middleware.ts") && d.contains("nope")), "the checker did not read middleware.ts: {found:?}");
  assert!(found.iter().any(|d| d.contains("theme.ts") && d.contains("missing")), "the checker did not read theme.ts: {found:?}");
}

/// DEFECTS 1.319: a module the import map names by a path, in the vendor tree and not in the vendor manifest, is typed from the declaration beside its file.
#[test]
fn a_module_the_import_map_names_by_a_path_typechecks_against_the_declaration_beside_its_file() {
  let Some(checker) = checker("a_module_the_import_map_names_by_a_path_typechecks_against_the_declaration_beside_its_file") else { return };
  let map = "{ \"imports\": { \"@snapfire/fsr/client\": \"/static/js/fsr/index.js\", \"excsn/sun-ui\": \"/static/js/vendor/excsn/sun-ui/index.min.js\", \"excsn/sun-ui/alert\": \"/static/js/vendor/excsn/sun-ui/core/alert.min.js\" } }";
  let module = "import { alert } from \"excsn/sun-ui\";\nimport { show } from \"excsn/sun-ui/alert\";\n\nexport function saved(): void {\n  show(\"saved\");\n  alert.show(\"saved\");\n  show(1);\n}\n";
  let root = project(
    "typed-disk-module",
    &[
      ("importmap.json", map),
      ("vendor/excsn/sun-ui/index.min.js", "export * as alert from \"./core/alert.js\";\n"),
      ("vendor/excsn/sun-ui/index.d.ts", "export * as alert from \"./core/alert.js\";\n"),
      ("vendor/excsn/sun-ui/core/alert.min.js", "export function show(text) {}\n"),
      ("vendor/excsn/sun-ui/core/alert.d.ts", "export declare function show(text: string): void;\n"),
      ("src/saved.ts", module),
    ],
  );
  let errors = diagnostics(&root, &checker);
  assert!(errors.iter().any(|e| e.starts_with("src/saved.ts(7,") && e.contains("TS2345")), "the call with a number is refused by the declaration:\n{errors:#?}");
  assert_eq!(errors.len(), 1, "{errors:#?}");
}
