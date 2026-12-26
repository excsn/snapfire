//! The context types an application writes against are declared once, in the generated host module, from the tables of the context's fields and of the kinds of body. The typed tests run the real checker; when no checker is built, each says so on the terminal and passes.

use std::path::{Path, PathBuf};

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::typecheck::Typecheck;
use snapfire_fsr_cli::{build, check, Options};
use snapfire_fsr_core::context::{ctx_members, BodyKind, ContextField};
use snapfire_fsr_test_internal::Scratch;

const AUTHORING: &str = include_str!("../embedded/authoring/index.d.ts");

fn generated(tag: &str, file: &str) -> String {
  let root = Scratch::new(tag);
  create(root.path(), NewOptions::default().fetch(false)).unwrap();
  let app = root.join(Path::new("app"));
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("{e}"));
  built.files.iter().find(|(name, _)| name == file).map(|(_, text)| text.clone()).unwrap_or_else(|| panic!("no {file}"))
}

#[test]
fn the_mock_a_test_writes_declares_what_the_tables_say_a_test_may_set() {
  let testing = generated("context-types-mock", "generated/testing.ts");
  let declared = testing.split("export interface Mock<Input = void> {\n").nth(1).and_then(|rest| rest.split("\n}\n").next()).expect("a Mock interface");
  let mut keys: Vec<&str> = declared.lines().filter(|line| line.starts_with("  ") && !line.trim_start().starts_with("/**")).filter_map(|line| line.trim_start().split(['?', ':']).next()).collect();
  keys.sort_unstable();
  let mut set: Vec<&str> = ContextField::ALL.iter().filter(|field| field.mocked()).map(|field| field.name()).chain(BodyKind::mocked().iter().map(|extra| extra.name)).collect();
  set.sort_unstable();
  assert_eq!(keys, set);
}

fn host_module(tag: &str) -> String {
  let root = Scratch::new(tag);
  create(root.path(), NewOptions::default().fetch(false)).unwrap();
  let app = root.join(Path::new("app"));
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("{e}"));
  built.files.iter().find(|(name, _)| name == "generated/host.ts").map(|(_, text)| text.clone()).expect("a generated/host.ts")
}

#[test]
fn the_generated_ctx_declares_the_fields_of_the_table() {
  let host = host_module("context-types-ctx");
  let declared = format!("export interface Ctx<P extends keyof Routes = keyof Routes> {{\n{}}}\n", ctx_members());
  assert!(host.contains(&declared), "{host}");
}

#[test]
fn the_host_module_declares_the_context_type_of_every_kind_of_body() {
  let host = host_module("context-types-kinds");
  for kind in BodyKind::ALL {
    assert!(host.contains(&format!("export interface {}<", kind.ctx())) || host.contains(&format!("export interface {} extends", kind.ctx())), "no `{}` for {}:\n{host}", kind.ctx(), kind.label());
    if let Some(extra) = kind.extra() {
      let declared = host.split(&format!("export interface {}", kind.ctx())).nth(1).and_then(|rest| rest.split("\n}\n").next()).unwrap_or_default();
      assert!(declared.contains(&format!("\n  {}: {};", extra.name, extra.ty.typescript())), "`{}` in {}: {declared}", extra.name, kind.ctx());
    }
  }
  assert!(host.contains("export interface ThemeCtx extends Ctx {\n  theme: RouteTheme;\n}\n"), "{host}");
}

#[test]
fn the_authoring_module_declares_no_context_and_no_action_of_its_own() {
  for declaration in ["export interface Ctx", "export interface ActionCtx", "export function action"] {
    assert!(!AUTHORING.contains(declaration), "the authoring module declares `{declaration}`");
  }
  let host = host_module("context-types-action");
  assert!(!host.contains("action as declare"), "{host}");
  assert!(host.contains("export function action<"), "{host}");
}

const LOADER: &str = "import type { Ctx, DataOf, MetaCtx } from \"@snapfire/fsr/host\";\n\nexport async function load(_ctx: Ctx<\"/\">) {\n  return { greeting: \"x\" };\n}\n\nexport const meta = ({ data, locale }: MetaCtx<DataOf<typeof load>, \"/\">) => ({ title: data.greeting + locale.toUpperCase() });\n";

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

