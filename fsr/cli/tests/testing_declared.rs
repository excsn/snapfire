//! What the generated testing module declares is what `fsr test` takes: each body test here is type-checked by the real checker and run. When no checker is built, each test says so on the terminal and passes.

use std::path::{Path, PathBuf};

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::test::Summary;
use snapfire_fsr_cli::typecheck::Typecheck;
use snapfire_fsr_cli::{check, test, Options};
use snapfire_fsr_test_internal::Scratch;

const LOADER: &str = "import { fail } from \"@snapfire/fsr/host\";\nimport type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ query }: Ctx<\"/\">) {\n  if (query.broken) fail(\"invalid\", \"it is broken\");\n  return { greeting: \"x\", open: 2 };\n}\n";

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

/// A new application whose one body test is `source`.
fn written(tag: &str, source: &str) -> (Scratch, PathBuf) {
  written_beside(tag, source, &[])
}

/// A new application whose one body test is `source`, with `files` written into it.
fn written_beside(tag: &str, source: &str, files: &[(&str, &str)]) -> (Scratch, PathBuf) {
  let root = Scratch::new(tag);
  create(root.path(), NewOptions::default().fetch(false)).unwrap();
  root.write(Path::new("app/routes/page.loader.ts"), LOADER);
  root.write(Path::new("app/tests/page.test.ts"), source);
  for (path, text) in files {
    root.write(Path::new("app").join(path), text);
  }
  let app = root.join(Path::new("app"));
  (root, app)
}

fn diagnostics(app: &Path, checker: &Path) -> Vec<String> {
  let typecheck = Typecheck::beside(app).checker(Some(checker.to_path_buf()));
  let (_, checked) = check(app, &Options::beside(app), &typecheck, |_| {}).unwrap_or_else(|e| panic!("{e}"));
  checked.expect("the checker ran").diagnostics.iter().map(|d| d.to_string()).collect()
}

/// What the checker says of a new application whose one body test is `source` and what running that test answers.
fn judged(tag: &str, source: &str, checker: &Path) -> (Vec<String>, Summary) {
  let (_root, app) = written(tag, source);
  let errors = diagnostics(&app, checker);
  let summary = test::run(&app, &Options::beside(&app), &Typecheck::default(), None).unwrap_or_else(|e| panic!("{e}"));
  (errors, summary)
}

