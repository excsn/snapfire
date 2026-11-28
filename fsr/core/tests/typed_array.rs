use proptest::prelude::*;
use snapfire_fsr_core::record::Type;
use snapfire_fsr_core::{Fingerprint, TypedArray, TypedElement, Value};

#[test]
fn every_element_is_found_by_its_name_its_constructor_and_its_short_name() {
  for (at, element) in TypedElement::ALL.into_iter().enumerate() {
    assert_eq!(element as usize, at, "{element:?}");
    assert_eq!(TypedElement::of(element.name()), Some(element));
    assert_eq!(TypedElement::of_constructor(element.constructor()), Some(element));
    assert_eq!(TypedElement::of_tag(element.tag()), Some(element));
    assert_eq!(element.constructor(), format!("{}Array", element.name()));
  }
  assert_eq!(TypedElement::ALL.map(TypedElement::tag), ["i8", "u8", "u8c", "i16", "u16", "i32", "u32", "f16", "f32", "f64", "i64", "u64"]);
  assert_eq!(TypedElement::ALL.map(TypedElement::bytes), [1, 1, 1, 2, 2, 4, 4, 2, 4, 8, 8, 8]);
  assert_eq!(TypedElement::ALL.map(TypedElement::is_big), [false, false, false, false, false, false, false, false, false, false, true, true]);
  assert_eq!(TypedElement::of("Uint9"), None);
  assert_eq!(TypedElement::of_constructor("Array"), None);
  assert_eq!(TypedElement::of_tag("u9"), None);
}

#[test]
fn a_uint8array_is_bytes_and_no_typed_array_holds_one() {
  assert_eq!(Value::typed_array(TypedElement::Uint8, vec![1, 2]), Some(Value::Bytes(vec![1, 2])));
  assert_eq!(TypedArray::from_le_bytes(TypedElement::Uint8, vec![1, 2]), None);
  assert_eq!(Value::Bytes(vec![1, 2]).as_typed_array(), Some((TypedElement::Uint8, &[1u8, 2][..])));
  assert_eq!(Value::str("ab").as_typed_array(), None);
  assert_eq!(Type::typed_array(TypedElement::Uint8), Type::Bytes);
  assert_eq!(Type::typed_array(TypedElement::Float16), Type::Array(TypedElement::Float16));
}

#[test]
fn a_typed_array_holds_a_whole_number_of_elements() {
  assert_eq!(TypedArray::from_le_bytes(TypedElement::Int16, vec![1, 2, 3]), None);
  assert_eq!(Value::typed_array(TypedElement::Float64, vec![0; 9]), None);
  let array = TypedArray::from_le_bytes(TypedElement::Int16, vec![0xfe, 0xff, 0x40, 0x9c]).unwrap();
  assert_eq!((array.element(), array.len(), array.is_empty()), (TypedElement::Int16, 2, false));
  assert_eq!(array.as_le_bytes(), [0xfe, 0xff, 0x40, 0x9c]);
  assert_eq!(array.items(), vec![Value::F64(-2.0), Value::F64(-25536.0)]);
  assert_eq!(array.to_i16s(), Some(vec![-2, -25536]));
  assert_eq!(array.to_u16s(), None, "another element's reader answers nothing");
  assert_eq!(array, TypedArray::from_i16s(&[-2, -25536]));
  assert_eq!(Value::from(array.clone()).as_typed_array(), Some((TypedElement::Int16, array.as_le_bytes())));
  assert!(TypedArray::from_f64s(&[]).is_empty());
}

#[test]
fn a_64_bit_element_reads_as_a_bigint() {
  assert_eq!(TypedArray::from_i64s(&[i64::MIN, -1]).items(), vec![Value::Int(i128::from(i64::MIN)), Value::Int(-1)]);
  assert_eq!(TypedArray::from_u64s(&[u64::MAX]).items(), vec![Value::Int(i128::from(u64::MAX))]);
  assert_eq!(TypedElement::BigInt64.pack(&[Value::Int(-1)]), Some(vec![0xff; 8]));
  assert_eq!(TypedElement::BigUint64.pack(&[Value::UInt(u128::from(u64::MAX))]), Some(vec![0xff; 8]));
  assert_eq!(TypedElement::BigInt64.pack(&[Value::F64(1.0)]), None, "a number is not a bigint");
  assert_eq!(TypedElement::BigInt64.stored_big(1 << 63), i128::from(i64::MIN));
  assert_eq!(TypedElement::BigUint64.stored_big(-1), i128::from(u64::MAX));
}

