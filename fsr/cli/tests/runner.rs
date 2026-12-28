use std::path::PathBuf;

use snapfire_fsr_cli::{test, Options};

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn app(files: &[(&str, &str)]) -> PathBuf {
  snapfire_fsr_test_internal::use_build_tools();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-runner-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  let dir = root.join("app");
  std::fs::create_dir_all(dir.join("routes")).unwrap();
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::write(root.join("config/fsr.common.toml"), "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"runner-test-key\"\nttl = \"1h\"\n").unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js"}}"#).unwrap();
  for (name, source) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

#[test]
fn a_body_test_runs_a_loader_over_the_module_constant_it_imports() {
  let dir = app(&[
    ("src/items.ts", "export const items: string[] = [\"a\", \"b\"];\n"),
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "import { items } from \"@src/items\";\n\nexport async function load() {\n  return { items, count: items.length };\n}\n\nexport const meta = ({ data }: { data: { count: number } }) => ({ title: `${data.count} items` });\n"),
    ("tests/page.test.ts", "import { load, meta } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the loader reads the constant\", async () => {\n  const c = ctx({});\n  const data = await load(c);\n  expect(data.items).toEqual([\"a\", \"b\"]);\n  const described = meta({ data });\n  expect(described.title).toEqual(\"2 items\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 1, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.333.
#[test]
fn a_body_test_calls_a_meta_that_takes_no_parameter() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "export async function load() {\n  return { open: 2 };\n}\n\nexport const meta = () => ({ title: \"Live Giveaways\" });\n"),
    ("tests/page.test.ts", "import { load, meta } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the page is titled with no context bound\", async () => {\n  const head = meta();\n  expect(head.title).toEqual(\"Live Giveaways\");\n});\n\ntest(\"the page is titled under a bound context\", async () => {\n  const c = ctx({});\n  await load(c);\n  const head = meta();\n  expect(head.title).toEqual(\"Live Giveaways\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (2, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.340.
#[test]
fn a_failed_assert_ok_and_assert_equal_lead_their_report_with_the_message() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "export async function load() {\n  return { open: 2 };\n}\n"),
    ("tests/page.test.ts", "import { load } from \"@routes/page.loader\";\nimport { assert, ctx, test } from \"@snapfire/fsr/testing\";\n\ntest(\"ok says why\", async () => {\n  const data = await load(ctx({}));\n  assert.ok(data.open === 3, \"three are open\");\n});\n\ntest(\"equal says why\", async () => {\n  const data = await load(ctx({}));\n  assert.equal(data.open, 3, \"the count of open ones\");\n});\n\ntest(\"a passing one says nothing\", async () => {\n  const data = await load(ctx({}));\n  assert.ok(data.open === 2, \"two are open\");\n  assert.equal(data.open, 2, \"the count\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 2), "{summary}");
  let report = summary.lines.join("\n");
  assert!(report.contains("three are open\n    assert.ok: false"), "{report}");
  assert!(report.contains("the count of open ones\n    assert.equal\n"), "{report}");
  assert!(!report.contains("two are open"), "{report}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.339.
#[test]
fn a_body_test_calls_a_loader_that_takes_no_parameter() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "export async function load() {\n  return { open: 2 };\n}\n"),
    ("tests/page.test.ts", "import { load } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the loader runs with no context\", async () => {\n  const data = await load();\n  expect(data.open).toEqual(2);\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.338.
#[test]
fn a_body_test_reads_back_every_field_it_set_on_its_context() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "export async function load() {\n  return { open: 2 };\n}\n"),
    ("tests/page.test.ts", "import { load } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the context reads back what the test set\", async () => {\n  const c = ctx({ locale: \"fr\", locales: [\"fr\", \"en\"], path: \"/shop\", host: \"shop.test\", origin: \"https://shop.test\", params: { id: \"3\" }, query: { tab: \"sold\" }, input: { qty: 2 }, request: { method: \"GET\", path: \"/shop\", headers: {} } });\n  await load(c);\n  expect(c.locale).toEqual(\"fr\");\n  expect(c.locales).toEqual([\"fr\", \"en\"]);\n  expect(c.path).toEqual(\"/shop\");\n  expect(c.host).toEqual(\"shop.test\");\n  expect(c.origin).toEqual(\"https://shop.test\");\n  expect(c.params).toEqual({ id: \"3\" });\n  expect(c.query).toEqual({ tab: \"sold\" });\n  expect(c.identity).toEqual(null);\n  expect(c.address).toEqual(null);\n  expect(c.input).toEqual({ qty: 2 });\n  expect(c.request.path).toEqual(\"/shop\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_meta_runs_against_the_context_its_call_spreads_and_no_other() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "export async function load() {\n  return { name: \"Drill\" };\n}\n\nexport const meta = ({ data, locale }) => ({ title: `${data.name} ${locale}` });\n"),
    ("tests/page.test.ts", "import { load, meta } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the spread context is the one the meta reads\", async () => {\n  const french = ctx({ locale: \"fr\" });\n  const german = ctx({ locale: \"de\" });\n  const data = await load(german);\n  const first = meta({ ...french, data });\n  expect(first.title).toEqual(\"Drill fr\");\n  const second = meta({ ...german, data });\n  expect(second.title).toEqual(\"Drill de\");\n});\n\ntest(\"a call that spreads no context runs with an empty one\", async () => {\n  const french = ctx({ locale: \"fr\" });\n  const data = await load(french);\n  const head = meta({ data });\n  expect(head.title).toEqual(\"Drill en\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (2, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn an_action_is_given_the_input_and_a_middleware_the_request_of_one_context() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/actions.ts", "import { action } from \"@snapfire/fsr/host\";\n\nexport const order = action<{ qty: number }>(async ({ input }) => {\n  return { qty: input.qty };\n});\n"),
    ("middleware.ts", "export async function middleware({ request, next }) {\n  if (request.path === \"/old\") {\n    return next(\"/new\");\n  }\n  return next();\n}\n"),
    ("tests/both.test.ts", "import { order } from \"@routes/actions\";\nimport { middleware } from \"../middleware\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"each body reads its own value\", async () => {\n  const c = ctx({ request: { method: \"GET\", path: \"/old\", headers: {} }, input: { qty: 2 } });\n  const made = await order(c);\n  expect(made.qty).toEqual(2);\n  await middleware(c);\n  expect(c.trace.next).toEqual([\"/new\"]);\n});\n\ntest(\"a middleware is refused a context that sets no request\", async () => {\n  const c = ctx({ input: { qty: 2 } });\n  await middleware(c);\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 1), "{summary}");
  assert!(summary.to_string().contains("`middleware` takes `request` and the `ctx(...)` it runs against sets none"), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_body_test_mocks_the_configured_locales_and_defaults_to_the_one_it_runs_under() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "export async function load(ctx: Ctx) {\n  return { others: ctx.locales.filter((tag) => tag !== ctx.locale) };\n}\n"),
    ("tests/page.test.ts", "import { load } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the other locales\", async () => {\n  const c = ctx({ locale: \"fr\", locales: [\"en\", \"fr\", \"de\"] });\n  const data = await load(c);\n  expect(data.others).toEqual([\"en\", \"de\"]);\n});\n\ntest(\"one locale by default\", async () => {\n  const c = ctx({});\n  const data = await load(c);\n  expect(data.others).toEqual([]);\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (2, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_body_test_sees_an_extension_in_the_session_trace() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/actions.ts", "import { action } from \"@snapfire/fsr/host\";\n\nexport const stay = action(async ({ session }) => {\n  session.extend(7200);\n  return null;\n});\n"),
    ("tests/stay.test.ts", "import { stay } from \"@routes/actions\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the action extends the session and writes no key\", async () => {\n  const c = ctx({});\n  await stay(c);\n  expect(c.trace.session.extended).toEqual(7200);\n  expect(c.trace.session.written).toEqual([]);\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 1, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_redirecting_action_shows_its_target_in_the_trace_and_answers_a_spec_post_as_the_host_does() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/actions.ts", "import { action, redirect } from \"@snapfire/fsr/host\";\n\nexport const save = action(async ({ session }) => {\n  session.saved = true;\n  redirect(\"/saved\");\n});\n"),
    ("tests/save.test.ts", "import { save } from \"@routes/actions\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the trace names where the action sent its caller\", async () => {\n  const c = ctx({});\n  await save(c);\n  expect(c.trace.redirect).toEqual(\"/saved\");\n  expect(c.session.saved).toEqual(true);\n});\n"),
    ("tests/save.spec.ts", "import { ctx, expect, load, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"a form post goes where the action sent it and a json caller is told\", async () => {\n  await load(\"/\", { ctx: ctx({}) });\n  const posted = await fetch(\"/_sf/action/$root.save?__fragment\", { method: \"POST\", headers: { \"content-type\": \"application/x-www-form-urlencoded\", referer: \"/\" }, body: \"_csrf=t\" });\n  expect(posted.status).toEqual(303);\n  expect(posted.headers.get(\"location\")).toEqual(\"/saved?__fragment\");\n  const called = await fetch(\"/_sf/action/$root.save\", { method: \"POST\", headers: { \"content-type\": \"application/json\" }, body: \"null\" });\n  expect(called.status).toEqual(200);\n  expect(called.headers.get(\"x-sf-redirect\")).toEqual(\"/saved\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 2, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_body_test_reads_the_notice_an_action_left_in_the_trace() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/actions.ts", "import { action, notice, redirect } from \"@snapfire/fsr/host\";\n\nexport const add = action(async () => {\n  notice(\"The violation was added\");\n  redirect(\"/x\");\n});\n\nexport const quiet = action(async () => {\n  redirect(\"/x\");\n});\n"),
    ("tests/notice.test.ts", "import { add, quiet } from \"@routes/actions\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the trace holds the notice the action left\", async () => {\n  const c = ctx({});\n  await add(c);\n  expect(c.trace.notice).toEqual(\"The violation was added\");\n  expect(c.trace.redirect).toEqual(\"/x\");\n});\n\ntest(\"the trace holds no notice when the action left none\", async () => {\n  const c = ctx({});\n  await quiet(c);\n  expect(c.trace.notice).toEqual(null);\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (2, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_spec_fetch_reads_an_empty_fragment_or_payload_value_like_the_bare_key() {
  let dir = app(&[
    ("routes/layout.tsx", "export default function Layout({ children }: { children: unknown }) {\n  return <main class=\"frame\">{children}</main>;\n}\n"),
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("tests/query.spec.ts", "import { ctx, expect, load, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"an empty value is the bare key\", async () => {\n  await load(\"/\", { ctx: ctx({}) });\n  for (const query of [\"__fragment\", \"__fragment=\", \"__fragment=&by=1\", \"%5F%5Ffragment\"]) {\n    const response = await fetch(`/?${query}`);\n    expect(response.status, query).toEqual(200);\n    const html = await response.text();\n    expect(html.includes(\"<p>page</p>\") && !html.includes(\"frame\"), `${query}: ${html}`).toBeTruthy();\n  }\n  for (const query of [\"__payload\", \"__payload=\", \"by=1&__payload=\"]) {\n    const text = await (await fetch(`/?${query}`)).text();\n    expect(text.startsWith(\"V {\\\"fmt\\\"\"), `${query}: ${text.slice(0, 40)}`).toBeTruthy();\n  }\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 1, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_spec_fetch_of_an_action_decodes_only_a_percent_and_two_hex_digits() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("tests/action.spec.ts", "import { ctx, expect, load, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"a stray percent stays as it is\", async () => {\n  await load(\"/\", { ctx: ctx({}) });\n  for (const [path, id] of [[\"/_sf/action/%a\\u00e9\", \"%a\\u00e9\"], [\"/_sf/action/%+1x\", \"%+1x\"]]) {\n    const response = await fetch(path, { method: \"POST\", headers: { \"content-type\": \"application/json\" }, body: \"{}\" });\n    const body = await response.text();\n    expect(body.includes(`\\`${id}\\``), `${path}: ${body}`).toBeTruthy();\n  }\n});\n"),
  ]);
  let (done, finished) = std::sync::mpsc::channel();
  let spec = dir.clone();
  std::thread::spawn(move || done.send(test::run(&spec, &Options::beside(&spec), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).map(|s| (s.failed, s.passed, s.to_string()))));
  let (failed, passed, summary) = finished
    .recv_timeout(std::time::Duration::from_secs(60))
    .expect("the spec answers within a minute")
    .unwrap();
  assert_eq!((failed, passed), (0, 1), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.356.
#[test]
fn an_action_reads_the_page_it_was_called_from_in_a_body_test_and_in_a_spec() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/actions.ts", "import { action, fail } from \"@snapfire/fsr/host\";\n\nexport const where = action(async ({ path, locale }) => {\n  fail(\"invalid\", `called from [${path}] in ${locale}`);\n});\n"),
    ("tests/where.test.ts", "import { where } from \"@routes/actions\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the path is the one the context names\", async () => {\n  await expect(where(ctx({ path: \"/probe/3\" }))).rejects.toThrow(\"called from [/probe/3] in en\");\n  await expect(where(ctx({}))).rejects.toThrow(\"called from [] in en\");\n});\n"),
    ("tests/where.spec.ts", "import { ctx, expect, load, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"the path is the page the post names\", async () => {\n  await load(\"/\", { ctx: ctx({}) });\n  const called = await fetch(\"/_sf/action/$root.where\", { method: \"POST\", headers: { \"content-type\": \"application/json\", \"x-sf-from\": \"/probe/3?tab=sold\" }, body: \"null\" });\n  expect(await called.text()).toContain(\"called from [/probe/3] in en\");\n  const posted = await fetch(\"/_sf/action/$root.where\", { method: \"POST\", headers: { \"content-type\": \"application/x-www-form-urlencoded\", accept: \"application/json\", referer: \"/probe/4?x=1\" }, body: \"_csrf=t\" });\n  expect(await posted.text()).toContain(\"called from [/probe/4] in en\");\n  const bare = await fetch(\"/_sf/action/$root.where\", { method: \"POST\", headers: { \"content-type\": \"application/json\", \"x-sf-from\": \"//evil.example/x\" }, body: \"null\" });\n  expect(await bare.text()).toContain(\"called from [] in en\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (2, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.378.
#[test]
fn a_specs_assert_throws_takes_a_run_as_a_body_tests_does() {
  let spec = "import { assert, expect, test } from \"@snapfire/fsr/client/testing\";\n\nconst gone = () => Object.assign(new Error(\"no such tool\"), { kind: \"not_found\" });\n\ntest(\"throws takes a run and a kind\", async () => {\n  await assert.throws(async () => {\n    throw gone();\n  }, \"not_found\");\n  await assert.throws(Promise.reject(gone()), \"not_found\");\n  assert.throws(() => {\n    throw new Error(\"now\");\n  }, /now/);\n  let missed = \"\";\n  try {\n    await assert.throws(async () => 1, \"not_found\");\n  } catch (e) {\n    missed = (e as Error).message;\n  }\n  expect(missed).toContain(\"nothing was thrown\");\n});\n";
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/throws.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.417.
#[test]
fn a_spec_resolves_a_module_through_the_import_maps_scopes() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("importmap.json", r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js","greeting":"/static/demo/greeting.js","uses":"/static/demo/legacy/uses.js"},"scopes":{"/static/demo/legacy/":{"greeting":"/static/demo/legacy/greeting.js"}}}"#),
    ("demo/greeting.js", "export const greeting = \"the map's own\";\n"),
    ("demo/legacy/greeting.js", "export const greeting = \"the scope's\";\n"),
    ("demo/legacy/uses.js", "import { greeting } from \"greeting\";\nexport const used = greeting;\n"),
    ("../config/fsr.common.toml", "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"runner-test-key\"\nttl = \"1h\"\n\n[[static]]\nroute = \"/static/demo\"\ndir = \"demo\"\n"),
    ("tests/scopes.spec.ts", "// @ts-expect-error the module has no declaration\nimport { greeting } from \"greeting\";\n// @ts-expect-error the module has no declaration\nimport { used } from \"uses\";\nimport { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"a module under the scope reads the scope's entry\", () => {\n  expect(used).toEqual(\"the scope's\");\n  expect(greeting).toEqual(\"the map's own\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.383.
#[test]
fn a_spec_takes_the_modifiers_a_body_test_takes_in_any_order() {
  let cases = "describe.sequential(\"group\", () => {\n  test.concurrent.skip(\"skipped\", () => {\n    expect(1).toBe(2);\n  });\n  test.sequential(\"in order\", () => {\n    expect(1).toBe(1);\n  });\n  test.skip.concurrent(\"also skipped\", () => {\n    expect(1).toBe(2);\n  });\n  test.concurrent.each([[1], [2]])(\"row %d\", (n) => {\n    expect(n).toBeGreaterThan(0);\n  });\n});\n";
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("tests/modified.test.ts", &format!("import {{ describe, expect, test }} from \"@snapfire/fsr/testing\";\n\n{cases}")),
    ("tests/modified.spec.ts", &format!("import {{ describe, expect, test }} from \"@snapfire/fsr/client/testing\";\n\n{cases}")),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  let text = summary.to_string();
  assert_eq!((summary.passed, summary.failed), (6, 0), "{text}");
  assert_eq!(text.matches("in order ... ok").count(), 2, "{text}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.382.
#[test]
fn a_json_placeholder_in_an_each_name_prints_the_same_in_a_body_test_and_a_spec() {
  let cases = "test.each([[{ a: 1, b: \"x\" }], [[1, \"two\"]], [\"text\"]])(\"row %j\", (row) => {\n  expect(row).toBeDefined();\n});\n";
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("tests/names.test.ts", &format!("import {{ expect, test }} from \"@snapfire/fsr/testing\";\n\n{cases}")),
    ("tests/names.spec.ts", &format!("import {{ expect, test }} from \"@snapfire/fsr/client/testing\";\n\n{cases}")),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  let text = summary.to_string();
  assert_eq!((summary.passed, summary.failed), (6, 0), "{text}");
  for name in ["row {\"a\":1,\"b\":\"x\"}", "row [1,\"two\"]", "row \"text\""] {
    assert_eq!(text.matches(name).count(), 2, "`{name}` once for the body test and once for the spec: {text}");
  }
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.384.
#[test]
fn a_specs_ctx_gives_an_action_the_host_it_names() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/actions.ts", "import { action, fail } from \"@snapfire/fsr/host\";\n\nexport const where = action(async ({ host }) => {\n  fail(\"invalid\", `served on ${host}`);\n});\n"),
    ("../config/fsr.common.toml", "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"runner-test-key\"\nttl = \"1h\"\n"),
    ("tests/host.spec.ts", "import { ctx, expect, load, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"the host is the one the ctx names\", async () => {\n  await load(\"/\", { ctx: ctx({ host: \"shop.example\" }) });\n  const called = await fetch(\"/_sf/action/$root.where\", { method: \"POST\", headers: { \"content-type\": \"application/json\" }, body: \"null\" });\n  expect(await called.text()).toContain(\"served on shop.example\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.363.
#[test]
fn an_action_run_by_a_spec_reads_the_origin_the_configuration_names() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/actions.ts", "import { action, fail } from \"@snapfire/fsr/host\";\n\nexport const where = action(async ({ origin }) => {\n  fail(\"invalid\", `served at ${origin}`);\n});\n"),
    ("../config/fsr.common.toml", "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"runner-test-key\"\nttl = \"1h\"\n\n[document]\norigin = \"https://shop.example\"\n"),
    ("tests/origin.spec.ts", "import { ctx, expect, load, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"the origin is the deployment's\", async () => {\n  await load(\"/\", { ctx: ctx({}) });\n  const called = await fetch(\"/_sf/action/$root.where\", { method: \"POST\", headers: { \"content-type\": \"application/json\" }, body: \"null\" });\n  expect(await called.text()).toContain(\"served at https://shop.example\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.409.
#[test]
fn a_spec_loads_a_module_from_a_static_root_where_the_host_serves_it() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("importmap.json", r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js","greeting":"/static/demo/greeting.js"}}"#),
    ("demo/greeting.js", "export const greeting = \"hello from the static root\";\n"),
    ("../config/fsr.common.toml", "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"runner-test-key\"\nttl = \"1h\"\n\n[[static]]\nroute = \"/static/demo\"\ndir = \"demo\"\n"),
    ("tests/static.spec.ts", "// @ts-expect-error the module has no declaration\nimport { greeting } from \"greeting\";\nimport { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"the module is the one under the application\", () => {\n  expect(greeting).toEqual(\"hello from the static root\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_spec_reads_the_client_from_the_binary_when_a_wider_static_root_covers_its_route() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("public/robots.txt", "User-agent: *\n"),
    ("assets/logo.txt", "logo\n"),
    ("../config/fsr.common.toml", "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"runner-test-key\"\nttl = \"1h\"\n\n[[static]]\nroute = \"/static\"\ndir = \"assets\"\n"),
    ("tests/client.spec.ts", "import { ctx, expect, load, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"the page loads\", async () => {\n  await load(\"/\", { ctx: ctx({}) });\n  expect(document.body.textContent).toContain(\"page\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.389.
#[test]
fn a_body_test_and_a_spec_are_looked_for_in_the_same_folders() {
  let test = "import { load } from \"@routes/page.loader\";\nimport { expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"a body test\", async () => {\n  const data = await load();\n  expect(data.open).toEqual(2);\n});\n";
  let spec = "import { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"a spec\", () => {\n  expect(1).toEqual(1);\n});\n";
  let mut files = vec![("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("routes/page.loader.ts", "export async function load() {\n  return { open: 2 };\n}\n"), ("tests/kept.test.ts", test), ("tests/kept.spec.ts", spec)];
  for left in [".fsr/bundle/tests", ".fsr-dev/tests", "generated", "dist", "types", "vendor", "node_modules/pkg"] {
    files.push((Box::leak(format!("{left}/left.test.ts").into_boxed_str()), test));
    files.push((Box::leak(format!("{left}/left.spec.ts").into_boxed_str()), spec));
  }
  let dir = app(&files);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (2, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.344.
#[test]
fn a_spec_runs_wherever_it_is_found() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("src/ui/label.ts", "export function label(n: number): string {\n  return `${n} open`;\n}\n"),
    ("src/ui/label.spec.ts", "import { label } from \"./label\";\nimport { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"beside its source\", () => {\n  expect(label(2)).toEqual(\"2 open\");\n});\n"),
    ("routes/page.spec.tsx", "import { label } from \"@src/ui/label\";\nimport { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"beside its route\", () => {\n  expect(label(3)).toEqual(\"3 open\");\n});\n"),
    ("tests/c.spec.ts", "import { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"under tests\", () => {\n  expect(1).toEqual(1);\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (3, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_spec_file_that_fails_to_load_fails_alone_and_the_next_file_runs() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("tests/a.spec.ts", "import { test } from \"@snapfire/fsr/client/testing\";\n\nthrow new Error(\"boom at load\");\ntest(\"never registered\", () => {});\n"),
    ("tests/b.spec.ts", "import { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"runs\", () => {\n  expect(1).toEqual(1);\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  let text = summary.to_string();
  assert_eq!((summary.failed, summary.passed), (1, 1), "{text}");
  assert!(text.contains("tests/a.spec.ts: loading the file") && text.contains("boom at load"), "{text}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_timer_a_finished_test_left_behind_does_not_fail_the_next_one() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("tests/b.spec.ts", "import { advance, expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"leaves a timer behind\", () => {\n  setTimeout(() => {\n    throw new Error(\"left behind\");\n  }, 5);\n});\n\ntest(\"runs after it\", async () => {\n  await advance(10);\n  expect(1).toEqual(1);\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.failed, summary.passed), (0, 2), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn advancing_the_clock_fires_every_timer_due_by_then_in_order() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("tests/clock.spec.ts", "import { advance, expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"an interval fires once for every period an advance covers\", async () => {\n  const at: number[] = [];\n  const start = performance.now();\n  const id = setInterval(() => at.push(performance.now() - start), 250);\n  await advance(2000);\n  clearInterval(id);\n  expect(at).toEqual([250, 500, 750, 1000, 1250, 1500, 1750, 2000]);\n  expect(performance.now() - start).toEqual(2000);\n});\n\ntest(\"a timeout set inside a timer counts from when that timer fired\", async () => {\n  const at: number[] = [];\n  const start = performance.now();\n  setTimeout(() => {\n    at.push(performance.now() - start);\n    setTimeout(() => at.push(performance.now() - start), 300);\n  }, 100);\n  await advance(1000);\n  expect(at).toEqual([100, 400]);\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.failed, summary.passed), (0, 2), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_node_getter_read_off_node_prototype_answers_for_every_node_as_in_a_browser() {
  let spec = r#"import { expect, test } from "@snapfire/fsr/client/testing";

test("the prototype's getters agree with the node's own", () => {
  const template = document.createElement("template");
  template.innerHTML = "<p>a</p><p>b</p>";
  const fragment = template.content;
  const first = fragment.firstChild!;
  const text = first.firstChild!;
  for (const name of ["firstChild", "lastChild", "nextSibling", "previousSibling"]) {
    const get = Object.getOwnPropertyDescriptor(Node.prototype, name)!.get!;
    for (const [what, node] of [["fragment", fragment], ["element", first], ["text", text]] as const) {
      expect(get.call(node), `${name} of the ${what}`).toBe((node as unknown as Record<string, unknown>)[name] ?? null);
    }
  }
  expect(Object.getOwnPropertyDescriptor(Node.prototype, "firstChild")!.get!.call(fragment)).toBe(first);
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/node.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 1, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn an_elements_style_holds_a_symbol_keyed_property_as_in_a_browser() {
  let spec = r#"import { expect, test } from "@snapfire/fsr/client/testing";

test("a symbol key is an ordinary property of the style", () => {
  const p = document.createElement("p");
  const style = p.style as unknown as Record<symbol, unknown>;
  const key = Symbol("display");
  expect(style[key]).toBeUndefined();
  expect(key in style).toEqual(false);
  style[key] = "block";
  expect(style[key]).toEqual("block");
  expect(p.style === p.style, "the same style each read").toEqual(true);
  p.style.color = "red";
  expect(p.getAttribute("style")).toEqual("color:red");
  expect(p.style.color).toEqual("red");
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/style.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 1, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_stylesheet_link_put_in_the_document_loads_as_in_a_browser() {
  let spec = r#"import { expect, test } from "@snapfire/fsr/client/testing";

test("the link fires load once it is in the document", async () => {
  const link = document.createElement("link");
  link.rel = "stylesheet";
  link.href = "/static/sheet.css";
  let loaded = 0;
  link.addEventListener("load", () => loaded++);
  await Promise.resolve();
  expect(loaded, "not before it is inserted").toEqual(0);
  document.head.appendChild(link);
  await new Promise<void>((done) => link.addEventListener("load", () => done(), { once: true }));
  expect(loaded).toEqual(1);
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/link.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 1, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_listener_is_called_with_the_node_it_was_added_to_as_in_a_browser() {
  let spec = r#"import { expect, fireEvent, test } from "@snapfire/fsr/client/testing";

test("this is the current target, capture runs first and a removed listener stays removed", async () => {
  const root = document.createElement("div");
  const button = document.createElement("button");
  root.append(button);
  document.body.append(root);
  const seen: unknown[] = [];
  function onRoot(this: unknown) { seen.push(this === root ? "root" : this); }
  function onCapture(this: unknown) { seen.push(this === root ? "root capture" : this); }
  root.addEventListener("click", onRoot);
  root.addEventListener("click", onCapture, { capture: true });
  await fireEvent.click(button);
  expect(seen, "the capture listener first, as in a browser").toEqual(["root capture", "root"]);
  root.removeEventListener("click", onRoot);
  root.removeEventListener("click", onCapture, true);
  await fireEvent.click(button);
  expect(seen.length, "both listeners were removed").toEqual(2);
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/listener.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 1, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_mocked_session_that_is_not_written_out_is_refused_naming_the_part_and_what_was_found() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ session }: Ctx) {\n  return { n: session.n };\n}\n"),
    ("tests/page.test.ts", "import { load } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\nconst fresh = () => ({ n: 1 });\n\ntest(\"a helper\", async () => {\n  const c = ctx({ session: fresh() });\n  expect((await load(c)).n).toEqual(1);\n});\n"),
  ]);
  let refused = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).map(|summary| summary.to_string()).unwrap_or_else(|e| e.to_string());
  assert!(refused.contains("tests/page.test.ts:7:"), "{refused}");
  assert!(refused.contains("`session` in a mocked context is an object literal written in the test; a call is not read"), "{refused}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn an_awaited_run_inside_expect_reads_as_its_resolved_value() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "export async function load() {\n  return { n: 2 };\n}\n"),
    ("routes/actions.ts", "import { action } from \"@snapfire/fsr/host\";\n\nexport const bump = action(async () => ({ n: 3 }));\n"),
    ("tests/page.test.ts", "import { load } from \"@routes/page.loader\";\nimport { bump } from \"@routes/actions\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"awaited in place\", async () => {\n  const c = ctx({});\n  expect(await load(c)).toEqual({ n: 2 });\n  expect(await bump(c)).toEqual({ n: 3 });\n  expect(await bump(c)).not.toEqual({ n: 4 });\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 1, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_run_inside_a_helper_function_or_an_expression_is_refused_saying_where_a_run_goes() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "export async function load() {\n  return { n: 2 };\n}\n"),
    ("tests/page.test.ts", "import { load } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"a helper\", async () => {\n  const c = ctx({});\n  const n = async () => (await load(c)).n;\n  expect(await n()).toEqual(2);\n});\n"),
  ]);
  let refused = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).map(|summary| summary.to_string()).unwrap_or_else(|e| e.to_string());
  assert!(refused.contains("tests/page.test.ts:6:"), "{refused}");
  assert!(refused.contains("a run of `load` inside a larger expression or a function the test declares"), "{refused}");
  assert!(!refused.contains("which the build cannot follow"), "{refused}");
  std::fs::write(dir.join("tests/page.test.ts"), "import { load } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"a field of a run\", async () => {\n  const c = ctx({});\n  expect((await load(c)).n).toEqual(2);\n});\n").unwrap();
  let refused = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).map(|summary| summary.to_string()).unwrap_or_else(|e| e.to_string());
  assert!(refused.contains("tests/page.test.ts:6:"), "{refused}");
  assert!(refused.contains("a run of `load` inside a larger expression"), "{refused}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_cleanup_that_throws_fails_its_own_test_and_the_rest_of_the_file_still_reports() {
  let spec = "import { registerIsland, scan } from \"@snapfire/fsr/client\";\nimport { expect, settle, test, waitFor } from \"@snapfire/fsr/client/testing\";\n\ntest(\"leaves an island whose unmount throws\", async () => {\n  registerIsland(\"src/Bad.tsx#default\", { loader: async () => ({}), mount: () => ({}), unmount: () => { throw new Error(\"unmount broke\"); } });\n  document.body.innerHTML = '<sf-i id=\"bad\" data-sf-module=\"src/Bad.tsx#default\"></sf-i>';\n  scan(document);\n  await settle();\n  await waitFor(() => expect(document.querySelector(\"#bad\")?.hasAttribute(\"data-sf-mounted\")).toEqual(true));\n});\n\ntest(\"runs after it\", () => {\n  expect(1 + 1).toEqual(2);\n});\n";
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/cleanup.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  let report = summary.to_string();
  assert!(!report.contains("loading the file"), "{report}");
  assert_eq!((summary.passed, summary.failed), (1, 1), "{report}");
  assert!(report.contains("leaves an island whose unmount throws") && report.contains("unmount broke"), "the cleanup's error is the first test's: {report}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn an_input_and_a_textarea_answer_their_default_value_as_in_a_browser() {
  let spec = "import { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"defaultValue is the markup's\", () => {\n  document.body.innerHTML = '<input id=\"i\" value=\"start\"><input id=\"e\"><textarea id=\"t\">notes</textarea>';\n  const input = document.querySelector(\"#i\") as HTMLInputElement;\n  const textarea = document.querySelector(\"#t\") as HTMLTextAreaElement;\n  input.value = \"typed\";\n  expect([input.defaultValue, (document.querySelector(\"#e\") as HTMLInputElement).defaultValue, textarea.defaultValue]).toEqual([\"start\", \"\", \"notes\"]);\n});\n";
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/default.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_dialog_and_a_details_answer_open_as_a_boolean_reflecting_the_attribute() {
  let spec = "import { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"open reflects the attribute\", () => {\n  document.body.innerHTML = '<dialog id=\"d\"></dialog><details id=\"s\" open></details>';\n  const dialog = document.querySelector(\"#d\") as HTMLDialogElement;\n  const details = document.querySelector(\"#s\") as HTMLDetailsElement;\n  expect([dialog.open, details.open]).toEqual([false, true]);\n  dialog.open = true;\n  details.open = false;\n  expect([dialog.getAttribute(\"open\"), details.hasAttribute(\"open\")]).toEqual([\"\", false]);\n});\n";
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/open.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_textarea_keeps_what_was_typed_when_its_default_value_changes() {
  let spec = "import { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"value and defaultValue are apart once typed\", () => {\n  document.body.innerHTML = '<textarea id=\"t\">start</textarea>';\n  const area = document.querySelector(\"#t\") as HTMLTextAreaElement;\n  area.value = \"typed\";\n  area.defaultValue = \"markup\";\n  expect([area.value, area.defaultValue, area.textContent]).toEqual([\"typed\", \"markup\", \"markup\"]);\n});\n";
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/textarea.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

const INTL_CALLS: &str = r#"  const when = new Date("2025-06-15T12:00:00Z");
  expect(new Intl.NumberFormat("de-DE").format(1234.5)).toEqual("1.234,5");
  expect(new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" }).format(9.5)).toEqual("$9.50");
  expect((0.25).toLocaleString("en-US", { style: "percent" })).toEqual("25%");
  expect(new Intl.PluralRules("en-US", { type: "ordinal" }).select(22)).toEqual("two");
  expect(["item10", "item2"].toSorted(new Intl.Collator("en-US", { numeric: true }).compare)).toEqual(["item2", "item10"]);
  expect("a".localeCompare("A", "en-US", { sensitivity: "base" })).toEqual(0);
  expect(new Intl.RelativeTimeFormat("en-US", { numeric: "auto" }).format(-1, "day")).toEqual("yesterday");
  expect(new Intl.DateTimeFormat("en-US", { dateStyle: "medium", timeStyle: "short", timeZone: "UTC" }).format(when)).toEqual("Jun 15, 2025, 12:00 PM");
  expect(when.toLocaleDateString("de-DE", { dateStyle: "long", timeZone: "UTC" })).toEqual("15. Juni 2025");
  expect(new Intl.DateTimeFormat("en-US", { month: "2-digit", day: "2-digit", hour: "numeric", minute: "2-digit", timeZone: "UTC" }).format(when)).toEqual("06/15, 12:00 PM");
  expect(new Intl.DateTimeFormat("en-US", { hour: "numeric", minute: "2-digit", timeZoneName: "short", timeZone: "America/New_York" }).format(when)).toEqual("8:00 AM EDT");
  expect(new Intl.ListFormat("en-US").format(["a", "b", "c"])).toEqual("a, b, and c");
"#;

#[test]
fn a_body_test_formats_with_intl_as_the_server_does() {
  let test = format!("import {{ expect, test }} from \"@snapfire/fsr/testing\";\n\ntest(\"each Intl form\", async () => {{\n{INTL_CALLS}}});\n");
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/intl.test.ts", &test)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_spec_formats_with_intl_as_the_server_does() {
  let spec = format!("import {{ expect, test }} from \"@snapfire/fsr/client/testing\";\n\ntest(\"each Intl form\", () => {{\n{INTL_CALLS}}});\n\ntest(\"the formatters a page may call without new answer as constructed ones\", () => {{\n  expect(Intl.NumberFormat(\"de-DE\").format(1234.5)).toEqual(\"1.234,5\");\n  expect(typeof Intl.DateTimeFormat().resolvedOptions().timeZone).toEqual(\"string\");\n  expect(Intl.Collator(\"en-US\").compare(\"a\", \"b\")).toEqual(-1);\n}});\n\ntest(\"an option the server does not read is refused by name\", () => {{\n  expect(() => new Intl.NumberFormat(\"en-US\", {{ notation: \"compact\" }}).format(1234)).toThrow(\"notation\");\n}});\n");
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/intl.spec.ts", &spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (3, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_spec_has_the_platform_globals_the_build_lowers() {
  let spec = r#"import { expect, test } from "@snapfire/fsr/client/testing";

test("base64, UTF-8, a clone and a random id", () => {
  expect(btoa("hi")).toEqual("aGk=");
  expect(atob("6Q==")).toEqual("é");
  expect(new TextDecoder().decode(new TextEncoder().encode("h€"))).toEqual("h€");
  const a = { n: [1] };
  const b = structuredClone(a);
  b.n.push(2);
  expect(a.n.length).toEqual(1);
  expect(crypto.randomUUID()).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/platform.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_spec_writes_a_date_as_text_as_a_body_does() {
  let spec = "import { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"a date as text names its zone\", () => {\n  const d = new Date(1726011440123);\n  expect(/^\\d{2}:\\d{2}:\\d{2} GMT[+-]\\d{4} \\(.+\\)$/.test(d.toTimeString())).toEqual(true);\n  expect(d.toString()).toEqual(d.toDateString() + \" \" + d.toTimeString());\n  expect(String(d)).toEqual(d.toString());\n  expect(`${d}`).toEqual(d.toString());\n  expect(new Date(NaN).toTimeString()).toEqual(\"Invalid Date\");\n});\n";
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/dates.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_spec_runs_temporal_through_the_host() {
  let spec = "import { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"methods and fields\", () => {\n  expect(Temporal.PlainDate.from(\"2024-01-31\").add({ months: 1 }).toString()).toEqual(\"2024-02-29\");\n  expect(Temporal.PlainDate.from(\"2024-02-29\").dayOfWeek).toEqual(4);\n  expect(Temporal.Instant.fromEpochMilliseconds(0).until(\"1970-01-03T00:00:00Z\").total(\"days\")).toEqual(2);\n  expect(Temporal.PlainDate.from(\"2024-02-29\") instanceof Temporal.PlainDate).toEqual(true);\n});\n\ntest(\"a bad value throws a RangeError\", () => {\n  expect(() => Temporal.PlainDate.from(\"2024-13-01\")).toThrow(RangeError);\n});\n";
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/temporal.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (2, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_body_test_hands_a_middleware_the_search_its_mock_request_sets() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("middleware.ts", "import type { MiddlewareCtx } from \"@snapfire/fsr/host\";\n\nexport async function middleware({ request, identity, next }: MiddlewareCtx) {\n  if (request.path === \"/asset\" && !identity) return Response.redirect(`/auth/login?return_to=${encodeURIComponent(request.path + request.search)}`, 307);\n  return next();\n}\n"),
    ("tests/middleware.test.ts", "import { middleware } from \"../middleware\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"sign-in returns to the path and its query\", async () => {\n  const c = ctx({ request: { method: \"GET\", path: \"/asset\", search: \"?ns=a&name=b\", headers: {} } });\n  await middleware(c);\n  expect(c.trace.redirect).toEqual(\"/auth/login?return_to=%2Fasset%3Fns%3Da%26name%3Db\");\n});\n\ntest(\"a mock request may leave search out\", async () => {\n  const c = ctx({ request: { method: \"GET\", path: \"/\", headers: {} } });\n  await middleware(c);\n  expect(c.trace.next).toEqual([\"/\"]);\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 2, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_page_shows_the_install_offer_the_browser_held_once_and_hears_the_answer() {
  let spec = r#"import { enablePwa, get, installable, promptInstall } from "@snapfire/fsr/client";
import { expect, test } from "@snapfire/fsr/client/testing";

const offer = (outcome: string) => {
  const event = new Event("beforeinstallprompt", { cancelable: true }) as Event & { prompt(): Promise<void>; userChoice: Promise<{ outcome: string }>; shown: number };
  event.shown = 0;
  event.prompt = async () => {
    event.shown += 1;
  };
  event.userChoice = Promise.resolve({ outcome });
  return event;
};

test("the offer is held, shown once and answered", async () => {
  enablePwa();
  expect(get(installable)).toBe(false);
  expect(await promptInstall()).toBe(null);
  const accepted = offer("accepted");
  globalThis.dispatchEvent(accepted);
  expect(accepted.defaultPrevented).toBe(true);
  expect(get(installable)).toBe(true);
  expect(await promptInstall()).toBe("accepted");
  expect(accepted.shown).toBe(1);
  expect(get(installable)).toBe(false);
  expect(await promptInstall()).toBe(null);
});

test("an installed app drops the offer", async () => {
  enablePwa();
  globalThis.dispatchEvent(offer("dismissed"));
  expect(get(installable)).toBe(true);
  globalThis.dispatchEvent(new Event("appinstalled"));
  expect(get(installable)).toBe(false);
  expect(await promptInstall()).toBe(null);
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/install.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 2, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_page_installs_through_the_install_api_where_the_browser_has_it() {
  let spec = r#"import { enablePwa, get, installable, promptInstall } from "@snapfire/fsr/client";
import { expect, test } from "@snapfire/fsr/client/testing";

type Call = { manifest?: string; manifestId?: string } | undefined;
const calls: Call[] = [];
const failing = (name: string) => Object.assign(new Error(name), { name });
let answer: () => Promise<unknown> = async () => ({});
(navigator as unknown as { install: (options?: Call) => Promise<unknown> }).install = (options?: Call) => {
  calls.push(options);
  return answer();
};

const offer = () => {
  const event = new Event("beforeinstallprompt", { cancelable: true }) as Event & { prompt(): Promise<void>; userChoice: Promise<{ outcome: string }>; shown: number };
  event.shown = 0;
  event.prompt = async () => {
    event.shown += 1;
  };
  event.userChoice = Promise.resolve({ outcome: "accepted" });
  return event;
};

test("the install api installs this app with no offer held", async () => {
  enablePwa();
  expect(get(installable)).toBe(true);
  expect(await promptInstall()).toBe("accepted");
  expect(calls.length).toBe(1);
  expect(calls[0]).toBe(undefined);
});

test("a visitor who cancels answers dismissed and any other failure rejects", async () => {
  enablePwa();
  answer = async () => {
    throw failing("AbortError");
  };
  expect(await promptInstall()).toBe("dismissed");
  answer = async () => {
    throw failing("DataError");
  };
  let thrown = "";
  await promptInstall().catch((e: Error) => {
    thrown = e.name;
  });
  expect(thrown).toBe("DataError");
  answer = async () => ({});
});

test("another app is installed by its manifest", async () => {
  enablePwa();
  calls.length = 0;
  expect(await promptInstall({ manifest: "/billing/manifest.webmanifest", manifestId: "/billing/" })).toBe("accepted");
  expect(calls[0]).toEqual({ manifest: "/billing/manifest.webmanifest", manifestId: "/billing/" });
});

test("a held offer wins when the app prefers its store app", async () => {
  const meta = document.createElement("meta");
  meta.setAttribute("name", "sf:prefer-related");
  document.head.appendChild(meta);
  enablePwa();
  calls.length = 0;
  const held = offer();
  globalThis.dispatchEvent(held);
  expect(await promptInstall()).toBe("accepted");
  expect(held.shown).toBe(1);
  expect(calls.length).toBe(0);
  meta.remove();
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/install.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 4, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

fn mount_news(dir: &std::path::Path, collections: &str) {
  let root = dir.parent().unwrap();
  let config = root.join("config/fsr.common.toml");
  let mut text = std::fs::read_to_string(&config).unwrap();
  text.push_str("\n[sites.news]\nartifact = \"sites/news\"\n");
  std::fs::write(&config, text).unwrap();
  let site = root.join("sites/news");
  std::fs::create_dir_all(site.join("config")).unwrap();
  std::fs::create_dir_all(site.join("app/generated")).unwrap();
  std::fs::write(site.join("config/fsr.common.toml"), "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"news-test-key\"\nttl = \"1h\"\n\n[site]\nname = \"news\"\nat = \"/news\"\n").unwrap();
  std::fs::write(site.join("app/generated/collections.json"), collections).unwrap();
}

const POSTS: &str = r#"{"posts":[{"slug":"first","meta":{"title":"First"}},{"slug":"second","meta":{"title":"Second"}}]}"#;

const POSTS_LOADER: &str = "import { content } from \"@snapfire/fsr/host\";\n\nexport async function load() {\n  const posts = content.collection<{ title: string }>(\"news:posts\");\n  return { titles: posts.map((post) => post.meta.title) };\n}\n";

#[test]
fn a_body_test_reads_the_collections_a_mounted_site_published() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page({ titles }: { titles: string[] }) {\n  return <p>{titles.join(\",\")}</p>;\n}\n"),
    ("routes/page.loader.ts", POSTS_LOADER),
    ("tests/page.test.ts", "import { load } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the loader lists the site's posts\", async () => {\n  const c = ctx({});\n  const data = await load(c);\n  expect(data.titles).toEqual([\"First\", \"Second\"]);\n});\n"),
  ]);
  mount_news(&dir, POSTS);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_spec_renders_a_route_whose_loader_reads_a_mounted_sites_collection() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page({ titles }: { titles: string[] }) {\n  return <p>{titles.join(\",\")}</p>;\n}\n"),
    ("routes/page.loader.ts", POSTS_LOADER),
    ("tests/page.spec.ts", "import { ctx, expect, load, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"the page lists the site's posts\", async () => {\n  await load(\"/\", { ctx: ctx({}) });\n  const html = await (await fetch(\"/\")).text();\n  expect(html.includes(\"<p>First,Second</p>\"), html).toBeTruthy();\n});\n"),
  ]);
  mount_news(&dir, POSTS);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_body_test_is_told_which_collections_the_mounted_sites_hold() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "import { content } from \"@snapfire/fsr/host\";\n\nexport async function load() {\n  return { drafts: content.collection(\"news:drafts\") };\n}\n"),
    ("tests/page.test.ts", "import { load } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the loader asks for a collection nobody publishes\", async () => {\n  const c = ctx({});\n  await load(c);\n});\n"),
  ]);
  mount_news(&dir, POSTS);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (0, 1), "{summary}");
  assert!(summary.to_string().contains("this host holds news:posts"), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// An app whose specs run React from the vendored copy an example carries.
fn react_app(files: &[(&str, &str)]) -> PathBuf {
  let dir = app(files);
  let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/ops_console_react_ts/app");
  for package in ["react", "react-dom"] {
    let to = dir.join("vendor").join(package);
    std::fs::create_dir_all(&to).unwrap();
    for entry in std::fs::read_dir(example.join("vendor").join(package)).unwrap() {
      let entry = entry.unwrap();
      std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
  }
  std::fs::copy(example.join("vendor/.fsr-vendor.json"), dir.join("vendor/.fsr-vendor.json")).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js","react":"/static/js/vendor/react/react.bundle.mjs","react/jsx-runtime":"/static/js/vendor/react/jsx-runtime.bundle.mjs","react-dom/client":"/static/js/vendor/react-dom/client.bundle.mjs"}}"#).unwrap();
  dir
}

#[test]
fn a_component_a_test_rendered_is_unmounted_after_it_so_its_effects_clean_up_before_the_next_test() {
  let spec = "import { useEffect } from \"react\";\nimport { expect, render, test } from \"@snapfire/fsr/client/testing\";\n\nconst held = globalThis as { listening?: number };\n\nfunction Listens() {\n  useEffect(() => {\n    held.listening = (held.listening ?? 0) + 1;\n    return () => {\n      held.listening = (held.listening ?? 0) - 1;\n    };\n  }, []);\n  return <p>listening</p>;\n}\n\ntest(\"renders a component whose effect holds a listener\", async () => {\n  await render(<Listens />);\n  expect(held.listening).toEqual(1);\n});\n\ntest(\"starts with no listener left from the test before\", () => {\n  expect(held.listening).toEqual(0);\n});\n";
  let dir = react_app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/unmount.spec.tsx", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  let report = summary.to_string();
  assert_eq!((summary.passed, summary.failed), (2, 0), "{report}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.401.
#[test]
fn a_react_island_placed_with_mode_browser_mounts_as_one_with_no_mode() {
  let page = "import { Panel } from \"@src/Panel\";\n\nexport default function Page() {\n  return <main><Panel /></main>;\n}\n";
  let panel = "import { useState } from \"react\";\nimport { Island } from \"@snapfire/fsr/client/react\";\nimport { Count } from \"@src/Count\";\n\nexport function Panel() {\n  const [n, setN] = useState(0);\n  return (\n    <section>\n      <button onClick={() => setN(n + 1)}>panel {n}</button>\n      <Island><Count name=\"plain\" from={n} /></Island>\n      <Island mode=\"browser\"><Count name=\"named\" from={n} /></Island>\n    </section>\n  );\n}\n";
  let count = "import { useState } from \"react\";\n\nexport function Count({ name, from }: { name: string; from: number }) {\n  const [n, setN] = useState(0);\n  return <button onClick={() => setN(n + 1)}>{`${name} from ${from} at ${n}`}</button>;\n}\n";
  let spec = "import { expect, fireEvent, load, screen, test } from \"@snapfire/fsr/client/testing\";\n\nconst names = (el: Element) => [...el.attributes].map((a) => a.name).sort();\n\ntest(\"both placements mount the same way\", async () => {\n  await load(\"/\");\n  const regions = [...document.querySelectorAll('sf-i[data-sf-module=\"src/Count.tsx#Count\"]')].map((marker) => marker.closest(\"sf-s[data-sf-island]\")!);\n  expect(regions.length).toEqual(2);\n  expect(names(regions[1])).toEqual(names(regions[0]));\n  expect(names(regions[1].firstElementChild!)).toEqual(names(regions[0].firstElementChild!));\n  await fireEvent.click(screen.getByText(\"named from 0 at 0\"));\n  await fireEvent.click(screen.getByText(\"panel 0\"));\n  expect(screen.getByText(\"plain from 1 at 0\")).toBeTruthy();\n  expect(screen.getByText(\"named from 1 at 1\")).toBeTruthy();\n  expect(names(regions[1])).toEqual(names(regions[0]));\n  expect(names(regions[1].firstElementChild!)).toEqual(names(regions[0].firstElementChild!));\n});\n";
  let dir = react_app(&[("routes/page.tsx", page), ("src/Panel.tsx", panel), ("src/Count.tsx", count), ("tests/mode.spec.tsx", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  let report = summary.to_string();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{report}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// REQUESTS 11.135.
#[test]
fn an_island_reads_the_release_environment_in_the_browser() {
  let page = "import { Env } from \"@src/Env\";\n\nexport default function Page() {\n  return <main><Env /></main>;\n}\n";
  let env = "import { useState } from \"react\";\nimport { releaseEnv } from \"@snapfire/fsr/config\";\n\nexport function Env() {\n  const [n, setN] = useState(0);\n  return <button onClick={() => setN(n + 1)}>{`${releaseEnv} ${n}`}</button>;\n}\n";
  let spec = "import { expect, fireEvent, load, screen, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"the island shows the release environment after it re-renders in the browser\", async () => {\n  await load(\"/\");\n  await fireEvent.click(screen.getByText(\"development 0\"));\n  expect(screen.getByText(\"development 1\")).toBeTruthy();\n});\n";
  let dir = react_app(&[("routes/page.tsx", page), ("src/Env.tsx", env), ("tests/env.spec.tsx", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  let report = summary.to_string();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{report}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.419.
#[test]
fn a_spec_loads_an_island_that_imports_the_config_module() {
  let page = "import { Shop } from \"@src/Shop\";\n\nexport default function Page() {\n  return <main><Shop /></main>;\n}\n";
  let shop = "import { useState } from \"react\";\nimport { site_name } from \"@snapfire/fsr/config\";\n\nexport function Shop() {\n  const [n, setN] = useState(0);\n  return <button onClick={() => setN(n + 1)}>{`${site_name} ${n}`}</button>;\n}\n";
  let spec = "import { expect, fireEvent, load, screen, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"the island shows a public value after it re-renders in the browser\", async () => {\n  await load(\"/\");\n  await fireEvent.click(screen.getByText(\"Corner Shop 0\"));\n  expect(screen.getByText(\"Corner Shop 1\")).toBeTruthy();\n});\n";
  let dir = react_app(&[("routes/page.tsx", page), ("src/Shop.tsx", shop), ("tests/shop.spec.tsx", spec)]);
  let toml = dir.parent().unwrap().join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&toml).unwrap();
  std::fs::write(&toml, format!("{text}\n[public]\nsite_name = \"Corner Shop\"\n")).unwrap();
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  let report = summary.to_string();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{report}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// REQUESTS 11.137.
#[test]
fn an_island_reads_the_path_the_query_and_the_params_on_the_server_and_in_the_browser() {
  let page = "import { Where } from \"@src/Where\";\n\nexport default function Page() {\n  return <main><Where /></main>;\n}\n";
  let home = "import { Link } from \"@snapfire/fsr/components\";\n\nexport default function Home() {\n  return <main><Link href=\"/product/a%20b?tag=green\">next</Link></main>;\n}\n";
  let layout = "import type { ReactNode } from \"react\";\nimport { Where } from \"@src/Where\";\n\nexport default function Layout({ children }: { children: ReactNode }) {\n  return <div><header><Where /></header>{children}</div>;\n}\n";
  let wher = "import { useState } from \"react\";\nimport { useParams, usePath, useQuery } from \"@snapfire/fsr/client/react\";\n\nexport function Where() {\n  const path = usePath();\n  const query = useQuery();\n  const params = useParams();\n  const [n, setN] = useState(0);\n  return <button onClick={() => setN(n + 1)}>{`${path} tag=${query.tag ?? \"none\"} id=${params.id ?? \"none\"} n=${n}`}</button>;\n}\n";
  let spec = "import { expect, fireEvent, load, screen, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"the server and the browser read one request\", async () => {\n  await load(\"/product/7?tag=red\");\n  const shown = screen.getAllByText(\"/product/7 tag=red id=7 n=0\");\n  expect(shown.length).toEqual(2);\n  await fireEvent.click(shown[0]!);\n  expect(screen.getByText(\"/product/7 tag=red id=7 n=1\")).toBeTruthy();\n});\n\ntest(\"an island in a layout follows a navigation\", async () => {\n  await load(\"/\");\n  expect(screen.getByText(\"/ tag=none id=none n=0\")).toBeTruthy();\n  await fireEvent.click(screen.getByText(\"next\"));\n  expect(await screen.findAllByText(\"/product/a%20b tag=green id=a b n=0\")).toHaveLength(2);\n});\n";
  let dir = react_app(&[("routes/layout.tsx", layout), ("routes/page.tsx", home), ("routes/product/[id]/page.tsx", page), ("src/Where.tsx", wher), ("tests/where.spec.tsx", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  let report = summary.to_string();
  assert_eq!((summary.passed, summary.failed), (2, 0), "{report}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.421.
#[test]
fn a_specs_navigation_names_its_route_as_the_hosts_does() {
  let home = "import { Link } from \"@snapfire/fsr/components\";\n\nexport default function Home() {\n  return <main><Link href=\"/product/7\">seven</Link></main>;\n}\n";
  let page = "export default function Page() {\n  return <main><p>product</p></main>;\n}\n";
  let spec = "import { expect, fireEvent, load, screen, test } from \"@snapfire/fsr/client/testing\";\nimport { onNavigation } from \"@snapfire/fsr/client/navigator\";\n\ntest(\"a navigation's listener is told the route's pattern\", async () => {\n  await load(\"/\");\n  const routes: (string | null)[] = [];\n  const stop = onNavigation((route) => routes.push(route));\n  await fireEvent.click(screen.getByText(\"seven\"));\n  await screen.findByText(\"product\");\n  stop();\n  expect(routes).toEqual([\"/product/{id}\"]);\n});\n";
  let dir = app(&[("routes/page.tsx", home), ("routes/product/[id]/page.tsx", page), ("tests/route.spec.tsx", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  let report = summary.to_string();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{report}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// `fsr test` over the app at `dir` on a thread, with a minute to answer: failed, passed and the summary.
fn run_within_a_minute(dir: &std::path::Path) -> (usize, usize, String) {
  let (done, finished) = std::sync::mpsc::channel();
  let spec = dir.to_path_buf();
  std::thread::spawn(move || done.send(test::run(&spec, &Options::beside(&spec), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).map(|s| (s.failed, s.passed, s.to_string()))));
  finished.recv_timeout(std::time::Duration::from_secs(60)).expect("the run answers within a minute").unwrap_or_else(|e| panic!("{e}"))
}

/// DEFECTS 1.318.
#[test]
fn a_select_answers_its_selected_options_and_takes_a_choice_made_with_the_option_constructor() {
  let spec = r#"import { expect, test } from "@snapfire/fsr/client/testing";

test("selectedOptions and new Option behave as in a browser", () => {
  const many = document.createElement("select");
  many.multiple = true;
  many.append(new Option("Red", "r"), new Option("Green", "g", true, true), new Option("Blue", "b", false, true));
  document.body.append(many);
  expect([...many.selectedOptions].map((o) => o.value)).toEqual(["g", "b"]);
  const one = document.createElement("select");
  one.append(new Option("One", "1"), new Option("Two", "2"));
  document.body.append(one);
  expect([...one.selectedOptions].map((o) => o.value), "a single select with none marked answers its first option").toEqual(["1"]);
  one.value = "2";
  expect([...one.selectedOptions].map((o) => o.value)).toEqual(["2"]);
  const plain = new Option("Label only");
  expect([plain.tagName, plain.text, plain.value, plain.selected]).toEqual(["OPTION", "Label only", "Label only", false]);
  expect(plain instanceof HTMLOptionElement).toBeTruthy();
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/select.spec.ts", spec)]);
  let (failed, passed, summary) = run_within_a_minute(&dir);
  assert_eq!((failed, passed), (0, 1), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.318, the part RedAlert's sub-agent reported and nobody reproduced.
#[test]
fn a_form_element_is_an_html_form_element() {
  let spec = r#"import { expect, test } from "@snapfire/fsr/client/testing";

test("a form is an HTMLFormElement", () => {
  const form = document.createElement("form");
  document.body.innerHTML = "<form id=\"parsed\"></form>";
  expect(typeof HTMLFormElement).toEqual("function");
  expect(typeof form.requestSubmit, "a form has a form's members").toEqual("function");
  expect(form instanceof HTMLFormElement).toBeTruthy();
  expect(document.getElementById("parsed") instanceof HTMLFormElement).toBeTruthy();
  expect(document.createElement("div") instanceof HTMLFormElement).toBeFalsy();
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/form.spec.ts", spec)]);
  let (failed, passed, summary) = run_within_a_minute(&dir);
  assert_eq!((failed, passed), (0, 1), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.317.
#[test]
fn upload_posts_a_form_datas_fields_to_the_action_as_the_host_reads_them() {
  let spec = r#"import { upload } from "@snapfire/fsr/client";
import { ctx, expect, load, test } from "@snapfire/fsr/client/testing";

test("the action receives each field the form data carries", async () => {
  await load("/", { ctx: ctx({}) });
  const form = new FormData();
  form.append("_csrf", "t");
  form.append("title", "hello there");
  form.append("tag", "a&b=c");
  expect(await upload("$root.save", form)).toEqual({ title: "hello there", tag: "a&b=c" });
});
"#;
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/actions.ts", "import { action } from \"@snapfire/fsr/host\";\n\nexport const save = action(async ({ input }) => ({ title: input.title, tag: input.tag }));\n"),
    ("tests/upload.spec.ts", spec),
  ]);
  let (failed, passed, summary) = run_within_a_minute(&dir);
  assert_eq!((failed, passed), (0, 1), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.316.
#[test]
fn a_failed_form_post_is_sent_back_to_the_page_and_its_next_render_shows_the_failure_once() {
  let spec = r#"import { ctx, expect, load, test } from "@snapfire/fsr/client/testing";

test("the page it was posted from renders the failure", async () => {
  await load("/", { ctx: ctx({}) });
  const posted = await fetch("/_sf/action/$root.save", { method: "POST", headers: { "content-type": "application/x-www-form-urlencoded", referer: "/" }, body: "_csrf=t&title=" });
  expect(posted.status).toEqual(303);
  expect(posted.headers.get("location")).toEqual("/");
  const shown = await (await fetch("/")).text();
  expect(shown.includes("invalid: a title is required"), shown).toBeTruthy();
  const next = await (await fetch("/")).text();
  expect(next.includes("a title is required"), "a failure is shown on one render").toBeFalsy();
  const called = await fetch("/_sf/action/$root.save", { method: "POST", headers: { "content-type": "application/json" }, body: "{\"title\":\"\"}" });
  expect(called.status, "a JSON caller is still answered the failure").toEqual(400);
});
"#;
  let dir = app(&[
    ("routes/page.tsx", "export default function Page({ action_failure }: { action_failure?: { kind: string; message: string } }) {\n  return <p>{action_failure ? `${action_failure.kind}: ${action_failure.message}` : \"page\"}</p>;\n}\n"),
    ("routes/actions.ts", "import { action, fail } from \"@snapfire/fsr/host\";\n\nexport const save = action(async ({ input }) => {\n  if (!input.title) fail(\"invalid\", \"a title is required\");\n  return { saved: true };\n});\n"),
    ("tests/failure.spec.ts", spec),
  ]);
  let (failed, passed, summary) = run_within_a_minute(&dir);
  assert_eq!((failed, passed), (0, 1), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.315.
#[test]
fn an_action_that_redirects_lands_on_a_render_of_its_target_made_after_it() {
  let spec = r##"import { action, navigate } from "@snapfire/fsr/client";
import { ctx, expect, load, test } from "@snapfire/fsr/client/testing";

test("the page the action sent its caller to shows what the action changed", async () => {
  await load("/", { ctx: ctx({ session: { n: 0 } }) });
  await navigate("/count");
  expect(document.querySelector("#n")?.textContent).toEqual("0");
  await navigate("/");
  await action("$root.bump")({});
  expect(window.location.pathname).toEqual("/count");
  expect(document.querySelector("#n")?.textContent).toEqual("1");
});
"##;
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p id=\"home\">home</p>;\n}\n"),
    ("routes/count/page.tsx", "export default function Count({ n }: { n: number }) {\n  return <p id=\"n\">{n}</p>;\n}\n"),
    ("routes/count/page.loader.ts", "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ session }: Ctx) {\n  return { n: session.n ?? 0 };\n}\n"),
    ("routes/actions.ts", "import { action, redirect } from \"@snapfire/fsr/host\";\n\nexport const bump = action(async ({ session }) => {\n  session.n = (session.n ?? 0) + 1;\n  redirect(\"/count\");\n});\n"),
    ("tests/redirect.spec.ts", spec),
  ]);
  let (failed, passed, summary) = run_within_a_minute(&dir);
  assert_eq!((failed, passed), (0, 1), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.321.
#[test]
fn a_form_reflects_its_action_method_and_enctype_as_in_a_browser() {
  let spec = r#"import { expect, test } from "@snapfire/fsr/client/testing";

test("action is the attribute resolved, method and enctype their keywords", () => {
  document.body.innerHTML = '<form id="f" action="/x" method="POST"></form><form id="bare"></form>';
  const form = document.getElementById("f") as HTMLFormElement;
  expect(new URL(form.action).pathname).toEqual("/x");
  expect(form.method).toEqual("post");
  expect(form.enctype).toEqual("application/x-www-form-urlencoded");
  const bare = document.getElementById("bare") as HTMLFormElement;
  expect(bare.action).toEqual(location.href);
  expect(bare.method).toEqual("get");
  form.action = "/y";
  form.method = "dialog";
  form.enctype = "multipart/form-data";
  expect([form.getAttribute("action"), form.method, form.enctype]).toEqual(["/y", "dialog", "multipart/form-data"]);
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/form.spec.ts", spec)]);
  let (failed, passed, summary) = run_within_a_minute(&dir);
  assert_eq!((failed, passed), (0, 1), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.322.
#[test]
fn an_element_and_the_document_answer_no_running_animation() {
  let spec = r#"import { expect, test } from "@snapfire/fsr/client/testing";

test("getAnimations answers an empty list", () => {
  const box = document.createElement("div");
  document.body.append(box);
  expect(box.getAnimations()).toEqual([]);
  expect(document.getAnimations()).toEqual([]);
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/animations.spec.ts", spec)]);
  let (failed, passed, summary) = run_within_a_minute(&dir);
  assert_eq!((failed, passed), (0, 1), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.325.
#[test]
fn a_form_with_an_invalid_control_is_held_back_and_its_control_says_why() {
  let spec = r#"import { expect, test } from "@snapfire/fsr/client/testing";

test("constraint validation stops a submit as a browser's does", () => {
  document.body.innerHTML = '<form id="f"><input id="name" name="name" required><input id="pick" name="pick"><button id="go">Go</button></form><form id="off" novalidate><input name="n" required></form>';
  const form = document.getElementById("f") as HTMLFormElement;
  const name = document.getElementById("name") as HTMLInputElement;
  const pick = document.getElementById("pick") as HTMLInputElement;
  const submitted: string[] = [];
  const invalid: string[] = [];
  form.addEventListener("submit", (e) => { e.preventDefault(); submitted.push("f"); });
  name.addEventListener("invalid", () => invalid.push("name"));
  expect([name.willValidate, name.validity.valid, name.validity.valueMissing]).toEqual([true, false, true]);
  expect(form.checkValidity()).toEqual(false);
  form.requestSubmit();
  expect(submitted).toEqual([]);
  expect(invalid.length > 0).toBeTruthy();
  name.value = "Ada";
  pick.setCustomValidity("pick a player");
  expect([pick.validity.customError, pick.validationMessage, pick.checkValidity()]).toEqual([true, "pick a player", false]);
  form.requestSubmit();
  expect(submitted).toEqual([]);
  pick.setCustomValidity("");
  expect(form.reportValidity()).toEqual(true);
  form.requestSubmit();
  expect(submitted).toEqual(["f"]);
  const off = document.getElementById("off") as HTMLFormElement;
  const sent: string[] = [];
  off.addEventListener("submit", (e) => { e.preventDefault(); sent.push("off"); });
  off.requestSubmit();
  expect(sent, "novalidate posts an invalid form").toEqual(["off"]);
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/validity.spec.ts", spec)]);
  let (failed, passed, summary) = run_within_a_minute(&dir);
  assert_eq!((failed, passed), (0, 1), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.328.
#[test]
fn a_click_submits_or_resets_a_form_whatever_the_spec_put_on_its_members() {
  let spec = r#"import { expect, fireEvent, test, userEvent } from "@snapfire/fsr/client/testing";

test("a submit button's click fires submit past a replaced requestSubmit", async () => {
  document.body.innerHTML = '<form id="f"><input name="n" value="a"><button id="go">Go</button><button id="clear" type="reset">Clear</button></form>';
  const form = document.getElementById("f") as HTMLFormElement;
  const seen: string[] = [];
  form.addEventListener("submit", (e) => { e.preventDefault(); seen.push(`submit:${(e as SubmitEvent).submitter?.id}`); });
  form.addEventListener("reset", () => seen.push("reset"));
  Object.defineProperty(form, "requestSubmit", { value: () => seen.push("requestSubmit"), configurable: true });
  Object.defineProperty(form, "reset", { value: () => seen.push("reset()"), configurable: true });
  await fireEvent.click(document.getElementById("go")!);
  await userEvent.click(document.getElementById("go")!);
  await fireEvent.click(document.getElementById("clear")!);
  expect(seen).toEqual(["submit:go", "submit:go", "reset"]);
});

test("a click fires submit past a requestSubmit replaced on the prototype", async () => {
  document.body.innerHTML = '<form id="f"><input name="n" required><button id="go">Go</button></form>';
  const form = document.getElementById("f") as HTMLFormElement;
  const seen: string[] = [];
  form.addEventListener("submit", (e) => { e.preventDefault(); seen.push("submit"); });
  const proto = Object.getPrototypeOf(form) as { requestSubmit: unknown };
  const kept = proto.requestSubmit;
  proto.requestSubmit = () => seen.push("requestSubmit");
  try {
    await fireEvent.click(document.getElementById("go")!);
    expect(seen, "an invalid form is still held back").toEqual([]);
    (form.querySelector("input") as HTMLInputElement).value = "a";
    await fireEvent.click(document.getElementById("go")!);
    expect(seen).toEqual(["submit"]);
  } finally {
    proto.requestSubmit = kept;
  }
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/activation.spec.ts", spec)]);
  let (failed, passed, summary) = run_within_a_minute(&dir);
  assert_eq!((failed, passed), (0, 2), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// GAPS 9.98.
#[test]
fn a_spec_tests_a_helper_only_a_loader_imports() {
  let spec = r#"import { expect, test } from "@snapfire/fsr/client/testing";
import { minutes } from "@src/duration";

test("the helper runs in the spec", () => {
  expect(minutes("1h 30m")).toEqual(90);
});
"#;
  let dir = app(&[
    ("routes/page.tsx", "export default function Page({ total }: { total: number }) {\n  return <p>{total}</p>;\n}\n"),
    ("routes/page.loader.ts", "import { minutes } from \"@src/duration\";\n\nexport async function load() {\n  return { total: minutes(\"2h\") };\n}\n"),
    ("src/duration.ts", "export function minutes(text: string): number {\n  let total = 0;\n  for (const part of text.split(\" \")) {\n    const n = Number(part.slice(0, -1));\n    total += part.endsWith(\"h\") ? n * 60 : n;\n  }\n  return total;\n}\n"),
    ("tests/duration.spec.ts", spec),
  ]);
  let (failed, passed, summary) = run_within_a_minute(&dir);
  assert_eq!((failed, passed), (0, 1), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.324.
#[test]
fn each_notice_an_action_leaves_reaches_the_page_as_an_event_even_when_it_repeats() {
  let spec = r##"import { action } from "@snapfire/fsr/client";
import { ctx, expect, load, test } from "@snapfire/fsr/client/testing";

test("two deletes in a row are announced twice", async () => {
  await load("/", { ctx: ctx({}) });
  const heard: string[] = [];
  document.addEventListener("sf:notice", (event) => heard.push((event as CustomEvent).detail.message));
  await action("$root.remove")({});
  await action("$root.remove")({});
  expect(heard).toEqual(["Deleted", "Deleted"]);
  expect(document.querySelector("#notice")?.getAttribute("data-message")).toEqual("Deleted");
});
"##;
  let dir = app(&[
    ("routes/page.tsx", "export default function Page({ action_notice }: { action_notice?: string }) {\n  return <p id=\"notice\" data-message={action_notice ?? \"\"}>list</p>;\n}\n"),
    ("routes/actions.ts", "import { action, notice, redirect } from \"@snapfire/fsr/host\";\n\nexport const remove = action(async () => {\n  notice(\"Deleted\");\n  redirect(\"/\");\n});\n"),
    ("tests/notice.spec.ts", spec),
  ]);
  let (failed, passed, summary) = run_within_a_minute(&dir);
  assert_eq!((failed, passed), (0, 1), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_key_beside_the_spread_context_and_the_data_is_refused() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "export async function load() {\n  return { name: \"Drill\" };\n}\n\nexport const meta = ({ data, locale }) => ({ title: `${data.name} ${locale}` });\n"),
    ("tests/page.test.ts", "import { load, meta } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"a locale written in the call\", async () => {\n  const c = ctx({});\n  const data = await load(c);\n  const head = meta({ ...c, data, locale: \"de\" });\n  expect(head.title).toEqual(\"Drill de\");\n});\n"),
  ]);
  let refused = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).map(|summary| summary.to_string()).unwrap_or_else(|e| e.to_string());
  assert!(refused.contains("`meta` was passed `locale` as \"de\", where its `ctx(...)` holds \"en\"") && refused.contains("another `ctx(...)` carries another value"), "{refused}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// DEFECTS 1.333 and 1.339 beside it: a test runs a `defaults` and a loader given a `ctx(...)` written in the call.
#[test]
fn a_body_test_runs_a_defaults_and_a_loader_given_a_context_written_in_the_call() {
  let dir = app(&[
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", "export async function load({ locale }) {\n  return { tone: locale };\n}\n\nexport const defaults = ({ data }) => ({ \"ui/tone\": data.tone });\n"),
    ("tests/page.test.ts", "import { defaults, load } from \"@routes/page.loader\";\nimport { ctx, expect, test } from \"@snapfire/fsr/testing\";\n\ntest(\"the defaults seed what the loader read\", async () => {\n  const data = await load(ctx({ locale: \"fr\" }));\n  expect(data.tone).toEqual(\"fr\");\n  const seeded = defaults({ data });\n  expect(seeded[\"ui/tone\"]).toEqual(\"fr\");\n});\n"),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}