/// DEFECTS 1.341.
#[test]
fn every_modifier_a_test_and_a_describe_take_and_mock_restore_are_declared() {
  let Some(checker) = checker("every_modifier_a_test_and_a_describe_take_and_mock_restore_are_declared") else { return };
  let source = "import { load } from \"@routes/page.loader\";\nimport { ctx, describe, expect, fn, test } from \"@snapfire/fsr/testing\";\n\nconst list = fn(() => [1]);\n\ndescribe.concurrent(\"side by side\", () => {\n  test.sequential(\"one after another\", async () => {\n    const data = await load(ctx({}));\n    expect(data.open).toEqual(2);\n    list.mockRestore();\n  });\n});\n\ndescribe.sequential(\"in turn\", () => {\n  test.concurrent(\"at once\", async () => {\n    const data = await load(ctx({}));\n    expect(data.open).toEqual(2);\n  });\n  test.concurrent.skip(\"left out\", async () => {\n    const data = await load(ctx({}));\n    expect(data.open).toEqual(3);\n  });\n});\n";
  let (errors, summary) = judged("testing-declared-modifiers", source, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  assert_eq!((summary.passed, summary.failed, summary.skipped), (2, 0, 1), "{summary}");
}

/// The imports of a body test that uses `helpers` of the testing module.
fn head(helpers: &str) -> String {
  format!("import {{ load }} from \"@routes/page.loader\";\nimport {{ {helpers} }} from \"@snapfire/fsr/testing\";\n\n")
}

/// DEFECTS 1.342.
#[test]
fn a_mock_function_takes_mock_clear_and_mock_reset_where_it_is_declared() {
  let Some(checker) = checker("a_mock_function_takes_mock_clear_and_mock_reset_where_it_is_declared") else { return };
  let source = format!("{}const list = fn(() => [1]).mockClear();\n\ntest(\"a cleared mock function has no calls\", async () => {{\n  const data = await load(ctx({{}}));\n  assert.ok(data.open === 2);\n  const inner = fn(() => 2).mockReturnValue(3).mockReset();\n  expect(list).toHaveBeenCalledTimes(0);\n  expect(inner).toHaveBeenCalledTimes(0);\n}});\n", head("assert, ctx, expect, fn, test"));
  let (errors, summary) = judged("testing-declared-chained-clear", &source, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
}

/// DEFECTS 1.342.
#[test]
fn a_message_held_in_a_name_leads_the_report_of_a_failed_expectation() {
  let Some(checker) = checker("a_message_held_in_a_name_leads_the_report_of_a_failed_expectation") else { return };
  let source = format!("{}const why = \"the count of open ones\";\n\ntest(\"a name of the file\", async () => {{\n  const data = await load(ctx({{}}));\n  expect(data.open, why).toEqual(3);\n}});\n\ntest(\"a name of the test\", async () => {{\n  const data = await load(ctx({{}}));\n  const local = `open is ${{data.open}}`;\n  expect(data.open, local).toEqual(3);\n}});\n", head("ctx, expect, test"));
  let (errors, summary) = judged("testing-declared-message-name", &source, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  assert_eq!((summary.passed, summary.failed), (0, 2), "{summary}");
  let report = summary.lines.join("\n");
  assert!(report.contains("the count of open ones\n    expect(received).toEqual(expected)"), "{report}");
  assert!(report.contains("open is 2\n    expect(received).toEqual(expected)"), "{report}");
}

/// DEFECTS 1.342.
#[test]
fn to_throw_is_declared_after_rejects_alone() {
  let Some(checker) = checker("to_throw_is_declared_after_rejects_alone") else { return };
  let source = format!("{}test(\"a failed run names its kind\", async () => {{\n  await expect(load(ctx({{ query: {{ broken: \"1\" }} }}))).rejects.toThrow(\"invalid\");\n  await expect(load(ctx({{ query: {{ broken: \"1\" }} }}))).rejects.not.toThrowError(\"forbidden\");\n}});\n", head("ctx, expect, test"));
  let (errors, summary) = judged("testing-declared-throw-after-rejects", &source, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  let source = format!("{}test(\"a value is not a failed run\", async () => {{\n  expect(1).toThrow();\n  expect(1).not.toThrowError(\"x\");\n  await expect(load(ctx({{}}))).resolves.toThrow();\n}});\n", head("ctx, expect, test"));
  let (_root, app) = written("testing-declared-throw-elsewhere", &source);
  let errors = diagnostics(&app, &checker);
  let refused: Vec<bool> = [5, 6, 7].iter().map(|line| errors.iter().any(|e| e.contains(&format!("tests/page.test.ts({line},")) && e.contains("TS2339"))).collect();
  assert_eq!(refused, [true, true, true], "{errors:#?}");
}

/// DEFECTS 1.375.
#[test]
fn assert_match_takes_its_message_as_any_value() {
  let Some(checker) = checker("assert_match_takes_its_message_as_any_value") else { return };
  let source = format!("{}test(\"a template says why\", async () => {{\n  const data = await load(ctx({{}}));\n  const why = `the greeting is ${{data.greeting}}`;\n  assert.match(data.greeting, /y/, why);\n}});\n\ntest(\"a template in place says why\", async () => {{\n  const data = await load(ctx({{}}));\n  assert.match(data.greeting, \"y\", `open is ${{data.open}}`);\n}});\n", head("assert, ctx, test"));
  let (errors, summary) = judged("testing-declared-match-message", &source, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  assert_eq!((summary.passed, summary.failed), (0, 2), "{summary}");
  let report = summary.lines.join("\n");
  assert!(report.contains("the greeting is x\n    expect(received).toMatch(expected)"), "{report}");
  assert!(report.contains("open is 2\n    expect(received).toMatch(expected)"), "{report}");
}

/// DEFECTS 1.376.
#[test]
fn an_assertion_with_no_run_is_refused_by_the_name_it_was_written_with() {
  for (method, others) in [("throws", "`assert.throws` takes a run"), ("rejects", "`assert.rejects` takes a run")] {
    let source = format!("{}test(\"nothing to run\", async () => {{\n  await assert.{method}();\n}});\n", head("assert, test"));
    let (_root, app) = written(&format!("testing-declared-no-run-{method}"), &source);
    let refused = test::run(&app, &Options::beside(&app), &Typecheck::default(), None).map(|summary| summary.to_string()).unwrap_or_else(|e| e.to_string());
    assert!(refused.contains(others), "{refused}");
  }
  let source = format!("{}test(\"no such assertion\", async () => {{\n  assert.deepEqual(1, 1);\n}});\n", head("assert, test"));
  let (_root, app) = written("testing-declared-no-such-assertion", &source);
  let refused = test::run(&app, &Options::beside(&app), &Typecheck::default(), None).map(|summary| summary.to_string()).unwrap_or_else(|e| e.to_string());
  assert!(refused.contains("`assert.deepEqual`; the assertions are `ok`, `equal`, `match`, `rejects` and `throws`"), "{refused}");
}

/// DEFECTS 1.343.
#[test]
fn expect_any_tells_apart_every_type_it_is_declared_to_take() {
  let Some(checker) = checker("expect_any_tells_apart_every_type_it_is_declared_to_take") else { return };
  let source = format!("{}test(\"each built-in type is told apart\", async () => {{\n  const data = await load(ctx({{}}));\n  const made = {{ when: new Date(0), byId: new Map([[\"a\", 1]]), seen: new Set([1]), wrong: new Error(\"no\"), like: /x/i, list: [1], text: data.greeting }};\n  expect(made).toEqual({{ when: expect.any(Date), byId: expect.any(Map), seen: expect.any(Set), wrong: expect.any(Error), like: expect.any(RegExp), list: expect.any(Array), text: expect.any(String) }});\n  expect(made.when).toEqual(expect.any(Object));\n  expect(made.seen).not.toEqual(expect.any(Array));\n  expect(made.list).not.toEqual(expect.any(Set));\n  expect(made.text).not.toEqual(expect.any(Date));\n  expect(made.byId).not.toEqual(expect.any(Error));\n}});\n", head("ctx, expect, test"));
  let (errors, summary) = judged("testing-declared-any", &source, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  let source = format!("{}test(\"a type the value model does not tell apart\", async () => {{\n  expect(1).toEqual(expect.any(Promise));\n}});\n", head("expect, test"));
  let (_root, app) = written("testing-declared-any-other", &source);
  let errors = diagnostics(&app, &checker);
  assert!(errors.iter().any(|e| e.contains("tests/page.test.ts(5,") && e.contains("TS2345")), "{errors:#?}");
  let refused = test::run(&app, &Options::beside(&app), &Typecheck::default(), None).map(|summary| summary.to_string()).unwrap_or_else(|e| e.to_string());
  assert!(refused.contains("`expect.any(Promise)`; a body test tells apart `String`, `Number`, `BigInt`, `Boolean`, `Array`, `Object`, `Date`, `Map`, `Set`, `Error` and `RegExp`"), "{refused}");
}

/// DEFECTS 1.372.
#[test]
fn not_resolves_and_rejects_are_taken_in_the_order_the_type_gives_them() {
  let Some(checker) = checker("not_resolves_and_rejects_are_taken_in_the_order_the_type_gives_them") else { return };
  let source = format!("{}test(\"each form the type has\", async () => {{\n  expect(1).not.toBe(2);\n  await expect(load(ctx({{}}))).resolves.toMatchObject({{ open: 2 }});\n  await expect(load(ctx({{}}))).resolves.not.toBeNull();\n  await expect(load(ctx({{ query: {{ broken: \"1\" }} }}))).rejects.toMatchObject({{ kind: \"invalid\" }});\n  await expect(load(ctx({{ query: {{ broken: \"1\" }} }}))).rejects.not.toMatchObject({{ kind: \"forbidden\" }});\n}});\n", head("ctx, expect, test"));
  let (errors, summary) = judged("testing-declared-chain", &source, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  for (tag, chain) in [("twice", "expect(1).not.not.toBe(1)"), ("before", "await expect(load(ctx({}))).not.resolves.toBeNull()"), ("both", "await expect(load(ctx({}))).resolves.rejects.toBeNull()"), ("again", "await expect(load(ctx({}))).resolves.resolves.toBeNull()")] {
    let source = format!("{}test(\"a form the type lacks\", async () => {{\n  {chain};\n}});\n", head("ctx, expect, test"));
    let (_root, app) = written(&format!("testing-declared-chain-{tag}"), &source);
    let errors = diagnostics(&app, &checker);
    assert!(errors.iter().any(|e| e.contains("tests/page.test.ts(5,") && e.contains("TS2339")), "{chain}: {errors:#?}");
    let refused = test::run(&app, &Options::beside(&app), &Typecheck::default(), None).map(|summary| summary.to_string()).unwrap_or_else(|e| e.to_string());
    assert!(refused.contains("an expectation takes `.resolves` or `.rejects` once and `.not` once after it"), "{chain}: {refused}");
  }
}

/// DEFECTS 1.345.
#[test]
fn a_middleware_reads_the_site_and_hands_its_request_to_next_and_a_test_sets_a_method_and_a_path() {
  let Some(checker) = checker("a_middleware_reads_the_site_and_hands_its_request_to_next_and_a_test_sets_a_method_and_a_path") else { return };
  let middleware = "import type { MiddlewareCtx } from \"@snapfire/fsr/host\";\n\nexport async function middleware({ request, next }: MiddlewareCtx) {\n  if (request.site === \"blog\") return next(`/blog${request.path}${request.search}`);\n  return next(request);\n}\n";
  let source = "import { middleware } from \"../middleware\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"a request with a method and a path\", async () => {\n  const c = ctx({ request: { method: \"GET\", path: \"/shop\" } });\n  await middleware(c);\n  expect(c.trace.next).toEqual([\"/shop\"]);\n  const mounted = ctx({ request: { method: \"GET\", path: \"/post\", search: \"?p=2\", site: \"blog\", headers: { accept: \"text/html\" } } });\n  await middleware(mounted);\n  expect(mounted.trace.next).toEqual([\"/blog/post?p=2\"]);\n});\n";
  let (_root, app) = written_beside("testing-declared-request-line", source, &[("middleware.ts", middleware)]);
  let errors = diagnostics(&app, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  let summary = test::run(&app, &Options::beside(&app), &Typecheck::default(), None).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
}

/// DEFECTS 1.346.
#[test]
fn a_loader_imports_local_offset_from_the_host_time_module() {
  let Some(checker) = checker("a_loader_imports_local_offset_from_the_host_time_module") else { return };
  let loader = "import { localOffset } from \"@snapfire/fsr/host/time\";\n\nexport async function load() {\n  return { behind: localOffset(0) };\n}\n";
  let page = "export default function Zone({ behind }: { behind: number }) {\n  return <p>{behind}</p>;\n}\n";
  let source = "import { load } from \"@routes/zone/page.loader\";\nimport { expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the offset is a number of minutes\", async () => {\n  const data = await load();\n  expect(data.behind).toBeTypeOf(\"number\");\n});\n";
  let (_root, app) = written_beside("testing-declared-local-offset", source, &[("routes/zone/page.loader.ts", loader), ("routes/zone/page.tsx", page)]);
  let errors = diagnostics(&app, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  let summary = test::run(&app, &Options::beside(&app), &Typecheck::default(), None).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
}

/// DEFECTS 1.391.
#[test]
fn a_call_that_declares_nothing_is_refused_with_every_declaration_a_test_file_takes() {
  let source = format!("{}setup();\n\ntest(\"runs\", async () => {{\n  expect(1).toEqual(1);\n}});\n", head("expect, test"));
  let (_root, app) = written("testing-declared-declarations", &source);
  let refused = test::run(&app, &Options::beside(&app), &Typecheck::default(), None).map(|summary| summary.to_string()).unwrap_or_else(|e| e.to_string());
  for declaration in snapfire_fsr_core::testing::Declaration::ALL {
    assert!(refused.contains(&format!("`{}`", declaration.name())), "{}: {refused}", declaration.name());
  }
}

/// DEFECTS 1.373.
#[test]
fn expect_not_takes_the_four_helpers_its_type_declares_and_no_other() {
  let Some(checker) = checker("expect_not_takes_the_four_helpers_its_type_declares_and_no_other") else { return };
  let source = format!("{}test(\"each form the type has\", async () => {{\n  const data = await load(ctx({{}}));\n  expect(data).toEqual(expect.not.objectContaining({{ open: 3 }}));\n  expect([1, 2]).toEqual(expect.not.arrayContaining([3]));\n  expect(data.greeting).toEqual(expect.not.stringContaining(\"y\"));\n  expect(data.greeting).toEqual(expect.not.stringMatching(/y/));\n}});\n", head("ctx, expect, test"));
  let (errors, summary) = judged("testing-declared-not-helpers", &source, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  for (tag, helper) in [("any", "expect.not.any(String)"), ("anything", "expect.not.anything()"), ("close", "expect.not.closeTo(1)")] {
    let source = format!("{}test(\"a form the type lacks\", async () => {{\n  expect(1).toEqual({helper});\n}});\n", head("expect, test"));
    let (_root, app) = written(&format!("testing-declared-not-{tag}"), &source);
    let errors = diagnostics(&app, &checker);
    assert!(errors.iter().any(|e| e.contains("tests/page.test.ts(5,") && e.contains("TS2339")), "{helper}: {errors:#?}");
    let refused = test::run(&app, &Options::beside(&app), &Typecheck::default(), None).map(|summary| summary.to_string()).unwrap_or_else(|e| e.to_string());
    assert!(refused.contains("`expect.not` takes `objectContaining`, `arrayContaining`, `stringContaining` and `stringMatching`"), "{helper}: {refused}");
  }
}

/// DEFECTS 1.381.
#[test]
fn a_helper_imported_under_another_name_is_the_helper_it_names() {
  let Some(checker) = checker("a_helper_imported_under_another_name_is_the_helper_it_names") else { return };
  let source = "import { load } from \"@routes/page.loader\";\nimport { assert as must, ctx as context, describe as group, expect as check, fn as mock, test as scenario } from \"@snapfire/fsr/testing\";\n\nconst list = mock(() => [1]);\n\ngroup(\"aliased\", () => {\n  scenario(\"every helper under another name\", async () => {\n    const c = context({});\n    const data = await load(c);\n    check(data.open).toEqual(2);\n    check(data).toEqual(check.objectContaining({ open: check.any(Number) }));\n    must.equal(data.open, 2);\n    check(list).toHaveBeenCalledTimes(0);\n    await check(load(context({ query: { broken: \"1\" } }))).rejects.toThrow(\"invalid\");\n  });\n});\n";
  let (errors, summary) = judged("testing-declared-aliased", source, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
}

const TITLED: &str = "import type { Ctx, DataOf, MetaCtx } from \"@snapfire/fsr/host\";\n\nexport async function load(_ctx: Ctx<\"/m\">) {\n  return { greeting: \"x\" };\n}\n\nexport const meta = ({ data, locale }: MetaCtx<DataOf<typeof load>, \"/m\">) => ({ title: `${data.greeting} in ${locale}` });\n";

const TITLED_PAGE: &str = "export default function M({ greeting }: { greeting: string }) {\n  return <p>{greeting}</p>;\n}\n";

/// DEFECTS 1.370.
#[test]
fn a_meta_is_called_with_its_argument_however_the_test_writes_it() {
  let Some(checker) = checker("a_meta_is_called_with_its_argument_however_the_test_writes_it") else { return };
  let source = "import { load, meta } from \"@routes/m/page.loader\";\nimport { beforeEach, ctx, expect, test } from \"@snapfire/fsr/testing\";\n\nconst withData = (c: Parameters<typeof meta>[0], greeting: string) => ({ ...c, data: { greeting } });\n\nlet c: Parameters<typeof load>[0] & ReturnType<typeof ctx>;\nlet held: Parameters<typeof meta>[0];\n\nbeforeEach(() => {\n  c = ctx<void, \"/m\">({ locale: \"fr\" });\n  held = { ...c, data: { greeting: \"hook\" } };\n});\n\ntest(\"a literal\", async () => {\n  const data = await load(c);\n  const head = meta({ ...c, data });\n  expect(head.title).toEqual(\"x in fr\");\n});\n\ntest(\"a variable\", async () => {\n  const data = await load(c);\n  const arg = { ...c, data };\n  const head = meta(arg);\n  expect(head.title).toEqual(\"x in fr\");\n});\n\ntest(\"one a hook assigned\", async () => {\n  const head = meta(held);\n  expect(head.title).toEqual(\"hook in fr\");\n});\n\ntest(\"one a helper returns\", async () => {\n  const head = meta(withData(held, \"helper\"));\n  expect(head.title).toEqual(\"helper in fr\");\n});\n\ntest(\"a field that differs from the context is refused\", async () => {\n  const head = meta({ ...held, locale: \"de\" });\n  expect(head.title).toEqual(\"hook in de\");\n});\n";
  let (_root, app) = written_beside("testing-declared-meta-arg", source, &[("routes/m/page.loader.ts", TITLED), ("routes/m/page.tsx", TITLED_PAGE)]);
  let errors = diagnostics(&app, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  let summary = test::run(&app, &Options::beside(&app), &Typecheck::default(), None).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!((summary.passed, summary.failed), (4, 1), "{summary}");
  let report = summary.to_string();
  assert!(report.contains("a field that differs from the context is refused ... FAILED") && report.contains("`locale`"), "{report}");
}
