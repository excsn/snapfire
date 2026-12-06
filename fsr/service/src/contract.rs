use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

pub use snapfire_fsr_core::record::{Field, Type, TypeDef, Types, Variant};
pub use snapfire_fsr_core::TypedElement;

/// Who a cached answer may be served to. `Private` bypasses the cache for
/// any identified call; `Shared` answers everyone alike; `Subject` keeps one
/// entry per subject.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Scope {
  #[default]
  Private,
  Shared,
  Subject,
}

impl Scope {
  pub fn as_str(&self) -> &'static str {
    match self {
      Self::Private => "private",
      Self::Shared => "shared",
      Self::Subject => "subject",
    }
  }
}

/// How long a method's answer may be reused, declared by the data owner on
/// the contract: `ttl` and `stale` in the duration spelling (`30s`, `5m`),
/// `tags` the writes that drop it, `scope` who may share it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Freshness {
  pub ttl: String,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub tags: Vec<String>,
  #[serde(default)]
  pub scope: Scope,
  /// A window after `ttl` in which the last answer is served while a refresh
  /// runs behind it; `shared` scope only.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub stale: Option<String>,
}

impl Freshness {
  pub fn ttl(ttl: impl Into<String>) -> Self {
    Self { ttl: ttl.into(), ..Default::default() }
  }

  pub fn tags<I, S>(mut self, tags: I) -> Self
  where
    I: IntoIterator<Item = S>,
    S: Into<String>,
  {
    self.tags = tags.into_iter().map(Into::into).collect();
    self
  }

  pub fn shared(mut self) -> Self {
    self.scope = Scope::Shared;
    self
  }

  pub fn per_subject(mut self) -> Self {
    self.scope = Scope::Subject;
    self
  }

  pub fn scope(mut self, scope: Scope) -> Self {
    self.scope = scope;
    self
  }