#[test]
fn a_write_stores_what_javascript_stores() {
  use TypedElement::*;
  for (element, given, stored) in [
    (Int8, 130.0, -126.0),
    (Int8, -129.0, 127.0),
    (Uint8, 260.0, 4.0),
    (Uint8, -1.0, 255.0),
    (Uint8, 1.9, 1.0),
    (Uint8, f64::NAN, 0.0),
    (Uint8, f64::INFINITY, 0.0),
    (Uint8Clamped, 300.0, 255.0),
    (Uint8Clamped, -5.0, 0.0),
    (Uint8Clamped, 1.5, 2.0),
    (Uint8Clamped, 2.5, 2.0),
    (Uint8Clamped, f64::NAN, 0.0),
    (Uint8Clamped, f64::INFINITY, 255.0),
    (Int16, 40000.0, -25536.0),
    (Uint16, -1.0, 65535.0),
    (Int32, 2_147_483_648.0, -2_147_483_648.0),
    (Uint32, -1.0, 4_294_967_295.0),
    (Float16, 1.337, 1.3369140625),
    (Float16, 65520.0, f64::INFINITY),
    (Float32, 0.1, f64::from(0.1f32)),
    (Float64, 0.1, 0.1),
  ] {
    assert_eq!(element.stored(given), stored, "{element:?} of {given}");
  }
  assert!(Float32.stored(-0.0).is_sign_negative(), "a float keeps a negative zero");
  assert!(Float64.stored(-0.0).is_sign_negative());
  assert!(Float16.stored(-0.0).is_sign_negative());
  assert!(!Int8.stored(-0.0).is_sign_negative(), "an integer has one zero");
  assert!(!Uint8Clamped.stored(-0.4).is_sign_negative());
  assert!(Float32.stored(f64::NAN).is_nan());
}

#[test]
fn an_item_that_is_not_a_number_does_not_pack() {
  assert_eq!(TypedElement::Int8.pack(&[Value::F64(1.0), Value::str("a")]), None);
  assert_eq!(TypedElement::Float32.pack(&[Value::Null]), None);
  assert_eq!(TypedElement::Uint16.pack(&[Value::Int(65537), Value::UInt(2), Value::F32(3.0)]), Some(vec![1, 0, 2, 0, 3, 0]));
  assert_eq!(TypedElement::Int32.pack(std::iter::empty()), Some(Vec::new()));
}

#[test]
fn every_nan_of_a_float_array_is_the_one_nan() {
  let quiet = TypedArray::from_f32s(&[f32::NAN]);
  let other = TypedArray::from_f32s(&[f32::from_bits(0xffc0_0001)]);
  assert_eq!(quiet, other);
  assert_eq!(Value::from(quiet.clone()).fingerprint(), Value::from(other).fingerprint());
  assert_eq!(TypedArray::from_le_bytes(TypedElement::Float32, 0x7f80_0001u32.to_le_bytes().to_vec()), Some(quiet.clone()));
  assert_eq!(TypedElement::Float32.pack(&[Value::F64(f64::NAN)]).as_deref(), Some(quiet.as_le_bytes()));

  assert_eq!(TypedArray::from_f64s(&[f64::from_bits(0xfff8_0000_0000_0001)]), TypedArray::from_f64s(&[f64::NAN]));
  assert_eq!(TypedArray::from_f16_bits(&[0xfe01]), TypedArray::from_f16_bits(&[0x7e00]));
  assert_eq!(TypedArray::from_f16_bits(&[0x7c00, 0xfc00]).items(), vec![Value::F64(f64::INFINITY), Value::F64(f64::NEG_INFINITY)], "an infinity is not a NaN");
  assert_eq!(TypedArray::from_i16s(&[0x7e01]).to_i16s(), Some(vec![0x7e01]), "an integer's bits are left alone");
}

#[test]
fn every_half_precision_value_packs_back_to_its_own_bits() {
  for bits in 0..=u16::MAX {
    let array = TypedArray::from_f16_bits(&[bits]);
    assert_eq!(TypedElement::Float16.pack(&array.items()).as_deref(), Some(array.as_le_bytes()), "{bits:#06x}");
  }
  assert_eq!(TypedArray::from_f16_bits(&[0x3c00, 0xc000, 0x0001, 0x7bff]).items(), vec![Value::F64(1.0), Value::F64(-2.0), Value::F64(2f64.powi(-24)), Value::F64(65504.0)]);
}

