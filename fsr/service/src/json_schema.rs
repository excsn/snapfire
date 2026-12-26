//! A JSON Schema file as contract types: the schema itself, then each schema under `$defs` or `definitions` under its key. A field carries the limits its schema writes.

use indexmap::IndexMap;
use serde_json::{Map, Value as Json};

use crate::contract::{Type, Types};
use crate::openapi::{Import, ImportError};

/// Where a `$ref` inside a schema file points.
const PREFIXES: &[&str] = &["#/$defs/", "#/definitions/"];

fn is_identifier(name: &str) -> bool {
  name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The types of the JSON Schema `document`. Its own schema is named by its `title` when that is an identifier and `name` otherwise. A document that is only a `$ref` into its definitions adds no type of its own. The schema itself must come to a record or a union: an object, an `enum`, a `oneOf`, an `anyOf` or an `allOf`.
pub fn import_json_schema(document: &str, name: &str) -> Result<Types, ImportError> {
  let malformed = |at: &str, what: String| ImportError::Malformed { at: at.to_owned(), what };
  let doc: Json = serde_json::from_str(document).map_err(|e| malformed("#", format!("the document is not JSON: {e}")))?;
  let doc = doc.as_object().ok_or_else(|| malformed("#", "the document is not an object".to_owned()))?;

  let mut definitions = Map::new();
  let mut homes: IndexMap<String, &str> = IndexMap::new();
  for key in ["$defs", "definitions"] {
    let Some(held) = doc.get(key) else { continue };
    let held = held.as_object().ok_or_else(|| malformed(&format!("#/{key}"), "the definitions are not an object".to_owned()))?;
    for (name, schema) in held {
      if !is_identifier(name) {
        return Err(malformed(&format!("#/{key}/{name}"), "a definition's name must be an identifier, since it is the name of a type".to_owned()));
      }
      if definitions.insert(name.clone(), schema.clone()).is_some() {
        return Err(malformed(&format!("#/{key}/{name}"), "`$defs` and `definitions` both hold this name".to_owned()));
      }
      homes.insert(name.clone(), key);
    }
  }

  let mut import = Import { components: &definitions, prefixes: PREFIXES, types: IndexMap::new(), aliases: IndexMap::new(), taken: definitions.keys().cloned().collect() };

  if !doc.contains_key("$ref") {
    let root = doc.get("title").and_then(Json::as_str).filter(|title| is_identifier(title)).unwrap_or(name);
    if definitions.contains_key(root) {
      return Err(malformed("#", format!("the schema and one of its definitions are both named `{root}`")));
    }
    if import.register(root, doc, "#")? != Type::named(root) {
      return Err(ImportError::Unsupported { at: "#".to_owned(), what: "a schema file that is not an object, an `enum` or a composition".to_owned() });
    }
  }
  for (name, schema) in &definitions {
    let at = format!("#/{}/{name}", homes[name]);
    let schema = schema.as_object().ok_or_else(|| malformed(&at, "a schema must be an object".to_owned()))?;
    import.register(name, schema, &at)?;
  }
  Ok(import.types)
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::contract::{Contract, TypeDef};
  const ITEM: &str = r##"{
    "title": "Item",
    "type": "object",
    "required": ["name"],
    "additionalProperties": false,
    "properties": {
      "name": { "type": "string", "minLength": 1 },
      "count": { "type": "integer", "minimum": 0 },
      "codes": { "type": "array", "items": { "type": "string", "pattern": "^[A-Z]{3}$" } },
      "maker": { "$ref": "#/$defs/Maker" },
      "state": { "$ref": "#/definitions/State" }
    },
    "$defs": { "Maker": { "type": "object", "required": ["email"], "properties": { "email": { "type": "string", "format": "email" } } } },
    "definitions": { "State": { "enum": ["new", "used"] } }
  }"##;

  fn contract() -> Contract {
    let mut contract = Contract::new();
    contract.types = import_json_schema(ITEM, "Fallback").unwrap();
    contract.validate().unwrap();
    contract
  }

  fn held(json: &str) -> Result<(), String> {
    let contract = contract();
    let mut value = snapfire_fsr_core::json::to_value(&serde_json::from_str::<Json>(json).unwrap());
    let ty = Type::named("Item");
    contract.conform(&ty, &mut value);
    contract.check_value(&ty, &value, "item").map_err(|e| e.to_string())
  }

  #[test]
  fn a_schema_file_is_its_own_type_and_one_for_each_definition() {
    let contract = contract();
    assert_eq!(contract.types.keys().map(String::as_str).collect::<Vec<_>>(), ["Item", "Maker", "State"]);
    assert!(matches!(&contract.types["Item"], TypeDef::Record { open: false, fields } if fields.len() == 5));
    assert!(matches!(&contract.types["Maker"], TypeDef::Record { open: true, .. }));
    assert!(matches!(&contract.types["State"], TypeDef::Union { variants } if variants.len() == 2));
    let named = import_json_schema(r#"{ "title": "a gift card", "type": "object" }"#, "GiftCard").unwrap();
    assert!(named.contains_key("GiftCard"), "a title that is no identifier leaves the name it was given");
  }

  #[test]
  fn a_value_is_held_against_the_limits_of_each_field() {
    assert_eq!(held(r#"{ "name": "pen", "count": 2, "codes": ["ABC"], "maker": { "email": "a@example.com" }, "state": "new" }"#), Ok(()));
    assert_eq!(held(r#"{ "name": "pen", "count": null }"#), Ok(()), "a null has no limits to keep");
    assert_eq!(held(r#"{ "name": "" }"#).unwrap_err(), "item.name: 0 characters, under `minLength` 1");
    assert_eq!(held(r#"{ "name": "pen", "count": -1 }"#).unwrap_err(), "item.count: -1, under `minimum` 0");
    assert_eq!(held(r#"{ "name": "pen", "codes": ["ABC", "abc"] }"#).unwrap_err(), "item.codes: item 1: no match of `pattern` \"^[A-Z]{3}$\"");
    assert_eq!(held(r#"{ "name": "pen", "maker": { "email": "nobody" } }"#).unwrap_err(), "item.maker.email: not `format` email");
  }

  #[test]
  fn a_document_that_names_no_type_is_refused() {
    let refused = |document: &str| import_json_schema(document, "Item").unwrap_err().to_string();
    assert!(refused("[]").contains("not an object"));
    assert!(refused(r#"{ "type": "string" }"#).contains("not an object, an `enum` or a composition"));
    assert!(refused(r#"{ "type": "object", "properties": { "name": { "type": "string", "pattern": "(" } } }"#).contains("#/properties/name"));
    assert!(refused(r#"{ "type": "object", "$defs": { "Item": { "type": "object" } } }"#).contains("both named `Item`"));
    assert!(refused(r#"{ "type": "object", "properties": { "other": { "$ref": "other.schema.json" } } }"#).contains("other.schema.json"));
  }
}
