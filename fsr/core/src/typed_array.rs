//! Typed arrays: the elements one can hold and the packed form one has in the value model.

use crate::Value;

/// The element a typed array holds, as its constructor names it without `Array`: `Int16` for `Int16Array`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypedElement {
  Int8,
  Uint8,
  Uint8Clamped,
  Int16,
  Uint16,
  Int32,
  Uint32,
  Float16,
  Float32,
  Float64,
  BigInt64,
  BigUint64,
}

/// Each element in the order it is declared, with its name, its constructor, its short name and its width in bytes.
const ELEMENTS: [(TypedElement, &str, &str, &str, usize); 12] = [
  (TypedElement::Int8, "Int8", "Int8Array", "i8", 1),
  (TypedElement::Uint8, "Uint8", "Uint8Array", "u8", 1),
  (TypedElement::Uint8Clamped, "Uint8Clamped", "Uint8ClampedArray", "u8c", 1),
  (TypedElement::Int16, "Int16", "Int16Array", "i16", 2),
  (TypedElement::Uint16, "Uint16", "Uint16Array", "u16", 2),
  (TypedElement::Int32, "Int32", "Int32Array", "i32", 4),
  (TypedElement::Uint32, "Uint32", "Uint32Array", "u32", 4),
  (TypedElement::Float16, "Float16", "Float16Array", "f16", 2),
  (TypedElement::Float32, "Float32", "Float32Array", "f32", 4),
  (TypedElement::Float64, "Float64", "Float64Array", "f64", 8),
  (TypedElement::BigInt64, "BigInt64", "BigInt64Array", "i64", 8),
  (TypedElement::BigUint64, "BigUint64", "BigUint64Array", "u64", 8),
];

const F32_NAN: u32 = 0x7fc0_0000;
const F16_NAN: u16 = 0x7e00;

impl TypedElement {
  pub const ALL: [TypedElement; 12] = {
    let mut all = [TypedElement::Int8; 12];
    let mut at = 0;
    while at < all.len() {
      all[at] = ELEMENTS[at].0;
      at += 1;
    }
    all
  };

