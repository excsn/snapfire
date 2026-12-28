use std::path::PathBuf;

use snapfire_fsr_cli::test::Summary;
use snapfire_fsr_cli::{test, Options};

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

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

const LOADER: &str = "export async function load({ services }: Ctx) {\n  const product = await services.shop.getProduct({ id: \"1\" });\n  return { name: product.name };\n}\n";

const ACTIONS: &str = "import { action } from \"@snapfire/fsr/host\";\n\nexport const look = action(async ({ services }) => {\n  await services.shop.getProduct({ id: \"1\" });\n  return null;\n});\n";

fn app(spec_file: &str, spec: &str) -> PathBuf {
  snapfire_fsr_test_internal::use_build_tools();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-body-mocks-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  let dir = root.join("app");
  let files = [
    ("importmap.json", r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js"}}"#),
    ("clients/shop.openapi.json", SHOP),
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("routes/page.loader.ts", LOADER),
    ("routes/actions.ts", ACTIONS),
    (spec_file, spec),
  ];
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::write(root.join("config/fsr.common.toml"), "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"body-mocks-key\"\nttl = \"1h\"\n\n[clients.shop]\nbase_url = \"http://127.0.0.1:9\"\n").unwrap();
  for (name, source) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

fn run(spec: &str) -> Result<Summary, String> {
  run_file("tests/page.test.ts", spec)
}

fn run_file(spec_file: &str, spec: &str) -> Result<Summary, String> {
  let dir = app(spec_file, spec);
  let outcome = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).map_err(|e| e.to_string());
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
  outcome
}

const HEAD: &str = "import { load } from \"@routes/page.loader\";\nimport { look } from \"@routes/actions\";\nimport { ctx, expect, fn, test } from \"@snapfire/fsr/testing\";\n\n";

/// DEFECTS 1.276
#[test]
fn a_stub_answer_reads_the_names_the_test_binds() {
  let spec = format!(
    "{HEAD}const product = {{ id: \"1\", name: \"coat\" }};\n\n\
test(\"a value answer reads a const of the test\", async () => {{\n  const name = \"hat\";\n  const c = ctx({{ services: {{ shop: {{ getProduct: {{ ...product, name }} }} }} }});\n  const data = await load(c);\n  expect(data.name).toEqual(\"hat\");\n}});\n\n\
test(\"a function answer reads a const of the test\", async () => {{\n  const name = \"scarf\";\n  const c = ctx({{ services: {{ shop: {{ getProduct: (args) => ({{ id: args.id, name }}) }} }} }});\n  const data = await load(c);\n  expect(data.name).toEqual(\"scarf\");\n}});\n\n\
test.each([[\"boot\"], [\"sock\"]])(\"a value answer reads the row's %s\", async (name) => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: {{ ...product, name }} }} }} }});\n  const data = await load(c);\n  expect(data.name).toEqual(name);\n}});\n\n\
test(\"a mock function's implementation reads a const of the test\", async () => {{\n  const name = \"glove\";\n  const getProduct = fn();\n  getProduct.mockImplementation(() => ({{ ...product, name }}));\n  const c = ctx({{ services: {{ shop: {{ getProduct }} }} }});\n  const data = await load(c);\n  expect(data.name).toEqual(\"glove\");\n}});\n\n\
test(\"a value answer reads a file fixture\", async () => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: product }} }} }});\n  const data = await load(c);\n  expect(data.name).toEqual(\"coat\");\n}});\n"
  );
  let summary = run(&spec).unwrap();
  assert_eq!((summary.passed, summary.failed), (6, 0), "{summary}");
}

/// DEFECTS 1.277
#[test]
fn undefined_null_and_defined_match_as_in_javascript() {
  let spec = format!(
    "{HEAD}test(\"a field the call does not carry\", async () => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: {{ id: \"1\", name: \"coat\" }} }} }} }});\n  await look(c);\n  const args = c.trace.calls[0].args;\n  expect(args.colour).toBeUndefined();\n  expect(args.colour).not.toBeDefined();\n  expect(args.colour).not.toBeNull();\n  expect(args.id).toBeDefined();\n  expect(args.id).not.toBeUndefined();\n}});\n\n\
test(\"a null value\", async () => {{\n  const none = null;\n  expect(none).toBeNull();\n  expect(none).toBeDefined();\n  expect(none).not.toBeUndefined();\n}});\n\n\
test(\"a present field is not undefined\", async () => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: {{ id: \"1\", name: \"coat\" }} }} }} }});\n  await look(c);\n  expect(c.trace.calls[0].args.id).toBeUndefined();\n}});\n"
  );
  let summary = run(&spec).unwrap();
  assert_eq!((summary.passed, summary.failed), (2, 1), "{summary}");
  let shown = summary.to_string();
  assert!(shown.contains("Expected: undefined") && shown.contains("Received: \"1\""), "{shown}");
}

/// DEFECTS 1.306
#[test]
fn a_stub_for_a_method_the_contract_does_not_declare_fails_naming_it() {
  let spec = format!(
    "{HEAD}test(\"a stub beside the declared one\", async () => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: {{ id: \"1\", name: \"coat\" }}, listProducts: () => [] }} }} }});\n  await load(c);\n}});\n\n\
const listed = fn();\n\n\
test(\"a mock function for an undeclared method\", async () => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: {{ id: \"1\", name: \"coat\" }}, listProducts: listed }} }} }});\n  await load(c);\n}});\n\n\
test(\"a stub for an undeclared service\", async () => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: {{ id: \"1\", name: \"coat\" }} }}, stock: {{ count: 3n }} }} }});\n  await load(c);\n}});\n\n\
test(\"only declared stubs\", async () => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: {{ id: \"1\", name: \"coat\" }} }} }} }});\n  await load(c);\n}});\n"
  );
  let summary = run(&spec).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 3), "{summary}");
  let shown = summary.to_string();
  assert!(shown.contains("`shop.listProducts`"), "{shown}");
  assert!(shown.contains("`stock.count`"), "{shown}");
}

