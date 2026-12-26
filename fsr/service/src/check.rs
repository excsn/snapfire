use snapfire_fsr_core::{Value, ValueMap};

use crate::contract::{Contract, Field, Type, TypeDef};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ContractError {
  /// A contract document that does not parse.
  #[error("{0}")]
  Json(String),
  #[error("no service `{0}` in the contract")]
  UnknownService(String),
  #[error("{path}: {reason}")]
  Cache { path: String, reason: String },
  #[error("service `{service}` has no method `{method}`")]
  UnknownMethod { service: String, method: String },
  #[error("contract names type `{name}` at {path}, which it does not define")]
  UnknownType { path: String, name: String },
  #[error("{path}: unknown field `{field}`")]
  UnknownField { path: String, field: String },
  #[error("{path}: missing field `{field}`")]
  MissingField { path: String, field: String },
  #[error("{path}: unknown variant `{tag}`, expected one of {expected}")]
  UnknownVariant { path: String, tag: String, expected: String },
  #[error("{path}: expected {expected}, found {found}")]
  Mismatch { path: String, expected: String, found: String },
  /// A value of the right type past a limit its field sets.
  #[error("{path}: {what}")]
  Limit { path: String, what: String },
  #[error("type `{name}` is already defined and `{file}` defines it again")]
  DuplicateType { name: String, file: String },
  #[error("service `{name}` is already defined and `{file}` defines it again")]
  DuplicateService { name: String, file: String },
}

fn kind_of(value: &Value) -> String {
  match value {
    Value::Null => "null".to_owned(),
    Value::Undefined => "undefined".to_owned(),
    Value::Bool(_) => "bool".to_owned(),
    Value::Int(v) => format!("int {v}"),
    Value::UInt(v) => format!("uint {v}"),
    Value::F32(_) => "f32".to_owned(),
    Value::F64(_) => "f64".to_owned(),
    Value::Str(_) => "str".to_owned(),
    Value::Bytes(_) => "bytes".to_owned(),
    Value::TypedArray(a) => format!("array<{}>", a.element().tag()),
    Value::Seq(_) => "list".to_owned(),
    Value::Map(_) => "map".to_owned(),
    Value::Variant { tag, .. } => format!("variant `{tag}`"),
    Value::Ref { .. } => "ref".to_owned(),
  }
}

fn field_path(path: &str, field: &str) -> String {
  if path.is_empty() {
    field.to_owned()
  } else {
    format!("{path}.{field}")
  }
}

fn int_in_range(value: &Value, low: i128, high: i128) -> bool {
  matches!(value, Value::Int(v) if *v >= low && *v <= high)
}

impl Contract {
  /// Every `Named` reference resolves. What the build runs once before writing
  /// the artifact, so a runtime lookup can trust the graph.
  pub fn validate(&self) -> Result<(), ContractError> {
    for (name, def) in &self.types {
      match def {
        TypeDef::Record { fields, .. } => {
          for field in fields {
            self.check_type(&field.ty, &field_path(name, &field.name))?;
          }
        }
        TypeDef::Union { variants } => {
          for variant in variants {
            if let Some(payload) = &variant.payload {
              self.check_type(payload, &field_path(name, &variant.tag))?;
            }
          }
        }
      }
    }
    for (service_name, service) in &self.services {
      for (method_name, method) in &service.methods {
        let path = format!("{service_name}.{method_name}");
        for param in &method.params {
          self.check_type(&param.ty, &field_path(&path, &param.name))?;
        }
        self.check_type(&method.returns, &format!("{path}()"))?;
        if let Some(cache) = &method.cache {
          cache.policy().map_err(|error| ContractError::Cache { path: path.clone(), reason: error.to_string() })?;
        }
      }
    }
    Ok(())
  }