  /// The element's name, `Int16`.
  pub fn name(self) -> &'static str {
    ELEMENTS[self as usize].1
  }

  /// The element `name` names, `None` for any other name.
  pub fn of(name: &str) -> Option<TypedElement> {
    ELEMENTS.iter().find(|e| e.1 == name).map(|e| e.0)
  }

  /// The constructor of a typed array of this element, `Int16Array`.
  pub fn constructor(self) -> &'static str {
    ELEMENTS[self as usize].2
  }

  /// The element the typed array `constructor` constructs holds, `None` for any other name.
  pub fn of_constructor(constructor: &str) -> Option<TypedElement> {
    ELEMENTS.iter().find(|e| e.2 == constructor).map(|e| e.0)
  }

  /// The short name the wire and a contract write, `i16`.
  pub fn tag(self) -> &'static str {
    ELEMENTS[self as usize].3
  }

  /// The element `tag` is the short name of, `None` for any other.
  pub fn of_tag(tag: &str) -> Option<TypedElement> {
    ELEMENTS.iter().find(|e| e.3 == tag).map(|e| e.0)
  }

  /// The bytes one element takes.
  pub fn bytes(self) -> usize {
    ELEMENTS[self as usize].4
  }

  /// Whether JavaScript reads an element as a bigint.
  pub fn is_big(self) -> bool {
    matches!(self, TypedElement::BigInt64 | TypedElement::BigUint64)
  }

  /// The number an element holds once `n` is written to it: an integer wrapped to the width, a `Uint8Clamped` clamped and rounded half to even, a float rounded to the precision. A 64-bit element holds a bigint, [`Self::stored_big`].
  pub fn stored(self, n: f64) -> f64 {
    let wrap = |bits: i32, signed: bool| -> f64 {
      if !n.is_finite() {
        return 0.0;
      }
      let modulus = 2f64.powi(bits);
      let r = n.trunc().rem_euclid(modulus);
      (if signed && r >= modulus / 2.0 { r - modulus } else { r }) + 0.0
    };
    match self {
      TypedElement::Int8 => wrap(8, true),
      TypedElement::Uint8 => wrap(8, false),
      TypedElement::Uint8Clamped => {
        if n.is_nan() {
          0.0
        } else {
          n.clamp(0.0, 255.0).round_ties_even() + 0.0
        }
      }
      TypedElement::Int16 => wrap(16, true),
      TypedElement::Uint16 => wrap(16, false),
      TypedElement::Int32 => wrap(32, true),
      TypedElement::Uint32 => wrap(32, false),
      TypedElement::Float16 => f16round(n),
      TypedElement::Float32 => f64::from(n as f32),
      TypedElement::Float64 | TypedElement::BigInt64 | TypedElement::BigUint64 => n,
    }
  }

  /// The bigint a 64-bit element holds once `n` is written to it, wrapped to the width.
  pub fn stored_big(self, n: i128) -> i128 {
    match self {
      TypedElement::BigUint64 => i128::from(n as u64),
      _ => i128::from(n as i64),
    }
  }

  /// `items` packed little-endian, each written as [`Self::stored`] or [`Self::stored_big`] stores it. `None` when an item is not a number. A 64-bit element takes only an integer.
  pub fn pack<'a>(self, items: impl IntoIterator<Item = &'a Value>) -> Option<Vec<u8>> {
    let items = items.into_iter();
    let mut out = Vec::with_capacity(items.size_hint().0 * self.bytes());
    for item in items {
      if self.is_big() {
        let n = match item {
          Value::Int(n) => *n,
          Value::UInt(n) => *n as i128,
          _ => return None,
        };
        match self {
          TypedElement::BigUint64 => out.extend((n as u64).to_le_bytes()),
          _ => out.extend((n as i64).to_le_bytes()),
        }
        continue;
      }
      let n = self.stored(match item {
        Value::F64(n) => *n,
        Value::F32(n) => f64::from(*n),
        Value::Int(n) => *n as f64,
        Value::UInt(n) => *n as f64,
        _ => return None,
      });
      match self {
        TypedElement::Int8 => out.extend((n as i8).to_le_bytes()),
        TypedElement::Uint8 | TypedElement::Uint8Clamped => out.push(n as u8),
        TypedElement::Int16 => out.extend((n as i16).to_le_bytes()),
        TypedElement::Uint16 => out.extend((n as u16).to_le_bytes()),
        TypedElement::Int32 => out.extend((n as i32).to_le_bytes()),
        TypedElement::Uint32 => out.extend((n as u32).to_le_bytes()),
        TypedElement::Float16 => out.extend(f16_bits(n).to_le_bytes()),
        TypedElement::Float32 => out.extend(if n.is_nan() { F32_NAN } else { (n as f32).to_bits() }.to_le_bytes()),
        TypedElement::Float64 => out.extend(if n.is_nan() { f64::NAN.to_bits() } else { n.to_bits() }.to_le_bytes()),
        TypedElement::BigInt64 | TypedElement::BigUint64 => unreachable!("taken above"),
      }
    }
    Some(out)
  }

  /// The items `data` packs, as JavaScript reads them: a number each, a bigint for a 64-bit element. Bytes past the last whole element are left out.
  pub fn unpack(self, data: &[u8]) -> Vec<Value> {
    data.chunks_exact(self.bytes()).map(|raw| self.read(raw)).collect()
  }

  /// The item the first [`Self::bytes`] bytes of `raw` pack.
  ///
  /// # Panics
  ///
  /// When `raw` is shorter than one element.
  pub fn read(self, raw: &[u8]) -> Value {
    fn le<const N: usize>(raw: &[u8]) -> [u8; N] {
      raw[..N].try_into().expect("a whole element")
    }
    match self {
      TypedElement::Int8 => Value::F64(f64::from(raw[0] as i8)),
      TypedElement::Uint8 | TypedElement::Uint8Clamped => Value::F64(f64::from(raw[0])),
      TypedElement::Int16 => Value::F64(f64::from(i16::from_le_bytes(le(raw)))),
      TypedElement::Uint16 => Value::F64(f64::from(u16::from_le_bytes(le(raw)))),
      TypedElement::Int32 => Value::F64(f64::from(i32::from_le_bytes(le(raw)))),
      TypedElement::Uint32 => Value::F64(f64::from(u32::from_le_bytes(le(raw)))),
      TypedElement::Float16 => Value::F64(f16_value(u16::from_le_bytes(le(raw)))),
      TypedElement::Float32 => Value::F64(f64::from(f32::from_le_bytes(le(raw)))),
      TypedElement::Float64 => Value::F64(f64::from_le_bytes(le(raw))),
      TypedElement::BigInt64 => Value::Int(i128::from(i64::from_le_bytes(le(raw)))),
      TypedElement::BigUint64 => Value::Int(i128::from(u64::from_le_bytes(le(raw)))),
    }
  }

  /// `data` with every NaN of a float element written as the one quiet NaN, so two arrays holding the same items have the same bytes.
  fn canonical(self, mut data: Vec<u8>) -> Vec<u8> {
    match self {
      TypedElement::Float16 => {
        for raw in data.chunks_exact_mut(2) {
          let bits = u16::from_le_bytes([raw[0], raw[1]]);
          if bits & 0x7c00 == 0x7c00 && bits & 0x03ff != 0 {
            raw.copy_from_slice(&F16_NAN.to_le_bytes());
          }
        }
      }
      TypedElement::Float32 => {
        for raw in data.chunks_exact_mut(4) {
          if f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]).is_nan() {
            raw.copy_from_slice(&F32_NAN.to_le_bytes());
          }
        }
      }
      TypedElement::Float64 => {
        for raw in data.chunks_exact_mut(8) {
          if f64::from_le_bytes(raw.try_into().expect("eight bytes")).is_nan() {
            raw.copy_from_slice(&f64::NAN.to_bits().to_le_bytes());
          }
        }
      }
      _ => {}
    }
    data
  }
}