#[test]
fn anything_matches_neither_undefined_nor_null() {
  let spec = format!(
    "{HEAD}test(\"anything against an absent field, null and a value\", async () => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: {{ id: \"1\", name: \"coat\" }} }} }} }});\n  await look(c);\n  const args = c.trace.calls[0].args;\n  const none = null;\n  expect(args.colour).not.toEqual(expect.anything());\n  expect(none).not.toEqual(expect.anything());\n  expect(args.id).toEqual(expect.anything());\n  expect(args).toEqual({{ id: expect.anything() }});\n  expect(args.colour).not.toEqual(expect.any(String));\n  expect(none).toEqual(expect.any(Object));\n}});\n\n\
test(\"anything does not stand for an absent field\", async () => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: {{ id: \"1\", name: \"coat\" }} }} }} }});\n  await look(c);\n  expect(c.trace.calls[0].args.colour).toEqual(expect.anything());\n}});\n"
  );
  let summary = run(&spec).unwrap();
  let shown = summary.to_string();
  assert!(shown.contains("anything against an absent field, null and a value ... ok"), "{shown}");
  assert!(shown.contains("anything does not stand for an absent field ... FAILED"), "{shown}");
}

#[test]
fn a_function_stub_reads_a_let_as_it_stands_when_called_and_a_value_stub_as_it_stood_at_ctx() {
  let spec = format!(
    "{HEAD}let name: string;\nlet c: ReturnType<typeof ctx>;\nconst getProduct = fn();\n\n\
beforeEach(() => {{\n  name = \"coat\";\n  getProduct.mockImplementation(() => ({{ id: \"1\", name }}));\n}});\n\n\
test(\"a function stub reads the let reassigned after ctx\", async () => {{\n  const d = ctx({{ services: {{ shop: {{ getProduct: () => ({{ id: \"1\", name }}) }} }} }});\n  name = \"hat\";\n  const data = await load(d);\n  expect(data.name).toEqual(\"hat\");\n}});\n\n\
test(\"a value stub keeps the let as it stood at ctx\", async () => {{\n  const d = ctx({{ services: {{ shop: {{ getProduct: {{ id: \"1\", name }} }} }} }});\n  name = \"hat\";\n  const data = await load(d);\n  expect(data.name).toEqual(\"coat\");\n}});\n\n\
test(\"a mock function's implementation reads the let reassigned after it was given\", async () => {{\n  const d = ctx({{ services: {{ shop: {{ getProduct }} }} }});\n  name = \"scarf\";\n  const data = await load(d);\n  expect(data.name).toEqual(\"scarf\");\n}});\n\n\
describe(\"a ctx a hook built\", () => {{\n  beforeEach(() => {{\n    c = ctx({{ services: {{ shop: {{ getProduct: () => ({{ id: \"1\", name }}) }} }} }});\n  }});\n\n  test(\"its function stub reads the let the test reassigned\", async () => {{\n    name = \"glove\";\n    const data = await load(c);\n    expect(data.name).toEqual(\"glove\");\n  }});\n}});\n"
  );
  let spec = spec.replace("import { ctx, expect, fn, test }", "import { beforeEach, ctx, describe, expect, fn, test }");
  let summary = run(&spec).unwrap();
  assert_eq!((summary.passed, summary.failed), (4, 0), "{summary}");
}

