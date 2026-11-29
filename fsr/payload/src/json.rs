use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{json, Map as JsonMap, Value as Json};
use snapfire_fsr_core::value::typed;
use snapfire_fsr_core::{RefKind, TypedElement, Value, ValueMap};
use std::fmt;

/// Largest integer JSON carries without loss, 2^53 - 1.
const JSON_SAFE_INT: i128 = 9_007_199_254_740_991;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeError(pub String);

impl fmt::Display for DecodeError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "payload json decode: {}", self.0)
  }
}

impl std::error::Error for DecodeError {}

fn err(msg: impl Into<String>) -> DecodeError {
  DecodeError(msg.into())
}

fn tag(name: &str, fields: Vec<(&str, Json)>) -> Json {
  let mut map = JsonMap::new();
  map.insert("$".to_owned(), Json::String(name.to_owned()));
  for (k, v) in fields {
    map.insert(k.to_owned(), v);
  }
  Json::Object(map)
}

fn f64_to_json(v: f64) -> Json {
  if v.is_nan() {
    tag("f", vec![("v", json!("nan"))])
  } else if v == f64::INFINITY {
    tag("f", vec![("v", json!("inf"))])
  } else if v == f64::NEG_INFINITY {
    tag("f", vec![("v", json!("-inf"))])
  } else if v.fract() == 0.0 {
    tag("f", vec![("v", json!(v))])
  } else {
    json!(v)
  }
}

pub fn value_to_json(value: &Value) -> Json {
  match value {
    Value::Null => Json::Null,
    Value::Undefined => tag("undef", vec![]),
    Value::Bool(v) => json!(v),
    Value::Int(v) => {
      if (-JSON_SAFE_INT..=JSON_SAFE_INT).contains(v) {
        json!(*v as i64)
      } else {
        tag("i", vec![("v", json!(v.to_string()))])
      }
    }
    Value::UInt(v) => match i128::try_from(*v) {
      Ok(i) => value_to_json(&Value::Int(i)),
      Err(_) => tag("u", vec![("v", json!(v.to_string()))]),
    },
    Value::F32(v) => {
      if v.is_nan() {
        tag("f32", vec![("v", json!("nan"))])
      } else if *v == f32::INFINITY {
        tag("f32", vec![("v", json!("inf"))])
      } else if *v == f32::NEG_INFINITY {
        tag("f32", vec![("v", json!("-inf"))])
      } else {
        tag("f32", vec![("v", json!(*v as f64))])
      }
    }
    Value::F64(v) => f64_to_json(*v),
    Value::Str(v) => json!(v.as_str()),
    Value::Bytes(v) => tag("b", vec![("v", json!(B64.encode(v)))]),
    Value::TypedArray(a) => tag("ta", vec![("k", json!(a.element().tag())), ("v", json!(B64.encode(a.as_le_bytes())))]),
    Value::Seq(items) => Json::Array(items.iter().map(value_to_json).collect()),
    Value::Map(map) => {
      if map.contains_key("$") {
        let entries: Vec<Json> = map.iter().filter(|(_, v)| !matches!(v, Value::Undefined)).map(|(k, v)| json!([k, value_to_json(v)])).collect();
        tag("m", vec![("v", Json::Array(entries))])
      } else {
        let mut out = JsonMap::new();
        for (k, v) in map {
          if !matches!(v, Value::Undefined) {
            out.insert(k.to_string(), value_to_json(v));
          }
        }
        Json::Object(out)
      }
    }
    Value::Variant { tag: t, payload } => match payload {
      None => tag("var", vec![("t", json!(t))]),
      Some(p) => tag("var", vec![("t", json!(t)), ("p", value_to_json(p))]),
    },
    Value::Ref { kind, id } => {
      let k = match kind {
        RefKind::Action => "action",
        RefKind::Module => "module",
      };
      tag("ref", vec![("k", json!(k)), ("id", json!(id))])
    }
  }
}

