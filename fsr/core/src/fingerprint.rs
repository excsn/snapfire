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

fn write_len(h: &mut Xxh3, len: usize) {
  h.update(&(len as u64).to_le_bytes());
}

fn write_str(h: &mut Xxh3, s: &str) {
  write_len(h, s.len());
  h.update(s.as_bytes());
}

pub(crate) fn canonical_f64_bits(v: f64) -> u64 {
  if v.is_nan() { 0x7ff8_0000_0000_0000 } else { v.to_bits() }
}

pub(crate) fn canonical_f32_bits(v: f32) -> u32 {
  if v.is_nan() { 0x7fc0_0000 } else { v.to_bits() }
}

fn write_map(h: &mut Xxh3, map: &crate::value::ValueMap) {
  write_len(h, map.len());
  let mut keys: Vec<&crate::value::Key> = map.keys().collect();
  keys.sort_unstable();
  for key in keys {
    write_str(h, key);
    map.get(key.as_str()).expect("a key of this map").write_canonical(h);
  }
}

impl Fingerprint for Value {
  fn write_canonical(&self, h: &mut Xxh3) {
    match self {
      Value::Null => h.update(&[0]),
      Value::Undefined => h.update(&[13]),
      Value::Bool(v) => {
        h.update(&[1]);
        h.update(&[*v as u8]);
      }
      Value::Int(v) => {
        h.update(&[2]);
        h.update(&v.to_le_bytes());
      }
      Value::UInt(v) => match i128::try_from(*v) {
        Ok(i) => {
          h.update(&[2]);
          h.update(&i.to_le_bytes());
        }
        Err(_) => {
          h.update(&[3]);
          h.update(&v.to_le_bytes());
        }
      },
      Value::F32(v) => {
        h.update(&[4]);
        h.update(&canonical_f32_bits(*v).to_le_bytes());
      }
      Value::F64(v) => {
        h.update(&[5]);
        h.update(&canonical_f64_bits(*v).to_le_bytes());
      }
      Value::Str(v) => {
        h.update(&[6]);
        write_str(h, v);
      }
      Value::Bytes(v) => {
        h.update(&[7]);
        write_len(h, v.len());
        h.update(v);
      }
      Value::TypedArray(v) => {
        h.update(&[8]);
        v.write_canonical(h);
      }
      Value::Seq(v) => {
        h.update(&[9]);
        write_len(h, v.len());
        for item in v {
          item.write_canonical(h);
        }
      }
      Value::Map(v) => v.write_canonical(h),
      Value::Variant { tag, payload } => {
        h.update(&[11]);
        write_str(h, tag);
        match payload {
          None => h.update(&[0]),
          Some(p) => {
            h.update(&[1]);
            p.write_canonical(h);
          }
        }
      }
      Value::Ref { kind, id } => {
        h.update(&[12]);
        h.update(&[match kind {
          RefKind::Action => 0,
          RefKind::Module => 1,
        }]);
        write_str(h, id);
      }
    }
  }
}

/// The same bytes `Value::Map` writes, which delegates here, so hashing a
/// loader's result and hashing it wrapped in a `Value` cannot disagree.
impl Fingerprint for crate::value::ValueMap {
  fn write_canonical(&self, h: &mut Xxh3) {
    h.update(&[10]);
    write_map(h, self);
  }
}

impl Fingerprint for TypedArray {
  fn write_canonical(&self, h: &mut Xxh3) {
    // The number each element was first hashed under, which no later element may take.
    h.update(&[match self.element() {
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
    write_len(h, self.len());
    h.update(self.as_le_bytes());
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