#[test]
fn a_page_spec_stub_for_a_method_the_contract_does_not_declare_fails_naming_it() {
  let spec = "import { ctx, expect, load, test } from \"@snapfire/fsr/client/testing\";\n\n\
test(\"a stub beside the declared one\", async () => {\n  await load(\"/\", { ctx: ctx({ services: { shop: { getProduct: () => ({ id: \"1\", name: \"coat\" }), listProducts: () => [] } } }) });\n});\n\n\
test(\"a stub for an undeclared service\", async () => {\n  await load(\"/\", { ctx: ctx({ services: { shop: { getProduct: () => ({ id: \"1\", name: \"coat\" }) }, stock: { count: () => 3 } } }) });\n});\n\n\
test(\"only declared stubs\", async () => {\n  await load(\"/\", { ctx: ctx({ services: { shop: { getProduct: () => ({ id: \"1\", name: \"coat\" }) } } }) });\n  expect(document.body.textContent).toContain(\"page\");\n});\n";
  let summary = run_file("tests/page.spec.tsx", spec).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 2), "{summary}");
  let shown = summary.to_string();
  assert!(shown.contains("the test mocks `shop.listProducts`, which the contract does not declare"), "{shown}");
  assert!(shown.contains("the test mocks `stock.count`, which the contract does not declare"), "{shown}");
}

#[test]
fn any_object_matches_what_typeof_calls_an_object() {
  let spec = format!(
    "{HEAD}test(\"any(Object)\", async () => {{\n  const list = [1n, 2n];\n  const record = {{ id: \"1\" }};\n  const none = null;\n  expect(list).toEqual(expect.any(Object));\n  expect(record).toEqual(expect.any(Object));\n  expect({{ list }}).toEqual({{ list: expect.any(Object) }});\n  expect(none).toEqual(expect.any(Object));\n  expect(\"text\").not.toEqual(expect.any(Object));\n}});\n"
  );
  let summary = run(&spec).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
}

#[test]
fn a_spec_any_object_matches_what_typeof_calls_an_object() {
  let spec = "import { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"any(Object)\", () => {\n  expect([1, 2]).toEqual(expect.any(Object));\n  expect({ id: \"1\" }).toEqual(expect.any(Object));\n  expect(() => 1).not.toEqual(expect.any(Object));\n  expect(null).toEqual(expect.any(Object));\n  expect(\"text\").not.toEqual(expect.any(Object));\n});\n";
  let summary = run_file("tests/any.spec.ts", spec).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
}

