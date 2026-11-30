//! A settings struct listed for a client key by key: its kind, its default, its range or choices and what it does.
//! `#[derive(Options)]` from `snapfire_fsr_macros` writes [`Options`] for a struct and [`OptionKind`] for a unit enum.

use crate::record::{ContractType, Field, FromNativeValue, IntoNativeValue, Type, TypeDef, Types, define_once};
use crate::{Value, ValueMap};

/// One key a settings struct takes.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionInfo {
  /// The key as the settings are written, its serde name.
  pub key: String,
  /// `boolean`, `integer`, `number`, `string` or `array`.
  pub kind: String,
  /// The default value's text: a string as it is, anything else as JSON, empty for none.
  pub default: String,
  pub min: Option<f64>,
  pub max: Option<f64>,
  /// The values the key takes when it takes a fixed set.
  pub values: Vec<String>,
  pub description: String,
}

/// A settings struct that lists its keys.
pub trait Options {
  fn options() -> Vec<OptionInfo>;
}

/// The kind a field's type is listed as and the values it takes when they are a fixed set.
pub trait OptionKind {
  fn kind() -> &'static str;

  fn values() -> Vec<String> {
    Vec::new()
  }
}

macro_rules! kind {
  ($name:literal: $($t:ty),*) => {$(
    impl OptionKind for $t {
      fn kind() -> &'static str {
        $name
      }
    }
  )*};
}

kind!("boolean": bool);
kind!("integer": u8, u16, u32, u64, usize, i8, i16, i32, i64, isize);
kind!("number": f32, f64);
kind!("string": String, &str, char);

impl<T: OptionKind> OptionKind for Option<T> {
  fn kind() -> &'static str {
    T::kind()
  }

  fn values() -> Vec<String> {
    T::values()
  }
}

impl<T: OptionKind> OptionKind for Vec<T> {
  fn kind() -> &'static str {
    "array"
  }

  fn values() -> Vec<String> {
    T::values()
  }
}

/// `value` serialized, the object the derive reads each default from. A value that does not serialize to an object
/// answers an empty one.
pub fn serialized<T: serde::Serialize>(value: &T) -> serde_json::Map<String, serde_json::Value> {
  match serde_json::to_value(value) {
    Ok(serde_json::Value::Object(map)) => map,
    _ => serde_json::Map::new(),
  }
}

/// A default's text: a string as it is, null as nothing, a whole number without a fraction and anything else as JSON.
pub fn default_text(value: Option<&serde_json::Value>) -> String {
  match value {
    None | Some(serde_json::Value::Null) => String::new(),
    Some(serde_json::Value::String(text)) => text.clone(),
    Some(serde_json::Value::Number(n)) => match n.as_f64() {
      Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 => format!("{}", f as i64),
      _ => n.to_string(),
    },
    Some(other) => other.to_string(),
  }
}

/// `"a, b"` as `["a", "b"]`.
pub fn choices(list: &str) -> Vec<String> {
  list.split(',').map(str::trim).filter(|c| !c.is_empty()).map(str::to_owned).collect()
}

const FIELDS: [&str; 7] = ["key", "kind", "default", "min", "max", "values", "description"];

impl IntoNativeValue for OptionInfo {
  fn into_native_value(self) -> Value {
    let mut map = ValueMap::default();
    map.insert(String::from(FIELDS[0]), self.key.into_native_value());
    map.insert(String::from(FIELDS[1]), self.kind.into_native_value());
    map.insert(String::from(FIELDS[2]), self.default.into_native_value());
    map.insert(String::from(FIELDS[3]), self.min.into_native_value());
    map.insert(String::from(FIELDS[4]), self.max.into_native_value());
    map.insert(String::from(FIELDS[5]), self.values.into_native_value());
    map.insert(String::from(FIELDS[6]), self.description.into_native_value());
    Value::Map(map)
  }
}

impl FromNativeValue for OptionInfo {
  fn from_native_value(value: Value) -> Option<Self> {
    let Value::Map(map) = value else { return None };
    let field = |name: &str| map.get(name).cloned().unwrap_or(Value::Null);
    Some(OptionInfo {
      key: FromNativeValue::from_native_value(field(FIELDS[0]))?,
      kind: FromNativeValue::from_native_value(field(FIELDS[1]))?,
      default: FromNativeValue::from_native_value(field(FIELDS[2]))?,
      min: FromNativeValue::from_native_value(field(FIELDS[3]))?,
      max: FromNativeValue::from_native_value(field(FIELDS[4]))?,
      values: FromNativeValue::from_native_value(field(FIELDS[5]))?,
      description: FromNativeValue::from_native_value(field(FIELDS[6]))?,
    })
  }
}

impl ContractType for OptionInfo {
  fn contract_type() -> Type {
    Type::named("OptionInfo")
  }

  fn define(types: &mut Types) {
    let def = TypeDef::record(vec![
      Field::new(FIELDS[0], String::contract_type()).present(true),
      Field::new(FIELDS[1], String::contract_type()).present(true),
      Field::new(FIELDS[2], String::contract_type()).present(true),
      Field::new(FIELDS[3], <Option<f64>>::contract_type()).present(true),
      Field::new(FIELDS[4], <Option<f64>>::contract_type()).present(true),
      Field::new(FIELDS[5], <Vec<String>>::contract_type()).present(true),
      Field::new(FIELDS[6], String::contract_type()).present(true),
    ]);
    define_once(types, "OptionInfo", def);
  }
}
