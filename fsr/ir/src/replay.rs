//! The key an `Intl` call's result is recorded under, so the browser's copy of a hydrating component answers the same call with the server's result. `@snapfire/fsr/client/replay` writes the same key from the call's JavaScript values.

use snapfire_fsr_core::json::write_number;
use snapfire_fsr_core::value::typed;
use snapfire_fsr_core::Value;

/// What every key starts with, so a recorded call reads apart from a hoisted value's `module|id` key.
pub const PREFIX: &str = "$i";

/// `PREFIX` and `call`, `[form, locales, options, ...inputs]`, written as JSON with an object's keys sorted by UTF-16 code unit, `undefined` left out of an object and written `null` elsewhere, every number and integer as `String(n)` writes it and a date as its milliseconds.
pub fn key(call: &Value) -> String {
  let mut out = String::from(PREFIX);
  write(&mut out, call);
  out
}

fn write(out: &mut String, value: &Value) {
  match value {
    Value::Null | Value::Undefined | Value::Bytes(_) | Value::TypedArray(_) | Value::Ref { .. } => out.push_str("null"),
    Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
    Value::Int(n) => out.push_str(&n.to_string()),
    Value::UInt(n) => out.push_str(&n.to_string()),
    Value::F32(n) => write_number(out, f64::from(*n)),
    Value::F64(n) => write_number(out, *n),
    Value::Str(s) => out.push_str(&serde_json::to_string(s.as_str()).unwrap_or_default()),
    Value::Seq(items) => {
      out.push('[');
      for (i, item) in items.iter().enumerate() {
        if i > 0 {
          out.push(',');
        }
        write(out, item);
      }
      out.push(']');
    }
    Value::Map(map) => {
      let mut keys: Vec<&str> = map.iter().filter(|(_, v)| !matches!(v, Value::Undefined)).map(|(k, _)| k.as_ref()).collect();
      keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
      out.push('{');
      for (i, k) in keys.iter().enumerate() {
        if i > 0 {
          out.push(',');
        }
        out.push_str(&serde_json::to_string(k).unwrap_or_default());
        out.push(':');
        write(out, map.get(*k).unwrap_or(&Value::Undefined));
      }
      out.push('}');
    }
    Value::Variant { tag, payload } if tag == typed::DATE || tag == typed::BIGINT => write(out, payload.as_deref().unwrap_or(&Value::Undefined)),
    Value::Variant { .. } => out.push_str("null"),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_call_is_written_as_the_browser_writes_it() {
    let mut options = snapfire_fsr_core::ValueMap::default();
    options.insert("type", Value::str("ordinal"));
    options.insert("currency", Value::Undefined);
    options.insert("Z", Value::Int(1));
    let call = Value::seq(vec![Value::str("PluralRules#select"), Value::str("es-ES"), Value::Map(options), Value::F64(3.0), Value::F64(0.1), Value::F64(1e21), Value::str("\"a\"\n")]);
    assert_eq!(key(&call), r#"$i["PluralRules#select","es-ES",{"Z":1,"type":"ordinal"},3,0.1,1e+21,"\"a\"\n"]"#);
  }
}