#[test]
fn to_equal_reads_a_property_holding_undefined_as_absent_and_to_strict_equal_does_not() {
  let spec = format!(
    "{HEAD}test(\"undefined properties\", async () => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: {{ id: \"1\", name: \"coat\" }} }} }} }});\n  await look(c);\n  const args = c.trace.calls[0].args;\n  const seen = {{ id: args.id, colour: args.colour }};\n  expect(seen).toEqual({{ id: \"1\" }});\n  expect({{ id: \"1\" }}).toEqual(seen);\n  expect({{ inner: seen }}).toEqual({{ inner: {{ id: \"1\" }} }});\n  expect([seen]).toEqual([{{ id: \"1\" }}]);\n  expect(seen).not.toStrictEqual({{ id: \"1\" }});\n  expect({{ id: \"1\" }}).not.toStrictEqual(seen);\n  expect(seen).not.toEqual({{ id: \"1\", colour: \"red\" }});\n  expect(seen).not.toEqual({{ id: \"2\" }});\n}});\n"
  );
  let summary = run(&spec).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
}

#[test]
fn a_spec_to_equal_reads_a_property_holding_undefined_as_absent_and_to_strict_equal_does_not() {
  let spec = "import { expect, test } from \"@snapfire/fsr/client/testing\";\n\ntest(\"undefined properties\", () => {\n  const seen = { id: \"1\", colour: undefined };\n  expect(seen).toEqual({ id: \"1\" });\n  expect({ id: \"1\" }).toEqual(seen);\n  expect({ inner: seen }).toEqual({ inner: { id: \"1\" } });\n  expect(seen).not.toStrictEqual({ id: \"1\" });\n  expect({ id: \"1\" }).not.toStrictEqual(seen);\n  expect(seen).not.toEqual({ id: \"1\", colour: \"red\" });\n});\n";
  let summary = run_file("tests/equal.spec.ts", spec).unwrap();
  assert_eq!((summary.passed, summary.failed), (1, 0), "{summary}");
}

/// DEFECTS 1.323.
#[test]
fn a_mock_function_takes_its_answers_chained_on_its_declaration() {
  let spec = format!(
    "{HEAD}const failing = fn().mockRejectedValue({{ kind: \"invalid\", message: \"name taken\" }});\n\n\
test(\"a chained rejection fails the run with its kind\", async () => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: failing }} }} }});\n  await expect(load(c)).rejects.toMatchObject({{ kind: \"invalid\" }});\n}});\n\n\
test(\"a chain in a test answers once then from then on\", async () => {{\n  const getProduct = fn().mockResolvedValueOnce({{ id: \"1\", name: \"first\" }}).mockResolvedValue({{ id: \"1\", name: \"later\" }});\n  const c = ctx({{ services: {{ shop: {{ getProduct }} }} }});\n  const first = await load(c);\n  expect(first.name).toEqual(\"first\");\n  const second = await load(c);\n  expect(second.name).toEqual(\"later\");\n  const third = await load(c);\n  expect(third.name).toEqual(\"later\");\n}});\n"
  );
  let summary = run(&spec).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!((summary.passed, summary.failed), (2, 0), "{summary}");
}

/// DEFECTS 1.367.
#[test]
fn a_service_method_takes_a_plain_value_by_shorthand_as_it_does_by_its_key() {
  let spec = format!(
    "{HEAD}const product = {{ id: \"1\", name: \"coat\" }};\n\ntest(\"a value of the test by shorthand\", async () => {{\n  const getProduct = product;\n  const c = ctx({{ services: {{ shop: {{ getProduct }} }} }});\n  const data = await load(c);\n  expect(data.name).toEqual(\"coat\");\n}});\n\n\
test(\"the same value by its key\", async () => {{\n  const c = ctx({{ services: {{ shop: {{ getProduct: product }} }} }});\n  const data = await load(c);\n  expect(data.name).toEqual(\"coat\");\n}});\n\n\
test(\"a mock function by shorthand still records its calls\", async () => {{\n  const getProduct = fn(() => product);\n  const c = ctx({{ services: {{ shop: {{ getProduct }} }} }});\n  await look(c);\n  expect(getProduct).toHaveBeenCalledTimes(1);\n}});\n"
  );
  let summary = run(&spec).unwrap();
  assert_eq!((summary.passed, summary.failed), (3, 0), "{summary}");
}