  fn check_type(&self, ty: &Type, path: &str) -> Result<(), ContractError> {
    match ty {
      Type::Named(name) => {
        if self.types.contains_key(name) {
          Ok(())
        } else {
          Err(ContractError::UnknownType { path: path.to_owned(), name: name.clone() })
        }
      }
      Type::Optional(inner) | Type::List(inner) | Type::Map(inner) => self.check_type(inner, path),
      _ => Ok(()),
    }
  }

  pub fn check_value(&self, ty: &Type, value: &Value, path: &str) -> Result<(), ContractError> {
    let mismatch = |expected: String| ContractError::Mismatch {
      path: path.to_owned(),
      expected,
      found: kind_of(value),
    };

    let ok = match ty {
      Type::Null => matches!(value, Value::Null),
      Type::Bool => matches!(value, Value::Bool(_)),
      Type::I32 => int_in_range(value, i32::MIN as i128, i32::MAX as i128),
      Type::I64 => int_in_range(value, i64::MIN as i128, i64::MAX as i128),
      Type::I128 => matches!(value, Value::Int(_)),
      Type::U32 => int_in_range(value, 0, u32::MAX as i128),
      Type::U64 => int_in_range(value, 0, u64::MAX as i128),
      Type::U128 => matches!(value, Value::UInt(_)) || int_in_range(value, 0, i128::MAX),
      Type::F32 => matches!(value, Value::F32(_)),
      Type::F64 => matches!(value, Value::F64(_)),
      Type::Dynamic => true,
      Type::Str => matches!(value, Value::Str(_)),
      Type::Bytes => matches!(value, Value::Bytes(_)),
      Type::Array(element) => value.as_typed_array().is_some_and(|(held, _)| held == *element),
      Type::Optional(inner) => {
        return match value {
          Value::Null | Value::Undefined => Ok(()),
          _ => self.check_value(inner, value, path),
        }
      }
      Type::List(inner) => {
        let Value::Seq(items) = value else { return Err(mismatch(ty.describe())) };
        for (i, item) in items.iter().enumerate() {
          self.check_value(inner, item, &format!("{path}[{i}]"))?;
        }
        return Ok(());
      }
      Type::Map(values) => {
        let Value::Map(map) = value else { return Err(mismatch(ty.describe())) };
        for (key, item) in map {
          self.check_value(values, item, &field_path(path, key))?;
        }
        return Ok(());
      }
      Type::Named(name) => {
        let Some(def) = self.types.get(name) else {
          return Err(ContractError::UnknownType { path: path.to_owned(), name: name.clone() });
        };
        return match def {
          TypeDef::Record { fields, .. } => {
            let Value::Map(map) = value else { return Err(mismatch(name.clone())) };
            for field in fields {
              match map.get(&field.name) {
                Some(item) => self.check_field(field, item, &field_path(path, &field.name))?,
                None if matches!(field.ty, Type::Optional(_)) => {}
                None => {
                  return Err(ContractError::MissingField {
                    path: path.to_owned(),
                    field: field.name.clone(),
                  })
                }
              }
            }
            for key in map.keys() {
              if !fields.iter().any(|f| *f.name == **key) {
                return Err(ContractError::UnknownField {
                  path: path.to_owned(),
                  field: key.to_string(),
                });
              }
            }
            Ok(())
          }
          TypeDef::Union { variants } => {
            let Value::Variant { tag, payload } = value else { return Err(mismatch(name.clone())) };
            let Some(variant) = variants.iter().find(|v| &v.tag == tag) else {
              return Err(ContractError::UnknownVariant {
                path: path.to_owned(),
                tag: tag.clone(),
                expected: variants.iter().map(|v| v.tag.as_str()).collect::<Vec<_>>().join(", "),
              });
            };
            match (&variant.payload, payload) {
              (None, None) => Ok(()),
              (Some(ty), Some(value)) => self.check_value(ty, value, &field_path(path, tag)),
              (Some(ty), None) => Err(ContractError::Mismatch {
                path: field_path(path, tag),
                expected: ty.describe(),
                found: "no payload".to_owned(),
              }),
              (None, Some(value)) => Err(ContractError::Mismatch {
                path: field_path(path, tag),
                expected: "no payload".to_owned(),
                found: kind_of(value),
              }),
            }
          }
        };
      }
    };

    if ok {
      Ok(())
    } else {
      Err(mismatch(ty.describe()))
    }
  }

