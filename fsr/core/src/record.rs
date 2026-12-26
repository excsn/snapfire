//! What `#[derive(Record)]` writes against: the shape a type crosses a
//! service boundary as and the conversions between a Rust type and a `Value`.
//! A crate of records depends on this crate and the macros alone.

use std::collections::{BTreeMap, HashMap};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::ext::ServiceError;
use crate::{TypedElement, Value, ValueMap};

/// The contract type vocabulary. Every variant projects onto exactly one shape
/// of the value model and the integer widths are the reason a `u64` field
/// cannot be silently truncated at 2^53 on the way to TypeScript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Type {
  Null,
  Bool,
  I32,
  I64,
  I128,
  U32,
  U64,
  U128,
  F32,
  F64,
  Str,
  Bytes,
  /// A typed array of the element named. A `Uint8Array` is [`Type::Bytes`]: [`Type::typed_array`] answers either.
  Array(TypedElement),
  Optional(Box<Type>),
  List(Box<Type>),
  Map(Box<Type>),
  Named(String),
  /// Any value in the value model. Only this part of a contract goes unchecked.
  Dynamic,
}

impl Type {
  pub fn optional(inner: Type) -> Self {
    Self::Optional(Box::new(inner))
  }

  pub fn list(inner: Type) -> Self {
    Self::List(Box::new(inner))
  }

  pub fn map(values: Type) -> Self {
    Self::Map(Box::new(values))
  }

  pub fn named(name: impl Into<String>) -> Self {
    Self::Named(name.into())
  }

  /// The type of a typed array of `element`: `Bytes` for `Uint8`, `Array` for any other.
  pub fn typed_array(element: TypedElement) -> Self {
    match element {
      TypedElement::Uint8 => Self::Bytes,
      element => Self::Array(element),
    }
  }

  pub fn describe(&self) -> String {
    match self {
      Self::Null => "null".to_owned(),
      Self::Bool => "bool".to_owned(),
      Self::I32 => "i32".to_owned(),
      Self::I64 => "i64".to_owned(),
      Self::I128 => "i128".to_owned(),
      Self::U32 => "u32".to_owned(),
      Self::U64 => "u64".to_owned(),
      Self::U128 => "u128".to_owned(),
      Self::F32 => "f32".to_owned(),
      Self::F64 => "f64".to_owned(),
      Self::Str => "str".to_owned(),
      Self::Bytes => "bytes".to_owned(),
      Self::Array(element) => format!("array<{}>", element.tag()),
      Self::Optional(inner) => format!("optional<{}>", inner.describe()),
      Self::List(inner) => format!("list<{}>", inner.describe()),
      Self::Map(values) => format!("map<str, {}>", values.describe()),
      Self::Named(name) => name.clone(),
      Self::Dynamic => "dynamic".to_owned(),
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Field {
  pub name: String,
  #[serde(rename = "type")]
  pub ty: Type,
  /// The key is in every value: an `Optional` field is then `null` rather
  /// than absent. A Rust record's fields are; an OpenAPI or proto field the
  /// backend may leave out is not.
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  pub present: bool,
  /// The field never reaches the browser: every string of at least `Taints::SHORTEST` characters an answer holds under it is marked server only for the request that read it. OpenAPI's `x-sf-server-only: true` and the proto option `(snapfire.fsr.server_only)` set it.
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  pub server_only: bool,
  /// What the field's value satisfies beyond its type. A JSON Schema's validation keywords set it.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub limits: Option<Box<Limits>>,
}

impl Field {
  pub fn new(name: impl Into<String>, ty: Type) -> Self {
    Self { name: name.into(), ty, present: false, server_only: false, limits: None }
  }

  /// `limits` on the field's value. Limits that say nothing are left off.
  pub fn limits(mut self, limits: Limits) -> Self {
    self.limits = (!limits.is_empty()).then(|| Box::new(limits));
    self
  }

  pub fn present(mut self, present: bool) -> Self {
    self.present = present;
    self
  }

  pub fn server_only(mut self, server_only: bool) -> Self {
    self.server_only = server_only;
    self
  }
}

/// A finite number a limit names. Two are equal when they are the same bits.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Finite(f64);

impl Finite {
  /// `None` for a NaN or an infinity.
  pub fn new(value: f64) -> Option<Self> {
    value.is_finite().then_some(Self(value))
  }

  pub fn get(self) -> f64 {
    self.0
  }
}

impl PartialEq for Finite {
  fn eq(&self, other: &Self) -> bool {
    self.0.to_bits() == other.0.to_bits()
  }
}

impl Eq for Finite {}

/// One end of a number's range. `exclusive` leaves the end itself out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bound {
  pub value: Finite,
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  pub exclusive: bool,
}

/// What a string is besides text, by JSON Schema's `format` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum TextFormat {
  Email,
  Uri,
  Uuid,
  Date,
  DateTime,
}

impl TextFormat {
  /// The format JSON Schema calls `name`, when it is one that is held.
  pub fn named(name: &str) -> Option<Self> {
    Some(match name {
      "email" => Self::Email,
      "uri" => Self::Uri,
      "uuid" => Self::Uuid,
      "date" => Self::Date,
      "date-time" => Self::DateTime,
      _ => return None,
    })
  }