  pub fn stale(mut self, window: impl Into<String>) -> Self {
    self.stale = Some(window.into());
    self
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Method {
  #[serde(default)]
  pub params: Vec<Field>,
  pub returns: Type,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub cache: Option<Freshness>,
  /// The tags a successful call drops.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub writes: Vec<String>,
}

impl Method {
  pub fn new(params: Vec<Field>, returns: Type) -> Self {
    Self { params, returns, cache: None, writes: Vec::new() }
  }

  pub fn cached(mut self, freshness: Freshness) -> Self {
    self.cache = Some(freshness);
    self
  }

  pub fn writes<I, S>(mut self, tags: I) -> Self
  where
    I: IntoIterator<Item = S>,
    S: Into<String>,
  {
    self.writes = tags.into_iter().map(Into::into).collect();
    self
  }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Service {
  #[serde(default)]
  pub methods: IndexMap<String, Method>,
}

impl Service {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn method(mut self, name: impl Into<String>, method: Method) -> Self {
    self.methods.insert(name.into(), method);
    self
  }
}

/// The neutral artifact: what a TS subset extraction, a Rust derive export and
/// a proto or OpenAPI import all produce, plus what the TS stubs, the optional
/// Rust traits, the plan-file validation and the runtime marshalling all read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Contract {
  #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
  pub types: IndexMap<String, TypeDef>,
  #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
  pub services: IndexMap<String, Service>,
}

impl Contract {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn define(mut self, name: impl Into<String>, def: TypeDef) -> Self {
    self.types.insert(name.into(), def);
    self
  }

  pub fn record(self, name: impl Into<String>, fields: Vec<Field>) -> Self {
    self.define(name, TypeDef::record(fields))
  }

  pub fn union(self, name: impl Into<String>, variants: Vec<Variant>) -> Self {
    self.define(name, TypeDef::Union { variants })
  }

  pub fn service(mut self, name: impl Into<String>, service: Service) -> Self {
    self.services.insert(name.into(), service);
    self
  }

  pub fn to_json(&self) -> String {
    serde_json::to_string_pretty(self).expect("contract serializes")
  }

  pub fn from_json(source: &str) -> Result<Self, crate::ContractError> {
    serde_json::from_str(source).map_err(|e| crate::ContractError::Json(e.to_string()))
  }

  pub fn method(&self, service: &str, method: &str) -> Option<&Method> {
    self.services.get(service)?.methods.get(method)
  }

  /// Each string of at least `Taints::SHORTEST` characters that `value`, an answer of `service.method`, holds under a field the contract marks server only, with the reason naming the field. Empty for a method the contract does not have.
  pub fn server_only(&self, service: &str, method: &str, value: &snapfire_fsr_core::Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(method) = self.method(service, method) {
      self.server_only_under(&method.returns, value, &mut out);
    }
    out
  }

  /// Whether an answer of `service.method` can hold a field the contract marks server only, read from the method's return type alone.
  pub fn answers_server_only(&self, service: &str, method: &str) -> bool {
    let Some(method) = self.method(service, method) else { return false };
    let mut seen = Vec::new();
    self.type_holds_server_only(&method.returns, &mut seen)
  }

  fn type_holds_server_only<'a>(&'a self, ty: &'a Type, seen: &mut Vec<&'a str>) -> bool {
    match ty {
      Type::Optional(inner) | Type::List(inner) | Type::Map(inner) => self.type_holds_server_only(inner, seen),
      Type::Named(name) if !seen.contains(&name.as_str()) => {
        seen.push(name);
        match self.types.get(name) {
          Some(TypeDef::Record { fields, .. }) => fields.iter().any(|field| field.server_only || self.type_holds_server_only(&field.ty, seen)),
          Some(TypeDef::Union { variants }) => variants.iter().filter_map(|variant| variant.payload.as_ref()).any(|ty| self.type_holds_server_only(ty, seen)),
          None => false,
        }
      }
      _ => false,
    }
  }

  fn server_only_under(&self, ty: &Type, value: &snapfire_fsr_core::Value, out: &mut Vec<(String, String)>) {
    use snapfire_fsr_core::Value;
    match (ty, value) {
      (Type::Optional(inner), value) => self.server_only_under(inner, value, out),
      (Type::List(inner), Value::Seq(items)) => items.iter().for_each(|item| self.server_only_under(inner, item, out)),
      (Type::Map(inner), Value::Map(map)) => map.values().for_each(|item| self.server_only_under(inner, item, out)),
      (Type::Named(name), _) => match (self.types.get(name), value) {
        (Some(TypeDef::Record { fields, .. }), Value::Map(map)) => {
          for field in fields {
            let Some(held) = map.get(&field.name) else { continue };
            if field.server_only {
              strings_in(held, &format!("the contract marks `{name}.{}` server only", field.name), out);
            } else {
              self.server_only_under(&field.ty, held, out);
            }
          }
        }
        (Some(TypeDef::Union { variants }), Value::Variant { tag, payload: Some(payload) }) => {
          if let Some(ty) = variants.iter().find(|variant| variant.tag == *tag).and_then(|variant| variant.payload.as_ref()) {
            self.server_only_under(ty, payload, out);
          }
        }
        _ => {}
      },
      _ => {}
    }
  }

  /// Takes every type and service of `other`, refusing a name this contract
  /// already defines; `file` names `other` in the error.
  pub fn merge(&mut self, other: Contract, file: &str) -> Result<(), crate::ContractError> {
    for (name, def) in other.types {
      if self.types.contains_key(&name) {
        return Err(crate::ContractError::DuplicateType { name, file: file.to_owned() });
      }
      self.types.insert(name, def);
    }
    for (name, service) in other.services {
      if self.services.contains_key(&name) {
        return Err(crate::ContractError::DuplicateService { name, file: file.to_owned() });
      }
      self.services.insert(name, service);
    }
    Ok(())
  }

  /// `merge`, accepting a type or service `other` defines the same way this
  /// contract already does and refusing one it defines differently.
  pub fn adopt(&mut self, other: Contract, file: &str) -> Result<(), crate::ContractError> {
    for (name, def) in other.types {
      match self.types.get(&name) {
        Some(held) if *held == def => {}
        Some(_) => return Err(crate::ContractError::DuplicateType { name, file: file.to_owned() }),
        None => {
          self.types.insert(name, def);
        }
      }
    }
    for (name, service) in other.services {
      match self.services.get(&name) {
        Some(held) if *held == service => {}
        Some(_) => return Err(crate::ContractError::DuplicateService { name, file: file.to_owned() }),
        None => {
          self.services.insert(name, service);
        }
      }
    }
    Ok(())
  }
}

fn namespace_json(value: &mut serde_json::Value, prefix: &str) {
  match value {
    serde_json::Value::Object(map) => {
      if let Some(serde_json::Value::String(named)) = map.get_mut("named") {
        if !named.starts_with(prefix) {
          *named = format!("{prefix}{named}");
        }
      }
      for child in map.values_mut() {
        namespace_json(child, prefix);
      }
    }
    serde_json::Value::Array(items) => items.iter_mut().for_each(|i| namespace_json(i, prefix)),
    _ => {}
  }
}

impl Contract {
  /// The contract as a site's: every type and service named `<name>:<its
  /// name>`, every named reference following, every cache tag prefixed the
  /// same way unless it starts with `@`, which marks a tag shared with the
  /// shell on purpose.
  pub fn namespaced(&self, name: &str) -> Contract {
    let prefix = format!("{name}:");
    let mut json = serde_json::to_value(self).expect("a contract serializes");
    for table in ["types", "services"] {
      if let Some(serde_json::Value::Object(map)) = json.get_mut(table) {
        let entries: Vec<(String, serde_json::Value)> = std::mem::take(map).into_iter().collect();
        for (key, value) in entries {
          let key = if key.starts_with(&prefix) { key } else { format!("{prefix}{key}") };
          map.insert(key, value);
        }
      }
    }
    namespace_json(&mut json, &prefix);
    if let Some(serde_json::Value::Object(services)) = json.get_mut("services") {
      for service in services.values_mut() {
        for method in service.get_mut("methods").and_then(|m| m.as_object_mut()).into_iter().flat_map(|m| m.values_mut()) {
          for key in ["cache", "writes"] {
            let tags = match key {
              "cache" => method.get_mut("cache").and_then(|c| c.get_mut("tags")),
              _ => method.get_mut("writes"),
            };
            for tag in tags.and_then(|t| t.as_array_mut()).into_iter().flatten() {
              if let serde_json::Value::String(tag) = tag {
                if !tag.starts_with('@') && !tag.starts_with(&prefix) {
                  *tag = format!("{prefix}{tag}");
                }
              }
            }
          }
        }
      }
    }
    serde_json::from_value(json).expect("a namespaced contract deserializes")
  }
}

#[cfg(test)]
mod namespace_tests {
  use super::*;