  /// `value` against the type of `field` and then against its limits. A null or an absent value has no limits to keep.
  fn check_field(&self, field: &Field, value: &Value, path: &str) -> Result<(), ContractError> {
    self.check_value(&field.ty, value, path)?;
    match &field.limits {
      Some(limits) if !matches!(value, Value::Null | Value::Undefined) => crate::limits::check(limits, value).map_err(|what| ContractError::Limit { path: path.to_owned(), what }),
      _ => Ok(()),
    }
  }

  /// The one call the plan-file validator, the registry and any generated stub
  /// all go through. An optional parameter may be omitted.
  pub fn check_call(&self, service: &str, method: &str, args: &ValueMap) -> Result<(), ContractError> {
    let Some(entry) = self.services.get(service) else {
      return Err(ContractError::UnknownService(service.to_owned()));
    };
    let Some(signature) = entry.methods.get(method) else {
      return Err(ContractError::UnknownMethod {
        service: service.to_owned(),
        method: method.to_owned(),
      });
    };

    let path = format!("{service}.{method}");
    for param in &signature.params {
      match args.get(&param.name) {
        Some(value) => self.check_field(param, value, &field_path(&path, &param.name))?,
        None if matches!(param.ty, Type::Optional(_)) => {}
        None => {
          return Err(ContractError::MissingField { path: path.clone(), field: param.name.clone() })
        }
      }
    }
    for key in args.keys() {
      if !signature.params.iter().any(|p| *p.name == **key) {
        return Err(ContractError::UnknownField { path: path.clone(), field: key.to_string() });
      }
    }
    Ok(())
  }

  pub fn check_return(&self, service: &str, method: &str, value: &Value) -> Result<(), ContractError> {
    let Some(signature) = self.method(service, method) else {
      return Err(ContractError::UnknownMethod {
        service: service.to_owned(),
        method: method.to_owned(),
      });
    };
    self.check_value(&signature.returns, value, &format!("{service}.{method}()"))
  }

  /// Rewrites `value` in place where JSON's one number type left a shape the
  /// contract names exactly: an integral number for an `F64` or `F32` field
  /// becomes that float, since no JSON encoder can spell `320.0` and a float
  /// with nothing after the point for an integer field becomes that integer,
  /// since a JavaScript number is a double whatever it holds. Nothing else
  /// changes; `check_value` reports what remains.
  pub fn conform(&self, ty: &Type, value: &mut Value) {
    match ty {
      Type::I32 | Type::I64 | Type::I128 | Type::U32 | Type::U64 | Type::U128 => {
        if let Some(i) = whole(value) {
          *value = Value::Int(i);
        }
      }
      Type::F64 => {
        if let Some(f) = integral(value) {
          *value = Value::F64(f);
        }
      }
      Type::F32 => {
        if let Some(f) = integral(value) {
          *value = Value::F32(f as f32);
        }
      }
      Type::Optional(inner) => {
        if !matches!(value, Value::Null | Value::Undefined) {
          self.conform(inner, value);
        }
      }
      Type::List(inner) => {
        if let Value::Seq(items) = value {
          for item in items {
            self.conform(inner, item);
          }
        }
      }
      Type::Map(inner) => {
        if let Value::Map(map) = value {
          for item in map.values_mut() {
            self.conform(inner, item);
          }
        }
      }
      Type::Named(name) => match self.types.get(name) {
        Some(TypeDef::Record { fields, open }) => {
          if let Value::Map(map) = value {
            if *open {
              map.retain(|key, _| fields.iter().any(|field| *field.name == **key));
            }
            for field in fields {
              if let Some(item) = map.get_mut(&field.name) {
                self.conform(&field.ty, item);
              }
            }
          }
        }
        Some(TypeDef::Union { variants }) => {
          if let Value::Variant { tag, payload: Some(payload) } = value {
            if let Some(ty) = variants.iter().find(|v| &v.tag == tag).and_then(|v| v.payload.as_ref()) {
              self.conform(ty, payload);
            }
            return;
          }
          if matches!(value, Value::Variant { .. }) {
            return;
          }
          if let Value::Str(text) = &*value {
            if let Some(unit) = variants.iter().find(|v| v.payload.is_none() && v.tag == text.as_str()) {
              *value = Value::Variant { tag: unit.tag.clone(), payload: None };
              return;
            }
          }
          let fitting: Vec<(&str, Value)> = variants
            .iter()
            .filter_map(|v| {
              let ty = v.payload.as_ref()?;
              let mut candidate = value.clone();
              self.conform(ty, &mut candidate);
              self.check_value(ty, &candidate, "").ok().map(|_| (v.tag.as_str(), candidate))
            })
            .collect();
          if let [(tag, payload)] = fitting.as_slice() {
            *value = Value::Variant { tag: (*tag).to_owned(), payload: Some(Box::new(payload.clone())) };
          }
        }
        None => {}
      },
      _ => {}
    }
  }