impl serde::Serialize for TypedElement {
  fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(self.tag())
  }
}

impl<'de> serde::Deserialize<'de> for TypedElement {
  fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    let tag = String::deserialize(deserializer)?;
    TypedElement::of_tag(&tag).ok_or_else(|| serde::de::Error::custom(format!("`{tag}` is not a typed array element")))
  }
}

/// A typed array in the value model: its element and its items packed little-endian. A `Uint8Array` is `Value::Bytes`, so no `TypedArray` holds `Uint8`: [`Value::typed_array`] makes either.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedArray {
  element: TypedElement,
  data: Vec<u8>,
}

impl TypedArray {
  /// The typed array of `element` whose items are `data`, packed little-endian. `None` when `data` is not a whole number of elements. `None` for `Uint8` too, which is `Value::Bytes`.
  pub fn from_le_bytes(element: TypedElement, data: Vec<u8>) -> Option<TypedArray> {
    (element != TypedElement::Uint8 && data.len() % element.bytes() == 0).then(|| TypedArray { element, data: element.canonical(data) })
  }

  pub fn element(&self) -> TypedElement {
    self.element
  }

  /// How many items it holds.
  pub fn len(&self) -> usize {
    self.data.len() / self.element.bytes()
  }

  pub fn is_empty(&self) -> bool {
    self.data.is_empty()
  }

  /// The items packed little-endian.
  pub fn as_le_bytes(&self) -> &[u8] {
    &self.data
  }

  pub fn into_le_bytes(self) -> Vec<u8> {
    self.data
  }

  /// The items as JavaScript reads them: a number each, a bigint for a 64-bit element.
  pub fn items(&self) -> Vec<Value> {
    self.element.unpack(&self.data)
  }
}