#[test]
fn an_element_is_written_as_its_short_name_in_a_contract() {
  let ty = Type::Array(TypedElement::Uint8Clamped);
  let written = serde_json::to_string(&ty).unwrap();
  assert_eq!(written, r#"{"array":"u8c"}"#);
  assert_eq!(serde_json::from_str::<Type>(&written).unwrap(), ty);
  assert_eq!(serde_json::from_str::<Type>(r#"{"array":"i64"}"#).unwrap(), Type::Array(TypedElement::BigInt64), "what an earlier contract wrote");
  assert!(serde_json::from_str::<Type>(r#"{"array":"u9"}"#).unwrap_err().to_string().contains("`u9` is not a typed array element"));
  assert_eq!(ty.describe(), "array<u8c>");
}

#[test]
fn a_typed_array_hashes_as_its_element_s_number_its_length_and_its_packed_items() {
  let hashed = |number: u8, array: &TypedArray| {
    let mut h = xxhash_rust::xxh3::Xxh3::new();
    h.update(&[8, number]);
    h.update(&(array.len() as u64).to_le_bytes());
    h.update(array.as_le_bytes());
    h.digest()
  };
  let arrays = [
    (0, TypedArray::from_i8s(&[-1, 2])),
    (2, TypedArray::from_i16s(&[-1, 2])),
    (3, TypedArray::from_u16s(&[1, 2])),
    (4, TypedArray::from_i32s(&[-1, 2])),
    (5, TypedArray::from_u32s(&[1, 2])),
    (6, TypedArray::from_i64s(&[-1, 2])),
    (7, TypedArray::from_u64s(&[1, 2])),
    (8, TypedArray::from_f32s(&[1.5, f32::NAN])),
    (9, TypedArray::from_f64s(&[1.5, f64::NAN])),
    (10, TypedArray::from_clamped(&[1, 2])),
    (11, TypedArray::from_f16_bits(&[0x3c00])),
  ];
  for (number, array) in &arrays {
    assert_eq!(Value::from(array.clone()).fingerprint(), hashed(*number, array), "{:?}", array.element());
  }
  let mut distinct: Vec<u64> = arrays.iter().map(|(_, array)| Value::from(array.clone()).fingerprint()).chain([Value::Bytes(vec![1, 2]).fingerprint()]).collect();
  distinct.sort_unstable();
  distinct.dedup();
  assert_eq!(distinct.len(), arrays.len() + 1, "each element and bytes hash apart");
}

fn element() -> impl Strategy<Value = TypedElement> {
  prop::sample::select(TypedElement::ALL.to_vec())
}

proptest! {
  #[test]
  fn what_unpacks_packs_back_to_the_same_bytes(element in element(), raw in prop::collection::vec(any::<u8>(), 0..64)) {
    let whole = raw.len() - raw.len() % element.bytes();
    let value = Value::typed_array(element, raw[..whole].to_vec()).expect("a whole number of elements");
    let (held, data) = value.as_typed_array().expect("bytes or a typed array");
    prop_assert_eq!(held, element);
    let items = element.unpack(data);
    prop_assert_eq!(items.len(), whole / element.bytes());
    let packed = element.pack(&items);
    prop_assert_eq!(packed.as_deref(), Some(data));
  }

  #[test]
  fn what_packs_unpacks_to_what_a_write_stores(element in element().prop_filter("a number", |element| !element.is_big()), numbers in prop::collection::vec(any::<f64>(), 0..16)) {
    let items: Vec<Value> = numbers.iter().map(|n| Value::F64(*n)).collect();
    let data = element.pack(&items).expect("numbers pack");
    prop_assert_eq!(data.len(), numbers.len() * element.bytes());
    let stored: Vec<Value> = numbers.iter().map(|n| Value::F64(element.stored(*n))).collect();
    prop_assert_eq!(element.unpack(&data), stored);
  }

  #[test]
  fn a_bigint_packs_wrapped_to_64_bits(signed in any::<bool>(), numbers in prop::collection::vec(any::<i128>(), 0..8)) {
    let element = if signed { TypedElement::BigInt64 } else { TypedElement::BigUint64 };
    let items: Vec<Value> = numbers.iter().map(|n| Value::Int(*n)).collect();
    let data = element.pack(&items).expect("integers pack");
    let stored: Vec<Value> = numbers.iter().map(|n| Value::Int(element.stored_big(*n))).collect();
    prop_assert_eq!(element.unpack(&data), stored);
  }
}
