use xxhash_rust::xxh3::Xxh3;

use crate::node::Node;
use crate::plan::PlanNode;
use crate::value::{RefKind, TypedArray, TypedElement, Value};

/// Canonical content hash. Equal values hash equal regardless of construction
/// history: map entries are hashed in key order, every NaN collapses to one bit
/// pattern and an unsigned value that fits i128 hashes as its signed form.
pub trait Fingerprint {
  fn write_canonical(&self, h: &mut Xxh3);

  fn fingerprint(&self) -> u64 {
    let mut h = Xxh3::new();
    self.write_canonical(&mut h);
    h.digest()
  }
}

/// Where the canonical encoding is written: a hasher for a fingerprint or a
/// buffer for a [`CanonicalKey`].
trait CanonicalSink {
  fn put(&mut self, bytes: &[u8]);
}

impl CanonicalSink for Xxh3 {
  #[inline(always)]
  fn put(&mut self, bytes: &[u8]) {
    self.update(bytes);
  }
}

impl CanonicalSink for Vec<u8> {
  #[inline(always)]
  fn put(&mut self, bytes: &[u8]) {
    self.extend_from_slice(bytes);
  }
}

/// The canonical encoding of a value as bytes, for a key compared byte for
/// byte. Its bytes are the ones [`Fingerprint`] hashes, so
/// `CanonicalKey::of(v).fingerprint() == v.fingerprint()`. A key of several
/// parts is built with the `push_` methods in a fixed order.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CanonicalKey(Vec<u8>);

impl CanonicalKey {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn of(value: &Value) -> Self {
    let mut key = Self::new();
    key.push_value(value);
    key
  }

  pub fn push_value(&mut self, value: &Value) -> &mut Self {
    write_value(&mut self.0, value);
    self
  }

  /// The bytes `Value::Map` of this map writes, type tag included.
  pub fn push_map(&mut self, map: &crate::value::ValueMap) -> &mut Self {
    write_map_value(&mut self.0, map);
    self
  }

  pub fn push_str(&mut self, s: &str) -> &mut Self {
    write_str(&mut self.0, s);
    self
  }

  pub fn push_u64(&mut self, n: u64) -> &mut Self {
    self.0.put(&n.to_le_bytes());
    self
  }

  pub fn as_bytes(&self) -> &[u8] {
    &self.0
  }

  pub fn fingerprint(&self) -> u64 {
    xxhash_rust::xxh3::xxh3_64(&self.0)
  }
}

#[inline(always)]
fn write_len<S: CanonicalSink>(h: &mut S, len: usize) {
  h.put(&(len as u64).to_le_bytes());
}

#[inline(always)]
fn write_str<S: CanonicalSink>(h: &mut S, s: &str) {
  write_len(h, s.len());
  h.put(s.as_bytes());
}

pub(crate) fn canonical_f64_bits(v: f64) -> u64 {
  if v.is_nan() { 0x7ff8_0000_0000_0000 } else { v.to_bits() }
}

pub(crate) fn canonical_f32_bits(v: f32) -> u32 {
  if v.is_nan() { 0x7fc0_0000 } else { v.to_bits() }
}

fn write_map<S: CanonicalSink>(h: &mut S, map: &crate::value::ValueMap) {
  write_len(h, map.len());
  let mut keys: Vec<&crate::value::Key> = map.keys().collect();
  keys.sort_unstable();
  for key in keys {
    write_str(h, key);
    write_value(h, map.get(key.as_str()).expect("a key of this map"));
  }
}

fn write_map_value<S: CanonicalSink>(h: &mut S, map: &crate::value::ValueMap) {
  h.put(&[10]);
  write_map(h, map);
}

fn write_value<S: CanonicalSink>(h: &mut S, value: &Value) {
  match value {
    Value::Null => h.put(&[0]),
    Value::Undefined => h.put(&[13]),
    Value::Bool(v) => {
      h.put(&[1]);
      h.put(&[*v as u8]);
    }
    Value::Int(v) => {
      h.put(&[2]);
      h.put(&v.to_le_bytes());
    }
    Value::UInt(v) => match i128::try_from(*v) {
      Ok(i) => {
        h.put(&[2]);
        h.put(&i.to_le_bytes());
      }
      Err(_) => {
        h.put(&[3]);
        h.put(&v.to_le_bytes());
      }
    },
    Value::F32(v) => {
      h.put(&[4]);
      h.put(&canonical_f32_bits(*v).to_le_bytes());
    }
    Value::F64(v) => {
      h.put(&[5]);
      h.put(&canonical_f64_bits(*v).to_le_bytes());
    }
    Value::Str(v) => {
      h.put(&[6]);
      write_str(h, v);
    }
    Value::Bytes(v) => {
      h.put(&[7]);
      write_len(h, v.len());
      h.put(v);
    }
    Value::TypedArray(v) => {
      h.put(&[8]);
      write_typed_array(h, v);
    }
    Value::Seq(v) => {
      h.put(&[9]);
      write_len(h, v.len());
      for item in v {
        write_value(h, item);
      }
    }
    Value::Map(v) => write_map_value(h, v),
    Value::Variant { tag, payload } => {
      h.put(&[11]);
      write_str(h, tag);
      match payload {
        None => h.put(&[0]),
        Some(p) => {
          h.put(&[1]);
          write_value(h, p);
        }
      }
    }
    Value::Ref { kind, id } => {
      h.put(&[12]);
      h.put(&[match kind {
        RefKind::Action => 0,
        RefKind::Module => 1,
      }]);
      write_str(h, id);
    }
  }
}