macro_rules! of_items {
  ($($from:ident $to:ident $element:ident $item:ty;)*) => {
    impl TypedArray {
      $(
        #[doc = concat!("A `", stringify!($element), "Array` of `items`.")]
        pub fn $from(items: &[$item]) -> TypedArray {
          TypedArray { element: TypedElement::$element, data: TypedElement::$element.canonical(items.iter().flat_map(|item| item.to_le_bytes()).collect()) }
        }

        #[doc = concat!("The items of a `", stringify!($element), "Array`, `None` for an array of any other element.")]
        pub fn $to(&self) -> Option<Vec<$item>> {
          (self.element == TypedElement::$element).then(|| self.data.chunks_exact(std::mem::size_of::<$item>()).map(|raw| <$item>::from_le_bytes(raw.try_into().expect("a whole element"))).collect())
        }
      )*
    }
  };
}

of_items! {
  from_i8s to_i8s Int8 i8;
  from_clamped to_clamped Uint8Clamped u8;
  from_i16s to_i16s Int16 i16;
  from_u16s to_u16s Uint16 u16;
  from_i32s to_i32s Int32 i32;
  from_u32s to_u32s Uint32 u32;
  from_f16_bits to_f16_bits Float16 u16;
  from_f32s to_f32s Float32 f32;
  from_f64s to_f64s Float64 f64;
  from_i64s to_i64s BigInt64 i64;
  from_u64s to_u64s BigUint64 u64;
}

impl Value {
  /// The typed array of `element` whose items are `data`, packed little-endian: `Value::Bytes` for `Uint8`, a `Value::TypedArray` for any other. `None` when `data` is not a whole number of elements.
  pub fn typed_array(element: TypedElement, data: Vec<u8>) -> Option<Value> {
    match element {
      TypedElement::Uint8 => Some(Value::Bytes(data)),
      element => TypedArray::from_le_bytes(element, data).map(Value::TypedArray),
    }
  }

  /// The element and the packed items of bytes or a typed array, `None` for any other value.
  pub fn as_typed_array(&self) -> Option<(TypedElement, &[u8])> {
    match self {
      Value::Bytes(bytes) => Some((TypedElement::Uint8, bytes)),
      Value::TypedArray(array) => Some((array.element, &array.data)),
      _ => None,
    }
  }
}

impl From<TypedArray> for Value {
  fn from(array: TypedArray) -> Self {
    Value::TypedArray(array)
  }
}

/// `Math.f16round(x)`: the nearest IEEE 754 half-precision value, ties to even, past 65504 an infinity.
pub fn f16round(x: f64) -> f64 {
  if !x.is_finite() || x == 0.0 {
    return x;
  }
  let a = x.abs();
  if a >= 65520.0 {
    return f64::INFINITY.copysign(x);
  }
  let exponent = (((a.to_bits() >> 52) & 0x7ff) as i32 - 1023).max(-14);
  let quantum = 2f64.powi(exponent - 10);
  ((a / quantum).round_ties_even() * quantum).copysign(x)
}

/// The IEEE 754 half-precision bits of `n` rounded to a half value.
fn f16_bits(n: f64) -> u16 {
  let n = f16round(n);
  let sign = if n.is_sign_negative() { 0x8000 } else { 0 };
  let a = n.abs();
  if a.is_nan() {
    return F16_NAN;
  }
  if a.is_infinite() {
    return sign | 0x7c00;
  }
  if a == 0.0 {
    return sign;
  }
  let exponent = ((a.to_bits() >> 52) & 0x7ff) as i32 - 1023;
  if exponent < -14 {
    return sign | (a / 2f64.powi(-24)).round() as u16;
  }
  let mantissa = ((a / 2f64.powi(exponent) - 1.0) * 1024.0).round() as u16;
  sign | (((exponent + 15) as u16) << 10) | mantissa
}

fn f16_value(bits: u16) -> f64 {
  let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
  let exponent = i32::from((bits >> 10) & 0x1f);
  let mantissa = f64::from(bits & 0x3ff);
  sign * match exponent {
    0 => mantissa * 2f64.powi(-24),
    31 if mantissa == 0.0 => f64::INFINITY,
    31 => f64::NAN,
    e => (1.0 + mantissa / 1024.0) * 2f64.powi(e - 15),
  }
}