  /// `conform` for a value whose scalars are all text because the encoding
  /// carries nothing else: a form body, a query string. A string that parses
  /// as the declared type becomes it, an empty one against an optional
  /// becomes null and anything else is left for [`Contract::check_value`] to
  /// refuse. Never call it on a value that arrived typed, since a string
  /// where a number is declared is then a real mismatch.
  /// A form posts a name once per value, so a field the reader saw more than
  /// once arrives as a list of its texts. A field declared as a list takes
  /// each of them. One declared otherwise keeps the last. A single text where
  /// a list is declared is a list of one.
  pub fn conform_text(&self, ty: &Type, value: &mut Value) {
    if !matches!(ty, Type::List(_) | Type::Optional(_)) {
      last_of_repeated(value);
    }
    match ty {
      Type::List(inner) => {
        if matches!(value, Value::Str(_)) {
          *value = Value::seq(vec![std::mem::replace(value, Value::Null)]);
        }
        if let Value::Seq(items) = value {
          for item in items.iter_mut() {
            self.conform_text(inner, item);
          }
        }
      }
      Type::Optional(inner) => {
        if matches!(value, Value::Str(s) if s.is_empty()) {
          *value = Value::Null;
          return;
        }
        if !matches!(value, Value::Null) {
          self.conform_text(inner, value);
        }
      }
      Type::Named(name) => {
        if let (Some(TypeDef::Record { fields, .. }), Value::Map(map)) = (self.types.get(name), &mut *value) {
          for field in fields {
            if let Some(item) = map.get_mut(&field.name) {
              self.conform_text(&field.ty, item);
            }
          }
        }
      }
      Type::Bool => {
        if let Value::Str(text) = value {
          match text.as_str() {
            "on" | "true" | "1" | "yes" => *value = Value::Bool(true),
            "off" | "false" | "0" | "no" => *value = Value::Bool(false),
            _ => {}
          }
        }
      }
      Type::I32 | Type::I64 | Type::I128 | Type::U32 | Type::U64 | Type::U128 => {
        if let Value::Str(text) = value {
          if let Ok(n) = text.trim().parse::<i128>() {
            *value = Value::Int(n);
          }
        }
      }
      Type::F32 | Type::F64 => {
        if let Value::Str(text) = value {
          if let Ok(f) = text.trim().parse::<f64>() {
            *value = match ty {
              Type::F32 => Value::F32(f as f32),
              _ => Value::F64(f),
            };
          }
        }
      }
      _ => {}
    }
    self.conform(ty, value);
  }