  pub fn name(self) -> &'static str {
    match self {
      Self::Email => "email",
      Self::Uri => "uri",
      Self::Uuid => "uuid",
      Self::Date => "date",
      Self::DateTime => "date-time",
    }
  }
}

/// What a value satisfies beyond its type, by JSON Schema's validation keywords. A limit applies to the kind of value it is about and says nothing of any other: a length to a string, a range to a number, a count to a list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Limits {
  /// A string's length in characters.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub min_length: Option<u64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub max_length: Option<u64>,
  /// A regular expression some part of a string matches, in JavaScript's syntax.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub pattern: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub format: Option<TextFormat>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub minimum: Option<Bound>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub maximum: Option<Bound>,
  /// A number that divides the value with nothing left over.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub multiple_of: Option<Finite>,
  /// A list's length.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub min_items: Option<u64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub max_items: Option<u64>,
  /// No two items of a list are equal.
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  pub unique_items: bool,
  /// The limits on each item of a list.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub items: Option<Box<Limits>>,
}

impl Limits {
  /// No limit is set.
  pub fn is_empty(&self) -> bool {
    *self == Self::default()
  }
}

/// A union arm. A payloadless arm is how a proto3 or OpenAPI enum lands here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Variant {
  pub tag: String,
  #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
  pub payload: Option<Type>,
}

impl Variant {
  pub fn unit(tag: impl Into<String>) -> Self {
    Self { tag: tag.into(), payload: None }
  }