/// What the checker says of a new application with `files` written into it.
fn diagnostics(tag: &str, files: &[(&str, &str)], checker: &Path) -> Vec<String> {
  let root = Scratch::new(tag);
  create(root.path(), NewOptions::default().fetch(false)).unwrap();
  for (path, text) in files {
    root.write(Path::new("app").join(path), text);
  }
  let app = root.join(Path::new("app"));
  let typecheck = Typecheck::beside(&app).checker(Some(checker.to_path_buf()));
  let (_, checked) = check(&app, &Options::beside(&app), &typecheck, |_| {}).unwrap_or_else(|e| panic!("{e}"));
  checked.expect("the checker ran").diagnostics.iter().map(|d| d.to_string()).collect()
}

#[test]
fn a_meta_a_store_and_a_defaults_read_the_whole_context_beside_their_data() {
  let Some(checker) = checker("a_meta_a_store_and_a_defaults_read_the_whole_context_beside_their_data") else { return };
  let loader = "import type { Ctx, DataOf, DefaultsCtx, MetaCtx, StoreCtx } from \"@snapfire/fsr/host\";\n\nexport async function load(_ctx: Ctx<\"/\">) {\n  return { greeting: \"x\" };\n}\n\nexport const meta = ({ data, locale }: MetaCtx<DataOf<typeof load>, \"/\">) => ({ title: data.greeting + locale.toUpperCase() });\n\nexport const store = ({ data, locale }: StoreCtx<DataOf<typeof load>, \"/\">) => ({ who: data.greeting + locale.toUpperCase() });\n\nexport const defaults = ({ data, origin }: DefaultsCtx<DataOf<typeof load>, \"/\">) => ({ tone: data.greeting + (origin ?? \"\") });\n";
  let errors = diagnostics("context-types-data", &[("routes/page.loader.ts", loader)], &checker);
  assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn a_test_passes_a_meta_the_context_it_made_with_the_data() {
  let Some(checker) = checker("a_test_passes_a_meta_the_context_it_made_with_the_data") else { return };
  let test = |call: &str| format!("import {{ load, meta }} from \"@routes/page.loader\";\nimport {{ ctx, expect, test }} from \"@snapfire/fsr/testing\";\n\ntest(\"the title carries the locale\", async () => {{\n  const c = ctx<void, \"/\">({{ locale: \"fr\" }});\n  const data = await load(c);\n  const head = {call};\n  expect(head.title).toEqual(\"xFR\");\n}});\n");
  let errors = diagnostics("context-types-spread", &[("routes/page.loader.ts", LOADER), ("tests/home.test.ts", &test("meta({ ...c, data })"))], &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  let errors = diagnostics("context-types-data-alone", &[("routes/page.loader.ts", LOADER), ("tests/home.test.ts", &test("meta({ data })"))], &checker);
  assert!(errors.iter().any(|e| e.contains("tests/home.test.ts(7,") && e.contains("is missing the following properties from type 'MetaCtx<")), "{errors:#?}");
}

#[test]
fn a_handler_reads_its_input_beside_its_params() {
  let Some(checker) = checker("a_handler_reads_its_input_beside_its_params") else { return };
  let route = "import type { HandlerCtx } from \"@snapfire/fsr/host\";\n\ninterface Order {\n  qty: number;\n}\n\nexport async function POST({ input, params }: HandlerCtx<Order, \"/api/thing/{id}\">) {\n  return { id: params.id, qty: input.qty };\n}\n";
  let errors = diagnostics("context-types-handler", &[("routes/api/thing/[id]/route.ts", route)], &checker);
  assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn an_action_has_no_params_or_query_and_a_middleware_has_no_params() {
  let Some(checker) = checker("an_action_has_no_params_or_query_and_a_middleware_has_no_params") else { return };
  let probe = "import type { ActionCtx, MiddlewareCtx } from \"@snapfire/fsr/host\";\n\nexport function actionParams(ctx: ActionCtx<void>) {\n  return ctx.params;\n}\n\nexport function actionQuery(ctx: ActionCtx<void>) {\n  return ctx.query;\n}\n\nexport function middlewareParams(ctx: MiddlewareCtx) {\n  return ctx.params;\n}\n\nexport function middlewareQuery(ctx: MiddlewareCtx) {\n  return ctx.query;\n}\n";
  let errors = diagnostics("context-types-without", &[("src/probe.ts", probe)], &checker);
  let refused: Vec<bool> = [4, 8, 12, 16].iter().map(|line| errors.iter().any(|e| e.contains(&format!("src/probe.ts({line},")) && e.contains("TS2339"))).collect();
  assert_eq!(refused, [true, true, true, false], "{errors:#?}");
}

/// DEFECTS 1.358.
#[test]
fn a_head_element_takes_a_number_or_a_boolean_for_an_attribute() {
  let Some(checker) = checker("a_head_element_takes_a_number_or_a_boolean_for_an_attribute") else { return };
  let loader = "import type { Ctx, HeadEl } from \"@snapfire/fsr/host\";\n\nexport async function load(_ctx: Ctx<\"/\">) {\n  return { greeting: \"x\" };\n}\n\nconst icon: HeadEl = { tag: \"link\", rel: \"icon\", href: \"/i.png\", sizes: 32, crossorigin: true, disabled: false };\n\nexport const meta = () => ({ title: \"t\", head: [icon] });\n";
  let errors = diagnostics("context-types-head", &[("routes/page.loader.ts", loader)], &checker);
  assert!(errors.is_empty(), "{errors:#?}");
}

/// DEFECTS 1.357.
#[test]
fn what_a_meta_returns_is_declared_once() {
  let Some(checker) = checker("what_a_meta_returns_is_declared_once") else { return };
  let written = format!("{}{}", generated("context-types-meta-head", "generated/head.ts"), generated("context-types-meta-host", "generated/host.ts"));
  assert_eq!(written.matches("\n  description?: string;\n").count(), 1, "the shape of a meta's answer is written once");
  assert!(!written.contains("MetaOf"), "{written}");
  let probe = "import { fromNextMetadata } from \"@snapfire/fsr/head\";\nimport type { Meta } from \"@snapfire/fsr/host\";\n\nconst bare: Meta = { title: \"t\" };\nconst converted: Meta = fromNextMetadata({ title: \"t\" });\n\nexport const described = (): Meta => ({ ...bare, head: [...fromNextMetadata({ description: \"d\" }).head] });\n\nexport const lost = converted.head.length;\n";
  let errors = diagnostics("context-types-meta-typed", &[("src/probe.ts", probe)], &checker);
  assert_eq!(errors.len(), 1, "{errors:#?}");
  assert!(errors[0].contains("src/probe.ts(9,") && errors[0].contains("'converted.head' is possibly 'undefined'"), "a `Meta` may have no head and what `fromNextMetadata` answers always has one: {errors:#?}");
}

/// GAPS 9.100.
#[test]
fn a_body_reads_headers_and_cookies_and_writes_the_response_as_the_types_say() {
  let Some(checker) = checker("a_body_reads_headers_and_cookies_and_writes_the_response_as_the_types_say") else { return };
  let probe = "import type { ActionCtx, Ctx, MiddlewareCtx } from \"@snapfire/fsr/host\";\n\nexport function reads(ctx: Ctx) {\n  const agent: string | null = ctx.headers.get(\"user-agent\");\n  const theme: string = ctx.cookies.get(\"theme\")?.value ?? \"light\";\n  ctx.response.headers.set(\"cache-control\", \"no-store\");\n  return { agent, theme, sent: ctx.headers.has(\"dnt\"), all: ctx.cookies.getAll().map((cookie) => cookie.name) };\n}\n\nexport function writes(ctx: ActionCtx<void>) {\n  ctx.cookies.set(\"theme\", \"dark\");\n  ctx.cookies.set({ name: \"theme\", value: \"dark\", maxAge: 60, sameSite: \"strict\", httpOnly: false });\n  ctx.cookies.delete(\"theme\");\n}\n\nexport function wrong(ctx: ActionCtx<void>) {\n  ctx.cookies.set({ name: \"theme\", value: \"dark\", sameSite: \"loose\" });\n}\n\nexport function middlewareResponse(ctx: MiddlewareCtx) {\n  return ctx.response;\n}\n";
  let errors = diagnostics("context-types-exchange", &[("src/probe.ts", probe)], &checker);
  let at = |line: u32| errors.iter().any(|e| e.contains(&format!("src/probe.ts({line},")));
  assert!(at(17) && at(21), "a `sameSite` that is no choice and a middleware's `response` are type errors: {errors:#?}");
  assert_eq!(errors.iter().filter(|e| e.contains("src/probe.ts(")).count(), 2, "{errors:#?}");
}
