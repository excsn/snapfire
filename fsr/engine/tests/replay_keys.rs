//! The key the client's built `replay.js` writes for an `Intl` call, run in QuickJS, against the key the server records the same call's result under.

use proptest::prelude::*;
use rquickjs::{Context, Runtime};
use snapfire_fsr_core::{Value, ValueMap};

/// QuickJS with `replay.js`'s exports held as `globalThis.__replay`.
struct Browser {
  context: Context,
  /// Dropped last: QuickJS frees the context and every handle into it before its runtime.
  runtime: Runtime,
}

impl Browser {
  fn new() -> Self {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../host/embedded/client/replay.js");
    let source = std::fs::read_to_string(&path).unwrap();
    let runtime = Runtime::new().unwrap();
    let context = Context::full(&runtime).unwrap();
    let script = source.replace("export function ", "function ").replace("export const ", "const ").replace("//# sourceMappingURL", "//");
    context.with(|ctx| ctx.eval::<(), _>(format!("{script}\nglobalThis.__replay = {{ callKey, holdCalls, answered, toLocaleString }};")).unwrap_or_else(|_| panic!("{:?}", ctx.catch())));
    Self { context, runtime }
  }

  fn eval(&self, js: &str) -> String {
    let _ = &self.runtime;
    self.context.with(|ctx| ctx.eval::<String, _>(js).unwrap_or_else(|_| panic!("{js}: {:?}", ctx.catch())))
  }

  fn key(&self, call: &str) -> String {
    self.eval(&format!("__replay.callKey({call})"))
  }
}

thread_local! {
  static BROWSER: Browser = Browser::new();
}

fn browser(call: &str) -> String {
  BROWSER.with(|b| b.key(call))
}

/// `s` as a JavaScript string literal.
fn quoted(s: &str) -> String {
  let mut out = String::from("\"");
  for c in s.chars() {
    match c {
      '"' => out.push_str("\\\""),
      '\\' => out.push_str("\\\\"),
      c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
      c => out.push(c),
    }
  }
  out.push('"');
  out
}

fn map(entries: &[(&str, Value)]) -> Value {
  let mut map = ValueMap::default();
  for (k, v) in entries {
    map.insert(*k, v.clone());
  }
  Value::Map(map)
}

fn date(ms: f64) -> Value {
  Value::Variant { tag: snapfire_fsr_core::value::typed::DATE.to_owned(), payload: Some(Box::new(Value::F64(ms))) }
}

#[test]
fn the_browser_writes_the_key_the_server_records_a_call_under() {
  let cases: Vec<(&str, Value)> = vec![
    (r#"["NumberFormat#format", "en", undefined, 1234.5]"#, Value::seq(vec![Value::str("NumberFormat#format"), Value::str("en"), Value::Null, Value::F64(1234.5)])),
    (r#"["PluralRules#select", "es-ES", { type: "ordinal", z: undefined }, 3]"#, Value::seq(vec![Value::str("PluralRules#select"), Value::str("es-ES"), map(&[("type", Value::str("ordinal")), ("z", Value::Undefined)]), Value::Int(3)])),
    (r#"["Number#toLocaleString", ["fr-FR", "en"], { maximumFractionDigits: 0, style: "percent" }, -0.5]"#, Value::seq(vec![Value::str("Number#toLocaleString"), Value::seq(vec![Value::str("fr-FR"), Value::str("en")]), map(&[("style", Value::str("percent")), ("maximumFractionDigits", Value::Int(0))]), Value::F64(-0.5)])),
    (r#"["Date#toLocaleDateString", "en-US", { dateStyle: "medium", timeZone: "UTC" }, new Date(86400000)]"#, Value::seq(vec![Value::str("Date#toLocaleDateString"), Value::str("en-US"), map(&[("timeZone", Value::str("UTC")), ("dateStyle", Value::str("medium"))]), date(86_400_000.0)])),
    (r#"["DateTimeFormat#format", "en", null, 86400000]"#, Value::seq(vec![Value::str("DateTimeFormat#format"), Value::str("en"), Value::Null, date(86_400_000.0)])),
    (r#"["String#localeCompare", "sv", null, "ä\"\n", "z"]"#, Value::seq(vec![Value::str("String#localeCompare"), Value::str("sv"), Value::Null, Value::str("ä\"\n"), Value::str("z")])),
    (r#"["Number#toLocaleString", "en", null, 12345678901234567890n]"#, Value::seq(vec![Value::str("Number#toLocaleString"), Value::str("en"), Value::Null, Value::Int(12_345_678_901_234_567_890)])),
    (r#"["ListFormat#format", "en", { type: "unit" }, ["a", 1, null]]"#, Value::seq(vec![Value::str("ListFormat#format"), Value::str("en"), map(&[("type", Value::str("unit"))]), Value::seq(vec![Value::str("a"), Value::Int(1), Value::Null])])),
    (r#"["NumberFormat#format", "en", null, NaN, Infinity, 1e21, 1e-7, 0.1]"#, Value::seq(vec![Value::str("NumberFormat#format"), Value::str("en"), Value::Null, Value::F64(f64::NAN), Value::F64(f64::INFINITY), Value::F64(1e21), Value::F64(1e-7), Value::F64(0.1)])),
  ];
  for (js, value) in cases {
    assert_eq!(browser(js), snapfire_fsr_ir::replay::key(&value), "{js}");
  }
}

#[test]
fn a_held_call_answers_with_the_servers_result_and_any_other_computes() {
  BROWSER.with(|b| {
    let key = snapfire_fsr_ir::replay::key(&Value::seq(vec![Value::str("Number#toLocaleString"), Value::str("en"), Value::Null, Value::F64(5.0)]));
    let held = format!("__replay.holdCalls({{ {}: \"server's\", \"routes/page.tsx#default|0\": \"a hoisted value\" }})", quoted(&key));
    b.eval(&format!("{held}; \"\""));
    assert_eq!(b.eval("__replay.answered([\"Number#toLocaleString\", \"en\", undefined, 5], () => \"browser's\")"), "server's");
    assert_eq!(b.eval("__replay.answered([\"Number#toLocaleString\", \"en\", undefined, 6], () => \"browser's\")"), "browser's");
  });
}

proptest! {
  #[test]
  fn a_number_input_writes_the_same_key_on_both_sides(n in prop_oneof![any::<f64>(), (-1e6..1e6f64), (-1000i64..1000).prop_map(|i| i as f64 / 8.0)]) {
    let js = format!("[\"NumberFormat#format\", \"en\", null, {}]", if n.is_nan() { "NaN".to_owned() } else if n.is_infinite() { if n > 0.0 { "Infinity".to_owned() } else { "-Infinity".to_owned() } } else { format!("{n:e}") });
    let value = Value::seq(vec![Value::str("NumberFormat#format"), Value::str("en"), Value::Null, Value::F64(n)]);
    prop_assert_eq!(browser(&js), snapfire_fsr_ir::replay::key(&value), "{}", js);
  }

  #[test]
  fn a_string_input_writes_the_same_key_on_both_sides(s in "\\PC*") {
    let js = format!("[\"String#localeCompare\", \"en\", null, {}, \"b\"]", quoted(&s));
    let value = Value::seq(vec![Value::str("String#localeCompare"), Value::str("en"), Value::Null, Value::str(s.as_str()), Value::str("b")]);
    prop_assert_eq!(browser(&js), snapfire_fsr_ir::replay::key(&value), "{}", js);
  }
}
