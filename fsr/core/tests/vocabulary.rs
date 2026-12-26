use snapfire_fsr_core::{Fingerprint, FunctionId, ModuleId, TypedArray, Value};

#[test]
fn module_id_round_trips() {
  let id: ModuleId = "components/ServerChart.tsx#default".parse().unwrap();
  assert_eq!(id, ModuleId::new("components/ServerChart.tsx", "default"));
  assert_eq!(id.to_string(), "components/ServerChart.tsx#default");
}

#[test]
fn module_id_rejects_missing_export() {
  assert!("components/ServerChart.tsx".parse::<ModuleId>().is_err());
  assert!("#default".parse::<ModuleId>().is_err());
  assert!("components/x.tsx#".parse::<ModuleId>().is_err());
}

#[test]
fn function_id_round_trips() {
  let id: FunctionId = "src/lib/format.ts#format.price@00c0ffee00c0ffee".parse().unwrap();
  assert_eq!(id, FunctionId::new("src/lib/format.ts", "format.price", 0x00c0_ffee_00c0_ffee));
  assert_eq!(id.to_string(), "src/lib/format.ts#format.price@00c0ffee00c0ffee");
  assert_eq!(FunctionId::new("a.ts", "f", 0).to_string(), "a.ts#f@0000000000000000");
}

#[test]
fn function_id_rejects_a_missing_part() {
  for text in ["src/a.ts#f", "src/a.ts@00c0ffee00c0ffee", "#f@00c0ffee00c0ffee", "src/a.ts#@00c0ffee00c0ffee", "src/a.ts#f@c0ffee", "src/a.ts#f@00c0ffee00c0ffeg", "src/a.ts#f@+0c0ffee00c0ffee"] {
    assert!(text.parse::<FunctionId>().is_err(), "{text}");
  }
}

#[test]
fn every_nan_fingerprints_identically() {
  let quiet = Value::F64(f64::NAN);
  let payload = Value::F64(f64::from_bits(0x7ff8_0000_0000_0001));
  let negative = Value::F64(f64::from_bits(0xfff8_0000_0000_0000));
  assert_eq!(quiet.fingerprint(), payload.fingerprint());
  assert_eq!(quiet.fingerprint(), negative.fingerprint());
  assert_ne!(quiet.fingerprint(), Value::F64(0.0).fingerprint());
}

#[test]
fn nan_inside_typed_array_is_canonical() {
  let a = Value::TypedArray(TypedArray::from_f64s(&[1.0, f64::NAN]));
  let b = Value::TypedArray(TypedArray::from_f64s(&[1.0, f64::from_bits(0x7ff8_0000_0000_0001)]));
  assert_eq!(a.fingerprint(), b.fingerprint());
}

#[test]
fn map_fingerprint_ignores_insertion_order() {
  let mut ab = snapfire_fsr_core::ValueMap::default();
  ab.insert("a".to_owned(), Value::int(1));
  ab.insert("b".to_owned(), Value::int(2));
  let mut ba = snapfire_fsr_core::ValueMap::default();
  ba.insert("b".to_owned(), Value::int(2));
  ba.insert("a".to_owned(), Value::int(1));

  let ab_order: Vec<&str> = ab.keys().map(|k| k.as_str()).collect();
  let ba_order: Vec<&str> = ba.keys().map(|k| k.as_str()).collect();
  assert_ne!(ab_order, ba_order, "insertion order is preserved for serialization");

  assert_eq!(Value::Map(ab.clone()), Value::Map(ba.clone()), "equality ignores order, agreeing with the fingerprint");
  assert_eq!(Value::Map(ab).fingerprint(), Value::Map(ba).fingerprint());
}

#[test]
fn uint_normalizes_into_int_range() {
  assert_eq!(Value::uint(42), Value::Int(42));
  assert_eq!(Value::uint(42).fingerprint(), Value::int(42i64).fingerprint());

  let wide = Value::uint(u128::MAX);
  assert_eq!(wide, Value::UInt(u128::MAX));
  assert_ne!(wide.fingerprint(), Value::Int(i128::MAX).fingerprint());
}

#[test]
fn unnormalized_uint_still_matches_int_fingerprint() {
  assert_eq!(Value::UInt(42).fingerprint(), Value::Int(42).fingerprint());
}

#[test]
fn typed_array_is_not_a_seq_of_scalars() {
  let arr = Value::TypedArray(TypedArray::from_f64s(&[1.0, 2.0]));
  let seq = Value::seq(vec![Value::F64(1.0), Value::F64(2.0)]);
  assert_ne!(arr.fingerprint(), seq.fingerprint());
}

#[test]
fn element_kind_distinguishes_typed_arrays() {
  let f32s = Value::TypedArray(TypedArray::from_f32s(&[1.0]));
  let f64s = Value::TypedArray(TypedArray::from_f64s(&[1.0]));
  assert_ne!(f32s.fingerprint(), f64s.fingerprint());
}

#[test]
fn strings_and_bytes_do_not_collide() {
  let s = Value::str("ab");
  let b = Value::Bytes(b"ab".to_vec());
  assert_ne!(s.fingerprint(), b.fingerprint());
}

#[test]
fn variant_payload_shapes_are_distinct() {
  let unit = Value::Variant { tag: "Down".into(), payload: None };
  let with_null = Value::Variant { tag: "Down".into(), payload: Some(Box::new(Value::Null)) };
  assert_ne!(unit.fingerprint(), with_null.fingerprint());
}

#[test]
fn ref_kinds_are_distinct() {
  let action = Value::Ref { kind: snapfire_fsr_core::RefKind::Action, id: "save".into() };
  let module = Value::Ref { kind: snapfire_fsr_core::RefKind::Module, id: "save".into() };
  assert_ne!(action.fingerprint(), module.fingerprint());
}

#[test]
fn seq_length_prefix_prevents_boundary_shifts() {
  let a = Value::seq(vec![Value::str("ab"), Value::str("c")]);
  let b = Value::seq(vec![Value::str("a"), Value::str("bc")]);
  assert_ne!(a.fingerprint(), b.fingerprint());
}

#[test]
fn a_place_is_the_body_or_an_element_named_by_its_id() {
  use snapfire_fsr_core::Place;
  assert_eq!(Place::parse("body"), Some(Place::Body));
  assert_eq!(Place::parse("#modals"), Some(Place::Named("modals".to_owned())));
  for spelling in ["body", "#modals", "#a-b_c1"] {
    assert_eq!(Place::parse(spelling).unwrap().spelling(), spelling);
  }
  for bad in ["", "#", "modals", "#a b", ".modals", "#a\"b"] {
    assert_eq!(Place::parse(bad), None, "{bad:?}");
  }
}

/// DEFECTS 1.420.
#[test]
fn a_catalog_is_found_whichever_separator_its_tag_was_written_with() {
  use snapfire_fsr_core::ext::{Catalogs, Table};
  let table = |hello: &str| Table::from([("hello".to_owned(), snapfire_fsr_core::message::Message::parse(hello).unwrap())]);
  let catalogs = Catalogs::from_tables("en-US", [("en_US".to_owned(), table("hello")), ("fr_FR".to_owned(), table("bonjour"))].into());
  assert_eq!(catalogs.text("fr-FR", "hello").as_deref(), Some("bonjour"));
  assert_eq!(catalogs.text("fr_FR", "hello").as_deref(), Some("bonjour"));
  assert_eq!(catalogs.text("de", "hello").as_deref(), Some("hello"), "a locale with no table reads the default's, whose tag is spelled the other way in the file");
  assert!(catalogs.json("FR-fr").is_some_and(|json| json.contains("bonjour")));
}

