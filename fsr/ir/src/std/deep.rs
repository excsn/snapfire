//! `deep`: two values compared all the way down. The browser half is `deep.equal` in the client library's `std` module.

use snapfire_fsr_core::value::Collection;
use snapfire_fsr_core::Value;

use crate::ext::{Extensions, Reach};

pub fn register(extensions: &mut Extensions) {
  extensions.register("deep.equal", Reach::Render, |_, args| {
    let (a, b) = (args.first().unwrap_or(&Value::Undefined), args.get(1).unwrap_or(&Value::Undefined));
    Ok(Value::Bool(equal(a, b, &mut Vec::new())))
  });
}

fn number(value: &Value) -> Option<f64> {
  match value {
    Value::Int(n) => Some(*n as f64),
    Value::UInt(n) => Some(*n as f64),
    Value::F32(f) => Some(*f as f64),
    Value::F64(f) => Some(*f),
    _ => None,
  }
}

/// A typed array as the array of its items, any other value as it is.
fn items(value: &Value) -> Value {
  match value {
    Value::TypedArray(_) | Value::Bytes(_) => crate::interp::as_items(value.clone()),
    other => other.clone(),
  }
}

/// Whether `a` and `b` are the same value all the way down: numbers as `Object.is` compares them, arrays item by item, objects by their keys in any order, a `Set` by its values in any order. `comparing` holds each pair of objects or arrays being compared, by address, so a value that holds itself ends.
pub fn equal(a: &Value, b: &Value, comparing: &mut Vec<(usize, usize)>) -> bool {
  if let (Some(x), Some(y)) = (number(a), number(b)) {
    return (x.is_nan() && y.is_nan()) || (x == y && x.is_sign_negative() == y.is_sign_negative());
  }
  match (&items(a), &items(b)) {
    (Value::Seq(x), Value::Seq(y)) => {
      if x.kind() != y.kind() || x.len() != y.len() {
        return false;
      }
      let pair = (x.addr(), y.addr());
      if comparing.contains(&pair) {
        return true;
      }
      comparing.push(pair);
      let same = match x.kind() {
        Collection::Set => {
          let mut taken = vec![false; y.len()];
          x.iter().all(|item| match y.iter().enumerate().position(|(at, other)| !taken[at] && equal(item, other, comparing)) {
            Some(at) => {
              taken[at] = true;
              true
            }
            None => false,
          })
        }
        _ => x.iter().zip(y.iter()).all(|(item, other)| equal(item, other, comparing)),
      };
      comparing.pop();
      same
    }
    (Value::Map(x), Value::Map(y)) => {
      if x.kind() != y.kind() || x.len() != y.len() {
        return false;
      }
      let pair = (x.addr(), y.addr());
      if comparing.contains(&pair) {
        return true;
      }
      comparing.push(pair);
      let same = x.iter().all(|(key, value)| y.get(key).is_some_and(|other| equal(value, other, comparing)));
      comparing.pop();
      same
    }
    (Value::Variant { tag, payload }, Value::Variant { tag: other_tag, payload: other }) => {
      tag == other_tag
        && match (payload, other) {
          (Some(held), Some(other)) => equal(held, other, comparing),
          (None, None) => true,
          _ => false,
        }
    }
    (x, y) => x == y,
  }
}