/// The plain value a typed variant's payload stands for: a `$map` as the object its pairs key by `String(key)`, a `$set` as its array, a `$date` as its milliseconds, a `$url` as its href, a `$bigint` as its integer, an `$arraybuffer` and a `$dataview` as an array of their bytes and a `$regexp` as the object a body holds one as. A `$temporal` stays the variant, which is the value the server holds.
fn typed_payload(tag: &str, payload: &Json) -> Result<Value, DecodeError> {
  let value = json_to_value(payload)?;
  match tag {
    typed::MAP => {
      let Value::Seq(pairs) = value else { return Err(err("tag `$map` field `p` must be an array of pairs")) };
      let mut out = ValueMap::default();
      for pair in pairs.iter() {
        let Value::Seq(kv) = pair else { return Err(err("tag `$map` entries must be pairs")) };
        let (Some(key), Some(value)) = (kv.first(), kv.get(1)) else { return Err(err("tag `$map` entries must be pairs")) };
        let key = match key {
          Value::Str(s) => s.to_string(),
          Value::Int(n) => n.to_string(),
          Value::UInt(n) => n.to_string(),
          Value::Bool(b) => b.to_string(),
          Value::Null => "null".to_owned(),
          Value::Undefined => "undefined".to_owned(),
          _ => return Err(err("tag `$map` keys must be strings, integers, booleans or null")),
        };
        out.insert(key, value.clone());
      }
      Ok(Value::Map(out))
    }
    typed::SET => match value {
      v @ Value::Seq(_) => Ok(v),
      _ => Err(err("tag `$set` field `p` must be an array")),
    },
    typed::DATE => match value {
      v @ (Value::Int(_) | Value::UInt(_) | Value::F64(_) | Value::F32(_)) => Ok(v),
      _ => Err(err("tag `$date` field `p` must be a number")),
    },
    typed::BIGINT => match value {
      v @ (Value::Int(_) | Value::UInt(_)) => Ok(v),
      Value::Str(s) => s.parse::<i128>().map(Value::Int).map_err(|_| err("tag `$bigint` field `p` must be an integer")),
      _ => Err(err("tag `$bigint` field `p` must be an integer")),
    },
    typed::URL => match value {
      v @ Value::Str(_) => Ok(v),
      _ => Err(err("tag `$url` field `p` must be a string")),
    },
    typed::TEMPORAL => match &value {
      Value::Seq(parts) if parts.len() == 2 && parts.iter().all(|p| matches!(p, Value::Str(_))) => Ok(Value::Variant { tag: typed::TEMPORAL.to_owned(), payload: Some(Box::new(value)) }),
      _ => Err(err("tag `$temporal` field `p` must be a type name and a string")),
    },
    typed::ARRAY_BUFFER | typed::DATA_VIEW => match value {
      Value::Bytes(bytes) => {
        let kind = if tag == typed::DATA_VIEW { snapfire_fsr_core::value::Collection::View } else { snapfire_fsr_core::value::Collection::Buffer };
        Ok(Value::Seq(snapfire_fsr_core::ValueSeq::from(bytes.iter().map(|byte| Value::F64(f64::from(*byte))).collect::<Vec<_>>()).with_kind(kind)))
      }
      _ => Err(err(format!("tag `{tag}` field `p` must be bytes"))),
    },
    typed::REGEXP => match &value {
      Value::Seq(parts) => match parts.as_slice() {
        [Value::Str(pattern), Value::Str(flags)] => {
          let mut map = ValueMap::default();
          map.insert(typed::REGEX.to_owned(), Value::Str(pattern.clone()));
          map.insert(typed::REGEX_FLAGS.to_owned(), Value::Str(flags.clone()));
          map.insert("lastIndex".to_owned(), Value::F64(0.0));
          Ok(Value::Map(map))
        }
        _ => Err(err("tag `$regexp` field `p` must be a source and flags")),
      },
      _ => Err(err("tag `$regexp` field `p` must be a source and flags")),
    },
    _ => unreachable!("typed_payload takes a typed tag"),
  }
}

fn field<'a>(map: &'a JsonMap<String, Json>, name: &str, tag: &str) -> Result<&'a Json, DecodeError> {
  map.get(name).ok_or_else(|| err(format!("tag `{tag}` missing field `{name}`")))
}

fn str_field<'a>(map: &'a JsonMap<String, Json>, name: &str, tag: &str) -> Result<&'a str, DecodeError> {
  field(map, name, tag)?.as_str().ok_or_else(|| err(format!("tag `{tag}` field `{name}` must be a string")))
}