  #[test]
  fn types_services_references_and_tags_carry_the_name() {
    let contract = Contract::from_json(r#"{
      "types": { "Invoice": { "record": { "fields": [ { "name": "id", "type": "i64" }, { "name": "lines", "type": { "list": { "named": "Line" } } } ] } }, "Line": { "record": { "fields": [] } } },
      "services": { "ledger": { "methods": {
        "list": { "params": [], "returns": { "list": { "named": "Invoice" } }, "cache": { "ttl": "15s", "tags": ["invoices", "@catalog"], "scope": "shared" } },
        "pay": { "params": [ { "name": "invoice", "type": { "named": "Invoice" } } ], "returns": "bool", "writes": ["invoices"] }
      } } }
    }"#).unwrap();
    let json = contract.namespaced("billing").to_json();
    for expected in ["\"billing:Invoice\"", "\"billing:Line\"", "\"billing:ledger\"", "\"named\": \"billing:Line\"", "\"billing:invoices\"", "\"@catalog\""] {
      assert!(json.contains(expected), "missing {expected} in {json}");
    }
    assert!(!json.contains("\"named\": \"Invoice\""), "{json}");
    assert!(!json.contains("\"invoices\""), "{json}");
    let back = Contract::from_json(&json).unwrap();
    assert!(back.services.contains_key("billing:ledger") && back.types.contains_key("billing:Line"));
  }
}

/// Every string of at least `Taints::SHORTEST` characters `value` holds, each pushed once with `why`.
fn strings_in(value: &snapfire_fsr_core::Value, why: &str, out: &mut Vec<(String, String)>) {
  use snapfire_fsr_core::Value;
  let mut waiting = vec![value];
  while let Some(held) = waiting.pop() {
    match held {
      Value::Str(text) if text.chars().count() >= snapfire_fsr_core::ext::Taints::SHORTEST && !out.iter().any(|(marked, _)| marked == text.as_str()) => out.push((text.to_string(), why.to_owned())),
      Value::Map(map) => waiting.extend(map.values().rev()),
      Value::Seq(items) => waiting.extend(items.iter().rev()),
      Value::Variant { payload: Some(payload), .. } => waiting.push(payload),
      _ => {}
    }
  }
}