fn write_typed_array<S: CanonicalSink>(h: &mut S, array: &TypedArray) {
  // The number each element was first hashed under, which no later element may take.
  h.put(&[match array.element() {
    TypedElement::Int8 => 0,
    TypedElement::Uint8 => 1,
    TypedElement::Int16 => 2,
    TypedElement::Uint16 => 3,
    TypedElement::Int32 => 4,
    TypedElement::Uint32 => 5,
    TypedElement::BigInt64 => 6,
    TypedElement::BigUint64 => 7,
    TypedElement::Float32 => 8,
    TypedElement::Float64 => 9,
    TypedElement::Uint8Clamped => 10,
    TypedElement::Float16 => 11,
  }]);
  write_len(h, array.len());
  h.put(array.as_le_bytes());
}

impl Fingerprint for Value {
  fn write_canonical(&self, h: &mut Xxh3) {
    write_value(h, self);
  }
}

/// The same bytes `Value::Map` writes, so hashing a loader's result and
/// hashing it wrapped in a `Value` cannot disagree.
impl Fingerprint for crate::value::ValueMap {
  fn write_canonical(&self, h: &mut Xxh3) {
    write_map_value(h, self);
  }
}

impl Fingerprint for TypedArray {
  fn write_canonical(&self, h: &mut Xxh3) {
    write_typed_array(h, self);
  }
}

impl Fingerprint for Node {
  fn write_canonical(&self, h: &mut Xxh3) {
    match self {
      Node::Text(v) => {
        h.update(&[0]);
        write_str(h, v);
      }
      Node::Raw(v) => {
        h.update(&[1]);
        write_str(h, &v.0);
      }
      Node::Seq(v) => {
        h.update(&[2]);
        write_len(h, v.len());
        for item in v {
          item.write_canonical(h);
        }
      }
      Node::Client { module, props, children, rendered } => {
        h.update(&[3]);
        write_str(h, &module.path);
        write_str(h, &module.export);
        write_map(h, props);
        write_len(h, children.len());
        for child in children {
          child.write_canonical(h);
        }
        h.update(&[u8::from(*rendered)]);
      }
      Node::Pending { slot, fallback } => {
        h.update(&[4]);
        h.update(&slot.0.to_le_bytes());
        fallback.write_canonical(h);
      }
      Node::Slot(name) => {
        h.update(&[5]);
        h.update(name.0.as_bytes());
      }
      Node::Placed { target, nodes } => {
        h.update(&[6]);
        write_str(h, &target.spelling());
        write_len(h, nodes.len());
        for node in nodes {
          node.write_canonical(h);
        }
      }
      Node::Outlet(name) => {
        h.update(&[7]);
        write_str(h, name);
      }
    }
  }
}

/// A plan's shape and what it names, not how its nodes happen to be
/// numbered: renumbering a structurally identical plan must not change its
/// digest or a rebuild that shifts one id invalidates every entry below it.
impl Fingerprint for PlanNode {
  fn write_canonical(&self, h: &mut Xxh3) {
    write_str(h, &self.module.path);
    write_str(h, &self.module.export);
    match &self.data_source {
      None => h.update(&[0]),
      Some(ds) => {
        h.update(&[1]);
        write_str(h, &ds.0);
      }
    }
    h.update(&[self.deferred as u8]);
    match &self.fallback {
      None => h.update(&[0]),
      Some(m) => {
        h.update(&[1]);
        write_str(h, &m.path);
        write_str(h, &m.export);
      }
    }
    match &self.error {
      None => h.update(&[0]),
      Some(m) => {
        h.update(&[1]);
        write_str(h, &m.path);
        write_str(h, &m.export);
      }
    }
    match &self.cache_key {
      None => h.update(&[0]),
      Some(k) => {
        h.update(&[1]);
        write_str(h, &k.0);
      }
    }
    write_len(h, self.children.len());
    for (slot, child) in &self.children {
      write_str(h, &slot.0);
      child.write_canonical(h);
    }
  }
}