  pub fn with(tag: impl Into<String>, payload: Type) -> Self {
    Self { tag: tag.into(), payload: Some(payload) }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypeDef {
  /// `open` lets an answer carry fields the record does not declare; they are dropped before a body sees it. A closed record refuses them.
  Record {
    fields: Vec<Field>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    open: bool,
  },
  Union { variants: Vec<Variant> },
}

impl TypeDef {
  /// A record that refuses a field it does not declare.
  pub fn record(fields: Vec<Field>) -> Self {
    Self::Record { fields, open: false }
  }

  /// A record whose answers may carry fields it does not declare, as an OpenAPI object without `additionalProperties: false` and a protobuf message allow.
  pub fn open_record(fields: Vec<Field>) -> Self {
    Self::Record { fields, open: true }
  }
}

/// A contract's named types.
pub type Types = IndexMap<String, TypeDef>;

/// The contract type a Rust type crosses the boundary as. `define` adds the
/// records the type mentions to a contract's types; a scalar adds nothing.
pub trait ContractType {
  fn contract_type() -> Type;

  fn define(types: &mut Types) {
    let _ = types;
  }

  /// The type a `Vec` of this type crosses as: a list of it. `u8` answers
  /// `Bytes`, so a `Vec<u8>` is a `Uint8Array` rather than a list of numbers.
  fn vec_type() -> Type {
    Type::list(Self::contract_type())
  }
}

/// Defines `name` as `def` unless `types` already holds it. `true` when it was new, so
/// the caller goes on to define what `def` names. A name held with another definition panics:
/// two records of one name in one binary, such as a struct named like an enum's variant record,
/// would otherwise leave the contract describing only one of them.
pub fn define_once(types: &mut Types, name: &str, def: TypeDef) -> bool {
  match types.get(name) {
    Some(held) if *held == def => false,
    Some(held) => panic!("two records are named `{name}`: {held:?} and {def:?}"),
    None => {
      types.insert(name.to_owned(), def);
      true
    }
  }
}

macro_rules! scalar {
  ($($t:ty => $ty:expr),* $(,)?) => {$(
    impl ContractType for $t {
      fn contract_type() -> Type {
        $ty
      }
    }
  )*};
}

scalar! {
  () => Type::Null,
  bool => Type::Bool,
  i8 => Type::I32,
  i16 => Type::I32,
  i32 => Type::I32,
  u16 => Type::U32,
  u32 => Type::U32,
  i64 => Type::I64,
  isize => Type::I64,
  u64 => Type::U64,
  usize => Type::U64,
  i128 => Type::I128,
  u128 => Type::U128,
  f32 => Type::F32,
  f64 => Type::F64,
  String => Type::Str,
  std::path::PathBuf => Type::Str,
  crate::Dynamic => Type::Dynamic,
  str => Type::Str,
}

impl ContractType for u8 {
  fn contract_type() -> Type {
    Type::U32
  }

  fn vec_type() -> Type {
    Type::Bytes
  }
}

impl<T: ContractType + ?Sized> ContractType for &T {
  fn contract_type() -> Type {
    T::contract_type()
  }

  fn define(types: &mut Types) {
    T::define(types);
  }
}

impl<T: ContractType> ContractType for Option<T> {
  fn contract_type() -> Type {
    Type::optional(T::contract_type())
  }

  fn define(types: &mut Types) {
    T::define(types);
  }
}

impl<T: ContractType> ContractType for Vec<T> {
  fn contract_type() -> Type {
    T::vec_type()
  }

  fn define(types: &mut Types) {
    T::define(types);
  }
}

macro_rules! string_map {
  ($($m:ident),*) => {$(
    impl<T: ContractType> ContractType for $m<String, T> {
      fn contract_type() -> Type {
        Type::map(T::contract_type())
      }

      fn define(types: &mut Types) {
        T::define(types);
      }
    }
  )*};
}

string_map!(HashMap, BTreeMap, IndexMap);

/// A method that can fail answers `Result`; the contract sees the `Ok` type
/// and the error travels as the call's failure.
impl<T: ContractType> ContractType for Result<T, ServiceError> {
  fn contract_type() -> Type {
    T::contract_type()
  }

  fn define(types: &mut Types) {
    T::define(types);
  }
}

/// What a native method's argument may be. Implemented for the value model's
/// scalars, `Option`, `Vec` and `Value` itself; a type outside it is a
/// compile error at the call the macro writes rather than a runtime surprise.
pub trait FromNativeValue: Sized {
  fn from_native_value(value: Value) -> Option<Self>;

  /// A `Vec` of this type from the value it crossed as: a list, each item
  /// converted. A `Vec<u8>` crosses as bytes and reads nothing else.
  fn vec_from_native_value(value: Value) -> Option<Vec<Self>> {
    match value {
      Value::Seq(items) => items.into_iter().map(Self::from_native_value).collect(),
      _ => None,
    }
  }
}

/// What a native method may answer with.
pub trait IntoNativeValue {
  fn into_native_value(self) -> Value;

  /// What a `Vec` of this type crosses as: a list of what each item crosses
  /// as. `u8` answers bytes.
  fn vec_into_native_value(items: Vec<Self>) -> Value
  where
    Self: Sized,
  {
    Value::Seq(items.into_iter().map(IntoNativeValue::into_native_value).collect())
  }
}

impl FromNativeValue for Value {
  fn from_native_value(value: Value) -> Option<Self> {
    Some(value)
  }
}

impl FromNativeValue for crate::Dynamic {
  fn from_native_value(value: Value) -> Option<Self> {
    Some(crate::Dynamic(value))
  }
}

impl FromNativeValue for ValueMap {
  fn from_native_value(value: Value) -> Option<Self> {
    match value {
      Value::Map(map) => Some(map),
      _ => None,
    }
  }
}

impl FromNativeValue for String {
  fn from_native_value(value: Value) -> Option<Self> {
    match value {
      Value::Str(s) => Some(s.to_string()),
      _ => None,
    }
  }
}

impl FromNativeValue for std::path::PathBuf {
  fn from_native_value(value: Value) -> Option<Self> {
    String::from_native_value(value).map(std::path::PathBuf::from)
  }
}

impl FromNativeValue for bool {
  fn from_native_value(value: Value) -> Option<Self> {
    match value {
      Value::Bool(b) => Some(b),
      _ => None,
    }
  }
}

macro_rules! from_int {
  ($($t:ty $({ $($also:tt)* })?),*) => {$(
    impl FromNativeValue for $t {
      fn from_native_value(value: Value) -> Option<Self> {
        match value {
          Value::Int(n) => <$t>::try_from(n).ok(),
          Value::UInt(n) => <$t>::try_from(n).ok(),
          Value::F64(f) if f.fract() == 0.0 => Some(f as $t),
          _ => None,
        }
      }

      $($($also)*)?
    }
  )*};
}
from_int!(i8, i16, i32, i64, i128, u16, u32, u64, u128, usize, isize);
from_int!(u8 {
  fn vec_from_native_value(value: Value) -> Option<Vec<Self>> {
    match value {
      Value::Bytes(bytes) => Some(bytes),
      _ => None,
    }
  }
});

impl FromNativeValue for f64 {
  fn from_native_value(value: Value) -> Option<Self> {
    match value {
      Value::F64(f) => Some(f),
      Value::F32(f) => Some(f as f64),
      Value::Int(n) => Some(n as f64),
      _ => None,
    }
  }
}

impl<T: FromNativeValue> FromNativeValue for Option<T> {
  fn from_native_value(value: Value) -> Option<Self> {
    match value {
      Value::Null => Some(None),
      other => T::from_native_value(other).map(Some),
    }
  }
}

impl<T: FromNativeValue> FromNativeValue for Vec<T> {
  fn from_native_value(value: Value) -> Option<Self> {
    T::vec_from_native_value(value)
  }
}

impl IntoNativeValue for Value {
  fn into_native_value(self) -> Value {
    self
  }
}

impl IntoNativeValue for crate::Dynamic {
  fn into_native_value(self) -> Value {
    self.0
  }
}

impl IntoNativeValue for ValueMap {
  fn into_native_value(self) -> Value {
    Value::Map(self)
  }
}

impl IntoNativeValue for () {
  fn into_native_value(self) -> Value {
    Value::Null
  }
}

impl IntoNativeValue for String {
  fn into_native_value(self) -> Value {
    Value::str(self)
  }
}

impl IntoNativeValue for std::path::PathBuf {
  fn into_native_value(self) -> Value {
    Value::str(self.display().to_string())
  }
}

impl IntoNativeValue for bool {
  fn into_native_value(self) -> Value {
    Value::Bool(self)
  }
}

macro_rules! into_signed {
  ($($t:ty),*) => {$(
    impl IntoNativeValue for $t {
      fn into_native_value(self) -> Value {
        Value::Int(self as i128)
      }
    }
  )*};
}
into_signed!(i8, i16, i32, i64, i128, isize);

macro_rules! into_unsigned {
  ($($t:ty),*) => {$(
    impl IntoNativeValue for $t {
      fn into_native_value(self) -> Value {
        match i128::try_from(self) {
          Ok(n) => Value::Int(n),
          Err(_) => Value::UInt(self as u128),
        }
      }
    }
  )*};
}
into_unsigned!(u16, u32, u64, u128, usize);

impl IntoNativeValue for u8 {
  fn into_native_value(self) -> Value {
    Value::Int(self.into())
  }

  fn vec_into_native_value(items: Vec<Self>) -> Value {
    Value::Bytes(items)
  }
}

impl IntoNativeValue for f64 {
  fn into_native_value(self) -> Value {
    Value::F64(self)
  }
}

impl IntoNativeValue for f32 {
  fn into_native_value(self) -> Value {
    Value::F32(self)
  }
}

impl<T: IntoNativeValue> IntoNativeValue for Option<T> {
  fn into_native_value(self) -> Value {
    match self {
      Some(v) => v.into_native_value(),
      None => Value::Null,
    }
  }
}

impl<T: IntoNativeValue> IntoNativeValue for Vec<T> {
  fn into_native_value(self) -> Value {
    T::vec_into_native_value(self)
  }
}

/// A method that can fail answers with `Result` and the failure reaches the
/// body as the error the service layer already speaks.
impl<T: IntoNativeValue> IntoNativeValue for Result<T, ServiceError> {
  fn into_native_value(self) -> Value {
    match self {
      Ok(v) => v.into_native_value(),
      Err(e) => Value::str(e.message),
    }
  }
}

/// The name a schema gives a file part posted to an action. The host builds one per part, so every contract defines it and an application that declares its own is refused.
pub const UPLOAD: &str = "Upload";

/// One file part posted to an action as `multipart/form-data`, as the host received it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
  /// The name the browser sent.
  pub filename: String,
  /// The type the browser claimed.
  pub content_type: String,
  pub bytes: Vec<u8>,
}

type UploadField = (&'static str, fn() -> Type, fn(&Upload) -> Value);

/// Each field of an upload: its name, its type and its value for a part. The record and the value a body receives are both made from this.
const UPLOAD_FIELDS: [UploadField; 4] = [
  ("filename", || Type::Str, |part| Value::str(part.filename.as_str())),
  ("content_type", || Type::Str, |part| Value::str(part.content_type.as_str())),
  ("size", || Type::I64, |part| Value::Int(part.bytes.len() as i128)),
  ("bytes", || Type::Bytes, |part| Value::Bytes(part.bytes.clone())),
];

impl Upload {
  /// The record [`UPLOAD`] names in every contract.
  pub fn record() -> TypeDef {
    TypeDef::record(UPLOAD_FIELDS.iter().map(|(name, ty, _)| Field::new(*name, ty())).collect())
  }

  /// The part as the value a body receives, with a field for each of the record's.
  pub fn value(&self) -> Value {
    let mut fields = ValueMap::default();
    for (name, _, value) in UPLOAD_FIELDS {
      fields.insert(name.to_owned(), value(self));
    }
    Value::Map(fields)
  }
}

#[cfg(test)]
mod upload_tests {
  use super::*;

  /// DEFECTS 1.404.
  #[test]
  fn a_parts_value_has_the_fields_the_record_declares() {
    let part = Upload { filename: "a.txt".to_owned(), content_type: "text/plain".to_owned(), bytes: b"hello".to_vec() };
    let (TypeDef::Record { fields, open }, Value::Map(value)) = (Upload::record(), part.value()) else { panic!("a record and a map") };
    assert!(!open);
    assert_eq!(fields.iter().map(|field| field.name.clone()).collect::<Vec<_>>(), value.keys().map(|key| key.to_string()).collect::<Vec<_>>());
    assert_eq!(fields.iter().map(|field| field.name.as_str()).collect::<Vec<_>>(), ["filename", "content_type", "size", "bytes"]);
    for field in &fields {
      let held = value.get(field.name.as_str());
      let fits = matches!((&field.ty, held), (Type::Str, Some(Value::Str(_))) | (Type::I64, Some(Value::Int(_))) | (Type::Bytes, Some(Value::Bytes(_))));
      assert!(fits, "`{}` is declared {:?} and holds {held:?}", field.name, field.ty);
    }
    assert_eq!(value.get("size"), Some(&Value::Int(5)));
  }
}

