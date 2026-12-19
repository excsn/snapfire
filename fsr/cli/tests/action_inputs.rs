use std::path::PathBuf;

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::{build, write, Options};
use snapfire_fsr_core::{Value, ValueMap};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::Host;
use snapfire_fsr_runtime::{FailureKind, SessionCell};

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

const PAGE: &str = "export default function Page() {\n  return <p>pay</p>;\n}\n";

const SCHEMA: &str = "export interface Payment {\n  invoice: string;\n  amount: number;\n}\n";

const HEAD: &str = "import { action } from \"@snapfire/fsr/host\";\nimport type { ActionCtx } from \"@snapfire/fsr/host\";\nimport type { Payment } from \"../../schemas/payment\";\n";

const ROUTE: &str = r#"import { action } from "@snapfire/fsr/host";

export const POST = action<{ invoice: string; amount: number }>(async ({ input }) => {
  return { amount: input.amount };
});
"#;

fn project(actions: &str) -> PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-action-inputs-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let app = root.join("app");
  for (path, text) in [("routes/pay/page.tsx", PAGE), ("routes/pay/actions.ts", &format!("{HEAD}{actions}")), ("routes/api/pay/route.ts", ROUTE), ("schemas/payment.ts", SCHEMA)] {
    let file = app.join(path);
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

fn payment(fields: &[(&str, Value)]) -> Value {
  let mut map = ValueMap::default();
  for (name, value) in fields {
    map.insert((*name).to_owned(), value.clone());
  }
  Value::Map(map)
}

/// Calls `pay.pay` with a well-typed input, one with a wrong field type and one missing a field.
fn checks_the_input(actions: &str) {
  let root = project(actions);
  let host = boot(&root);
  let runtime = tokio::runtime::Runtime::new().unwrap();
  let good = payment(&[("invoice", Value::str("inv-1")), ("amount", Value::F64(12.5))]);
  let answered = runtime.block_on(host.call_action("pay.pay", SessionCell::default(), good));
  assert_eq!(answered.as_ref().ok(), Some(&Value::F64(12.5)), "the body runs on a well-typed input: {answered:?}");
  let wrong_type = payment(&[("invoice", Value::str("inv-1")), ("amount", Value::str("twelve"))]);
  let missing = payment(&[("invoice", Value::str("inv-1"))]);
  for (case, input) in [("a wrong field type", wrong_type), ("a missing field", missing)] {
    let err = runtime.block_on(host.call_action("pay.pay", SessionCell::default(), input)).err().unwrap_or_else(|| panic!("the action took {case}"));
    assert_eq!(err.kind, FailureKind::Invalid, "{case}: {}", err.message);
    assert!(err.message.contains("amount"), "{case} names the field: {}", err.message);
  }
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_input_named_by_a_schema_interface_is_checked() {
  checks_the_input("export const pay = action(async ({ input }: ActionCtx<Payment>) => {\n  return input.amount;\n});\n");
}

#[test]
fn an_input_written_inline_as_the_type_argument_is_checked() {
  checks_the_input("export const pay = action<{ invoice: string; amount: number }>(async ({ input }) => {\n  return input.amount;\n});\n");
}

#[test]
fn an_input_written_inline_on_the_parameter_is_checked() {
  checks_the_input("export const pay = action(async ({ input }: ActionCtx<{ invoice: string; amount: number }>) => {\n  return input.amount;\n});\n");
}

#[test]
fn an_input_named_by_a_type_alias_in_the_module_is_checked() {
  checks_the_input("type Charge = { invoice: string; amount: number };\nexport const pay = action(async ({ input }: ActionCtx<Charge>) => {\n  return input.amount;\n});\n");
}

#[test]
fn an_input_named_by_an_interface_in_the_module_is_checked() {
  checks_the_input("interface Refund {\n  invoice: string;\n  amount: number;\n}\nexport const pay = action<Refund>(async ({ input }) => {\n  return input.amount;\n});\n");
}

#[test]
fn a_route_handler_input_written_inline_is_checked() {
  let root = project("");
  let host = boot(&root);
  let runtime = tokio::runtime::Runtime::new().unwrap();
  let good = payment(&[("invoice", Value::str("inv-1")), ("amount", Value::F64(3.0))]);
  let answered = runtime.block_on(host.call_handler("POST", "/api/pay", SessionCell::default(), good)).unwrap_or_else(|e| panic!("{e}"));
  assert_eq!(answered, payment(&[("amount", Value::F64(3.0))]));
  for input in [payment(&[("invoice", Value::str("inv-1")), ("amount", Value::str("three"))]), payment(&[("invoice", Value::str("inv-1"))])] {
    let err = runtime.block_on(host.call_handler("POST", "/api/pay", SessionCell::default(), input)).err().expect("the handler refuses the input");
    assert_eq!(err.kind, FailureKind::Invalid, "{}", err.message);
    assert!(err.message.contains("amount"), "{}", err.message);
  }
  std::fs::remove_dir_all(&root).unwrap();
}

const NESTED: &str = "type Line = { sku: string; qty: number };\ntype Lines = Line[];\ninterface Address {\n  city: string;\n}\ntype Note = Memo;\ntype Memo = { text: string };\nexport const pay = action<{ lines: Lines; ship?: Address; note: Note }>(async ({ input }) => {\n  return input.lines[0].qty;\n});\n";

fn order(qty: Value, city: Option<Value>, text: Value) -> Value {
  let line = payment(&[("sku", Value::str("a-1")), ("qty", qty)]);
  let mut fields = vec![("lines", Value::seq(vec![line])), ("note", payment(&[("text", text)]))];
  if let Some(city) = city {
    fields.push(("ship", payment(&[("city", city)])));
  }
  payment(&fields)
}

#[test]
fn a_local_type_a_field_names_is_checked_at_its_path() {
  let root = project(NESTED);
  let host = boot(&root);
  let runtime = tokio::runtime::Runtime::new().unwrap();
  let call = |input: Value| runtime.block_on(host.call_action("pay.pay", SessionCell::default(), input));
  let answered = call(order(Value::F64(2.0), Some(Value::str("Oslo")), Value::str("hi")));
  assert_eq!(answered.as_ref().ok(), Some(&Value::F64(2.0)), "{answered:?}");
  assert_eq!(call(order(Value::F64(2.0), None, Value::str("hi"))).ok(), Some(Value::F64(2.0)), "the optional field may be absent");
  for (case, input, path) in [
    ("a wrong type in an array element", order(Value::str("two"), None, Value::str("hi")), "qty"),
    ("a wrong type under an optional field", order(Value::F64(2.0), Some(Value::F64(7.0)), Value::str("hi")), "city"),
    ("a wrong type through a chain of aliases", order(Value::F64(2.0), None, Value::F64(1.0)), "text"),
  ] {
    let err = call(input).err().unwrap_or_else(|| panic!("the action took {case}"));
    assert_eq!(err.kind, FailureKind::Invalid, "{case}: {}", err.message);
    assert!(err.message.contains(path), "{case} names `{path}`: {}", err.message);
  }
  let missing = payment(&[("lines", Value::seq(vec![payment(&[("sku", Value::str("a-1"))])])), ("note", payment(&[("text", Value::str("hi"))]))]);
  let err = call(missing).err().expect("the action took a line missing `qty`");
  assert_eq!(err.kind, FailureKind::Invalid, "{}", err.message);
  assert!(err.message.contains("qty"), "{}", err.message);
  std::fs::remove_dir_all(&root).unwrap();
}

const INLINE_NESTED: &str = "export const pay = action<{ lines: { sku: string; qty: number; dims?: { kg: number } }[]; ship?: { city: string } }>(async ({ input }) => {\n  return input.lines[0].qty;\n});\n";

fn shipment(qty: Value, dims: Option<Value>, city: Option<Value>) -> Value {
  let mut line = vec![("sku", Value::str("a-1")), ("qty", qty)];
  if let Some(kg) = dims {
    line.push(("dims", payment(&[("kg", kg)])));
  }
  let mut fields = vec![("lines", Value::seq(vec![payment(&line)]))];
  if let Some(city) = city {
    fields.push(("ship", payment(&[("city", city)])));
  }
  payment(&fields)
}

#[test]
fn an_object_type_written_inline_in_a_field_is_checked_at_its_path() {
  let root = project(INLINE_NESTED);
  let host = boot(&root);
  let runtime = tokio::runtime::Runtime::new().unwrap();
  let call = |input: Value| runtime.block_on(host.call_action("pay.pay", SessionCell::default(), input));
  let answered = call(shipment(Value::F64(2.0), Some(Value::F64(1.5)), Some(Value::str("Oslo"))));
  assert_eq!(answered.as_ref().ok(), Some(&Value::F64(2.0)), "{answered:?}");
  assert_eq!(call(shipment(Value::F64(2.0), None, None)).ok(), Some(Value::F64(2.0)), "the optional fields may be absent");
  for (case, input, path) in [
    ("a wrong type in an inline array element", shipment(Value::str("two"), None, None), "qty"),
    ("a wrong type in an inline object nested in another", shipment(Value::F64(2.0), Some(Value::str("heavy")), None), "kg"),
    ("a wrong type under an optional inline field", shipment(Value::F64(2.0), None, Some(Value::F64(7.0))), "city"),
    ("a missing field in an inline array element", payment(&[("lines", Value::seq(vec![payment(&[("sku", Value::str("a-1"))])]))]), "qty"),
  ] {
    let err = call(input).err().unwrap_or_else(|| panic!("the action took {case}"));
    assert_eq!(err.kind, FailureKind::Invalid, "{case}: {}", err.message);
    assert!(err.message.contains(path), "{case} names `{path}`: {}", err.message);
  }
  std::fs::remove_dir_all(&root).unwrap();
}
