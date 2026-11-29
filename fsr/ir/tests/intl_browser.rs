//! The Rust half of each `Intl` form the lowerer reads, against what Chrome answers for the same call. `fixtures/intl_chrome.json` was recorded with `browserc eval` in HeadlessChrome 153, `fixtures/intl_chrome_currency.json` and `fixtures/intl_chrome_dates.json` in HeadlessChrome 158: `k` names the form, `loc` the locale, `a` the arguments and `o` the options.

use snapfire_fsr_core::Value;
use snapfire_fsr_ir::{Ambient, Extensions};

/// Where fsr's data is known to differ from Chrome's, by form, locale (`*` for any), options and an argument the call must be given (empty for any). Reported, not failed. CLDR 49, which Chrome 158 does not carry yet, makes `es-ES` ordinals of 1, 3, 21 and 23 `one`, writes `en-IN` times with `PM` where CLDR 48 wrote `pm` and gives CHF the narrow symbol `Fr.`. Its date patterns write `ko` numeric dates `y/M/d` where CLDR 48 wrote `y. M. d.`, `tr` dates `d.M.y` where it wrote `dd.MM.y`, `th` times with `น.` after the minutes, `fr` hours `HH` where it wrote `HH 'h'`, a two-digit year alone in English as `’yy`, `hi` dates without the comma before the year, `ar` eras first and UTC's short name in `fr` and `ar` as `TU` and `التوقيت العالمي`.
const KNOWN: &[(&str, &str, &str, &str)] = &[
  ("intl.date", "en-IN", r#"{"dateStyle":"medium","timeStyle":"short"}"#, ""),
  ("intl.plural", "es-ES", r#"{"type":"ordinal"}"#, ""),
  ("intl.date", "en-IN", r#"{"timeStyle":"short"}"#, ""),
  ("intl.date", "en-IN", r#"{"timeStyle":"medium"}"#, ""),
  ("intl.date", "en-IN", r#"{"dateStyle":"short","timeStyle":"short"}"#, ""),
  ("intl.date", "en-IN", r#"{"dateStyle":"long","timeStyle":"short"}"#, ""),
  ("intl.date", "en-IN", r#"{"dateStyle":"full","timeStyle":"medium"}"#, ""),
  ("intl.currency", "*", r#"{"display":"narrowSymbol"}"#, "CHF"),
  ("intl.date", "hi", r#"{"dateStyle":"long","timeStyle":"short","hourCycle":"h11","timeZone":"UTC"}"#, ""),
  ("intl.date", "ar-EG", r#"{"dateStyle":"medium","timeStyle":"long","timeZone":"UTC"}"#, ""),
  ("intl.date", "fr", r#"{"dateStyle":"medium","timeStyle":"long","timeZone":"UTC"}"#, ""),
  ("intl.date", "ko", r#"{"dateStyle":"short","timeStyle":"short","hour12":true,"timeZone":"UTC"}"#, ""),
  ("intl.date", "ar-EG", r#"{"era":"long","year":"numeric","month":"long","day":"numeric","timeZone":"UTC"}"#, ""),
  ("intl.date", "hi", r#"{"era":"long","year":"numeric","month":"long","day":"numeric","timeZone":"UTC"}"#, ""),
  ("intl.date", "th", r#"{"hour":"2-digit","minute":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "th", r#"{"hour":"numeric","minute":"2-digit","hour12":false,"timeZone":"UTC"}"#, ""),
  ("intl.date", "th", r#"{"hour":"numeric","minute":"2-digit","hourCycle":"h23","timeZone":"UTC"}"#, ""),
  ("intl.date", "th", r#"{"hour":"numeric","minute":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "th", r#"{"hour":"numeric","minute":"2-digit","timeZoneName":"long","timeZone":"UTC"}"#, ""),
  ("intl.date", "ar-EG", r#"{"hour":"numeric","minute":"2-digit","timeZoneName":"short","timeZone":"UTC"}"#, ""),
  ("intl.date", "fr", r#"{"hour":"numeric","minute":"2-digit","timeZoneName":"short","timeZone":"UTC"}"#, ""),
  ("intl.date", "th", r#"{"hour":"numeric","minute":"2-digit","timeZoneName":"short","timeZone":"UTC"}"#, ""),
  ("intl.date", "fr", r#"{"hour":"numeric","timeZone":"UTC"}"#, ""),
  ("intl.date", "fr", r#"{"month":"long","year":"numeric","hour":"numeric","timeZone":"UTC"}"#, ""),
  ("intl.date", "th", r#"{"month":"short","day":"numeric","hour":"numeric","minute":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "ar-EG", r#"{"timeStyle":"long","timeZone":"UTC"}"#, ""),
  ("intl.date", "fr", r#"{"timeStyle":"long","timeZone":"UTC"}"#, ""),
  ("intl.date", "th", r#"{"timeStyle":"short","hour12":false,"timeZone":"UTC"}"#, ""),
  ("intl.date", "th", r#"{"timeStyle":"short","hourCycle":"h23","timeZone":"UTC"}"#, ""),
  ("intl.date", "ko", r#"{"year":"2-digit","month":"2-digit","day":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "ko", r#"{"year":"2-digit","month":"numeric","day":"numeric","timeZone":"UTC"}"#, ""),
  ("intl.date", "tr", r#"{"year":"2-digit","month":"numeric","day":"numeric","timeZone":"UTC"}"#, ""),
  ("intl.date", "en-GB", r#"{"year":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "en-US", r#"{"year":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "ko", r#"{"year":"numeric","month":"2-digit","day":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "ko", r#"{"year":"numeric","month":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "hi", r#"{"year":"numeric","month":"long","day":"numeric","hour":"numeric","minute":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "th", r#"{"year":"numeric","month":"long","day":"numeric","hour":"numeric","minute":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "ko", r#"{"year":"numeric","month":"numeric","day":"numeric","hour":"numeric","minute":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "th", r#"{"year":"numeric","month":"numeric","day":"numeric","hour":"numeric","minute":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "tr", r#"{"year":"numeric","month":"numeric","day":"numeric","hour":"numeric","minute":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "ko", r#"{"year":"numeric","month":"numeric","day":"numeric","timeZone":"UTC"}"#, ""),
  ("intl.date", "tr", r#"{"year":"numeric","month":"numeric","day":"numeric","timeZone":"UTC"}"#, ""),
  ("intl.date", "ko", r#"{"year":"numeric","month":"numeric","timeZone":"UTC"}"#, ""),
  ("intl.date", "th", r#"{"year":"numeric","month":"short","day":"numeric","hour":"numeric","minute":"2-digit","timeZone":"UTC"}"#, ""),
  ("intl.date", "ar-EG", r#"{"year":"numeric","month":"short","day":"numeric","timeZoneName":"short","timeZone":"UTC"}"#, ""),
  ("intl.date", "fr", r#"{"year":"numeric","month":"short","day":"numeric","timeZoneName":"short","timeZone":"UTC"}"#, ""),
];

fn to_value(json: &serde_json::Value) -> Value {
  match json {
    serde_json::Value::Null => Value::Null,
    serde_json::Value::Bool(b) => Value::Bool(*b),
    serde_json::Value::Number(n) => Value::F64(n.as_f64().unwrap()),
    serde_json::Value::String(s) => Value::str(s.clone()),
    serde_json::Value::Array(items) => Value::Seq(items.iter().map(to_value).collect()),
    serde_json::Value::Object(map) => Value::Map(map.iter().map(|(k, v)| (k.clone(), to_value(v))).collect()),
  }
}

fn rendered(value: &Value) -> String {
  match value {
    Value::Str(s) => s.to_string(),
    Value::Int(n) => n.to_string(),
    Value::F64(f) => format!("{}", *f as i64),
    other => format!("{other:?}"),
  }
}

/// The member and arguments the lowerer writes for one case.
fn call(case: &serde_json::Value) -> (String, Vec<Value>) {
  let mut options = case["o"].as_object().cloned().unwrap_or_default();
  options.insert("locale".to_owned(), case["loc"].clone());
  if case["k"] == "date" {
    if let Some(style) = options.remove("dateStyle") {
      options.insert("style".to_owned(), style);
    }
  }
  let mut args: Vec<Value> = case["a"].as_array().unwrap().iter().map(to_value).collect();
  args.push(to_value(&serde_json::Value::Object(options)));
  (format!("intl.{}", case["k"].as_str().unwrap()), args)
}

#[test]
fn every_intl_form_the_lowerer_reads_formats_as_chrome_does() {
  agrees_with_chrome(include_str!("fixtures/intl_chrome.json"));
}

#[test]
fn every_currency_formats_as_chrome_does() {
  agrees_with_chrome(include_str!("fixtures/intl_chrome_currency.json"));
}

#[test]
fn every_date_option_formats_as_chrome_does() {
  agrees_with_chrome(include_str!("fixtures/intl_chrome_dates.json"));
}

fn agrees_with_chrome(fixture: &str) {
  let fixture: serde_json::Value = serde_json::from_str(fixture).unwrap();
  let registry = Extensions::standard();
  let ambient = Ambient::default().now(0).catalogs(None);
  let mut wrong = Vec::new();
  let mut known = Vec::new();
  for case in fixture["cases"].as_array().unwrap() {
    let (name, args) = call(case);
    let got = match registry.call(&name, &ambient, &args) {
      Ok(out) => rendered(&out),
      Err(e) => format!("fails: {}", e.message),
    };
    let want = match &case["out"] {
      serde_json::Value::String(s) => s.clone(),
      other => other.to_string(),
    };
    if got != want {
      let line = format!("{name} {} {} {}: {got:?}, Chrome {want:?}", case["loc"], case["a"], case["o"]);
      let loc = case["loc"].as_str().unwrap();
      let options = case["o"].to_string();
      let given = |arg: &str| arg.is_empty() || case["a"].as_array().is_some_and(|args| args.iter().any(|a| a.as_str() == Some(arg)));
      match KNOWN.iter().any(|(k, l, o, arg)| *k == name && (*l == "*" || *l == loc) && *o == options && given(arg)) {
        true => known.push(line),
        false => wrong.push(line),
      }
    }
  }
  for line in &known {
    eprintln!("known CLDR difference: {line}");
  }
  assert!(wrong.is_empty(), "{} of {} differ:\n{}", wrong.len(), fixture["cases"].as_array().unwrap().len(), wrong.join("\n"));
}