  /// Drops every field of `value` that the record it is read as does not declare, at any depth and whether the record is open or closed. It is for a value another server wrote, which may carry more than the type names.
  pub fn narrow(&self, ty: &Type, value: &mut Value) {
    match ty {
      Type::Optional(inner) => self.narrow(inner, value),
      Type::List(inner) => {
        if let Value::Seq(items) = value {
          for item in items {
            self.narrow(inner, item);
          }
        }
      }
      Type::Map(inner) => {
        if let Value::Map(map) = value {
          for item in map.values_mut() {
            self.narrow(inner, item);
          }
        }
      }
      Type::Named(name) => match self.types.get(name) {
        Some(TypeDef::Record { fields, .. }) => {
          if let Value::Map(map) = value {
            map.retain(|key, _| fields.iter().any(|field| *field.name == **key));
            for field in fields {
              if let Some(item) = map.get_mut(&field.name) {
                self.narrow(&field.ty, item);
              }
            }
          }
        }
        Some(TypeDef::Union { variants }) => {
          if let Value::Variant { tag, payload: Some(payload) } = value {
            if let Some(ty) = variants.iter().find(|v| &v.tag == tag).and_then(|v| v.payload.as_ref()) {
              self.narrow(ty, payload);
            }
          }
        }
        None => {}
      },
      _ => {}
    }
  }

  /// `conform` against a method's return type; an unknown method changes nothing.
  pub fn conform_return(&self, service: &str, method: &str, value: &mut Value) {
    if let Some(signature) = self.method(service, method) {
      self.conform(&signature.returns, value);
    }
  }
}

/// What holds a value against one of `contract`'s types by name, for a body that reads an answer as that type: the value conformed to it or why it is not one. `Item[]` names a list of `Item`. A field of the value that the type does not name is dropped. A name the contract has no type for is refused.
pub fn type_checks(contract: std::sync::Arc<Contract>) -> snapfire_fsr_core::ext::TypeChecks {
  snapfire_fsr_core::ext::TypeChecks::new(move |name, mut value| {
    let base = name.trim_end_matches("[]");
    if !contract.types.contains_key(base) {
      return Err(format!("the contract has no type `{base}`; a type an answer is read as is declared under `schemas/`"));
    }
    let mut ty = Type::Named(base.to_owned());
    for _ in 0..(name.len() - base.len()) / 2 {
      ty = Type::List(Box::new(ty));
    }
    contract.narrow(&ty, &mut value);
    contract.conform(&ty, &mut value);
    contract.check_value(&ty, &value, "answer").map_err(|e| e.to_string())?;
    Ok(value)
  })
}

/// A form field posted more than once, read as the last value it was posted with, which is what a field read as one value takes. Anything else is left alone.
pub fn last_of_repeated(value: &mut Value) {
  if let Value::Seq(items) = value {
    if let Some(last) = items.iter().last().cloned() {
      if items.iter().all(|item| matches!(item, Value::Str(_))) {
        *value = last;
      }
    }
  }
}

/// Each field of a form that a declared type did not read, as [`last_of_repeated`] reads it: the input of an action or a handler that declares none.
pub fn last_of_each_repeated(value: &mut Value) {
  if let Value::Map(fields) = value {
    for (_, field) in fields.iter_mut() {
      last_of_repeated(field);
    }
  }
}

/// A float holding a whole number, as that integer; anything else is left alone.
fn whole(value: &Value) -> Option<i128> {
  let f = match value {
    Value::F64(f) => *f,
    Value::F32(f) => *f as f64,
    _ => return None,
  };
  (f.fract() == 0.0 && f.is_finite() && f.abs() < 9007199254740992.0).then(|| f as i128)
}

fn integral(value: &Value) -> Option<f64> {
  match value {
    Value::Int(n) => Some(*n as f64),
    Value::UInt(n) => Some(*n as f64),
    _ => None,
  }
}
