use snapfire_fsr_core::record::{ContractType, FromNativeValue, IntoNativeValue, Type};
use snapfire_fsr_core::{TypedArray, Value};

#[test]
fn a_vec_of_u8_crosses_as_bytes() {
  assert_eq!(<Vec<u8>>::contract_type(), Type::Bytes);
  assert_eq!(<Option<Vec<u8>>>::contract_type(), Type::optional(Type::Bytes));
  assert_eq!(<Vec<Vec<u8>>>::contract_type(), Type::list(Type::Bytes));
  assert_eq!(<&Vec<u8>>::contract_type(), Type::Bytes);

  assert_eq!(vec![0u8, 7, 255].into_native_value(), Value::Bytes(vec![0, 7, 255]));
  assert_eq!(Vec::<u8>::new().into_native_value(), Value::Bytes(Vec::new()));
  assert_eq!(Some(vec![1u8]).into_native_value(), Value::Bytes(vec![1]));
  assert_eq!(vec![vec![1u8], vec![2u8, 3]].into_native_value(), Value::seq(vec![Value::Bytes(vec![1]), Value::Bytes(vec![2, 3])]));

  assert_eq!(Vec::<u8>::from_native_value(Value::Bytes(vec![0, 7, 255])), Some(vec![0, 7, 255]));
  assert_eq!(Option::<Vec<u8>>::from_native_value(Value::Null), Some(None));
  assert_eq!(Option::<Vec<u8>>::from_native_value(Value::Bytes(vec![9])), Some(Some(vec![9])));
}

#[test]
fn a_vec_of_u8_reads_every_shape_a_body_holds_a_uint8array_in() {
  assert_eq!(Vec::<u8>::from_native_value(Value::TypedArray(TypedArray::U8(vec![1, 2, 3]))), Some(vec![1, 2, 3]));
  assert_eq!(Vec::<u8>::from_native_value(Value::seq(vec![Value::F64(104.0), Value::Int(105)])), Some(vec![104, 105]));

  assert_eq!(Vec::<u8>::from_native_value(Value::seq(vec![Value::Int(256)])), None);
  assert_eq!(Vec::<u8>::from_native_value(Value::seq(vec![Value::str("a")])), None);
  assert_eq!(Vec::<u8>::from_native_value(Value::TypedArray(TypedArray::U16(vec![1]))), None);
  assert_eq!(Vec::<u8>::from_native_value(Value::str("abc")), None);
}

#[test]
fn a_vec_of_any_other_number_stays_a_list() {
  assert_eq!(u8::contract_type(), Type::U32);
  assert_eq!(<Vec<i8>>::contract_type(), Type::list(Type::I32));
  assert_eq!(<Vec<u16>>::contract_type(), Type::list(Type::U32));
  assert_eq!(<Vec<String>>::contract_type(), Type::list(Type::Str));

  assert_eq!(vec![1u16, 2].into_native_value(), Value::seq(vec![Value::Int(1), Value::Int(2)]));
  assert_eq!(Vec::<u16>::from_native_value(Value::seq(vec![Value::Int(1), Value::Int(2)])), Some(vec![1, 2]));
  assert_eq!(Vec::<u16>::from_native_value(Value::Bytes(vec![1, 2])), None);
  assert_eq!(7u8.into_native_value(), Value::Int(7));
  assert_eq!(u8::from_native_value(Value::Int(7)), Some(7));
}