fn decode_tagged(name: &str, map: &JsonMap<String, Json>) -> Result<Value, DecodeError> {
  match name {
    "i" => {
      let v: i128 = str_field(map, "v", name)?.parse().map_err(|_| err("tag `i` holds a non-integer"))?;
      Ok(Value::Int(v))
    }
    "u" => {
      let v: u128 = str_field(map, "v", name)?.parse().map_err(|_| err("tag `u` holds a non-integer"))?;
      Ok(Value::uint(v))
    }
    "f" => match field(map, "v", name)? {
      Json::String(s) => match s.as_str() {
        "nan" => Ok(Value::F64(f64::NAN)),
        "inf" => Ok(Value::F64(f64::INFINITY)),
        "-inf" => Ok(Value::F64(f64::NEG_INFINITY)),
        other => Err(err(format!("tag `f` unknown symbol `{other}`"))),
      },
      v => v.as_f64().map(Value::F64).ok_or_else(|| err("tag `f` field `v` must be a number")),
    },
    "f32" => match field(map, "v", name)? {
      Json::String(s) => match s.as_str() {
        "nan" => Ok(Value::F32(f32::NAN)),
        "inf" => Ok(Value::F32(f32::INFINITY)),
        "-inf" => Ok(Value::F32(f32::NEG_INFINITY)),
        other => Err(err(format!("tag `f32` unknown symbol `{other}`"))),
      },
      v => v.as_f64().map(|f| Value::F32(f as f32)).ok_or_else(|| err("tag `f32` field `v` must be a number")),
    },
    "b" => {
      let bytes = B64.decode(str_field(map, "v", name)?).map_err(|_| err("tag `b` holds invalid base64"))?;
      Ok(Value::Bytes(bytes))
    }
    "ta" => {
      let kind = str_field(map, "k", name)?;
      let element = TypedElement::of_tag(kind).ok_or_else(|| err(format!("unknown typed array kind `{kind}`")))?;
      let bytes = B64.decode(str_field(map, "v", name)?).map_err(|_| err("tag `ta` holds invalid base64"))?;
      let length = bytes.len();
      Value::typed_array(element, bytes).ok_or_else(|| err(format!("typed array `{kind}` byte length {length} not a multiple of {}", element.bytes())))
    }
    "m" => {
      let entries = field(map, "v", name)?.as_array().ok_or_else(|| err("tag `m` field `v` must be an array"))?;
      let mut out = ValueMap::default();
      for entry in entries {
        let pair = entry.as_array().filter(|p| p.len() == 2).ok_or_else(|| err("tag `m` entries must be pairs"))?;
        let key = pair[0].as_str().ok_or_else(|| err("tag `m` keys must be strings"))?;
        out.insert(key.to_owned(), json_to_value(&pair[1])?);
      }
      Ok(Value::Map(out))
    }
    "var" => {
      let t = str_field(map, "t", name)?.to_owned();
      if typed::ALL.contains(&t.as_str()) {
        return typed_payload(&t, field(map, "p", name)?);
      }
      let payload = match map.get("p") {
        None => None,
        Some(p) => Some(Box::new(json_to_value(p)?)),
      };
      Ok(Value::Variant { tag: t, payload })
    }
    "ref" => {
      let kind = match str_field(map, "k", name)? {
        "action" => RefKind::Action,
        "module" => RefKind::Module,
        other => return Err(err(format!("unknown ref kind `{other}`"))),
      };
      Ok(Value::Ref { kind, id: str_field(map, "id", name)?.to_owned() })
    }
    "undef" => Ok(Value::Undefined),
    other => Err(err(format!("unknown tag `{other}`"))),
  }
}

pub fn json_to_value(json: &Json) -> Result<Value, DecodeError> {
  match json {
    Json::Null => Ok(Value::Null),
    Json::Bool(v) => Ok(Value::Bool(*v)),
    Json::Number(n) => {
      if let Some(v) = n.as_i64() {
        Ok(Value::Int(v.into()))
      } else if let Some(v) = n.as_u64() {
        Ok(Value::Int(v.into()))
      } else {
        Ok(Value::F64(n.as_f64().ok_or_else(|| err("unrepresentable number"))?))
      }
    }
    Json::String(v) => Ok(Value::str(v.clone())),
    Json::Array(items) => {
      let mut out = Vec::with_capacity(items.len());
      for item in items {
        out.push(json_to_value(item)?);
      }
      Ok(Value::seq(out))
    }
    Json::Object(map) => {
      if let Some(Json::String(name)) = map.get("$") {
        decode_tagged(name.clone().as_str(), map)
      } else {
        let mut out = ValueMap::default();
        for (k, v) in map {
          out.insert(k.clone(), json_to_value(v)?);
        }
        Ok(Value::Map(out))
      }
    }
  }
}
