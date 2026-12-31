//! What React 18.3 writes where it differs from 19. Its stable build leaves
//! custom element property support off, so every prop of a custom element
//! is coerced to a string.

use snapfire_fsr_core::Value;

use super::{write_attr, BOOLEAN};
use crate::interp::{scalar_str, Fail};

/// A custom element's attribute, coerced the way `'' + value` coerces it:
/// `true` is `"true"`, `false` is `"false"`, an array or a typed array is its
/// items joined by commas and an object is `[object Object]`. The one place
/// this departs from 18 is `className`, which the renderer writes as `class`
/// where 18 wrote `className` and 19 fixed it.
pub(super) fn custom_attribute(name: &str, value: &Value, out: &mut String) -> Result<(), Fail> {
  let mut text = String::new();
  coerce(value, &mut text)?;
  write_attr(name, &text, out);
  Ok(())
}

fn coerce(value: &Value, out: &mut String) -> Result<(), Fail> {
  match value {
    Value::Seq(items) => {
      for (i, item) in items.iter().enumerate() {
        if i > 0 {
          out.push(',');
        }
        if !matches!(item, Value::Null | Value::Undefined) {
          coerce(item, out)?;
        }
      }
    }
    Value::Bytes(bytes) => coerce(&Value::seq(bytes.iter().map(|b| Value::UInt((*b).into())).collect::<Vec<Value>>()), out)?,
    Value::TypedArray(array) => coerce(&Value::seq(array.items()), out)?,
    temporal @ Value::Variant { .. } if snapfire_fsr_core::value::typed::temporal(temporal).is_some() => out.push_str(snapfire_fsr_core::value::typed::temporal(temporal).map_or("", |(_, text)| text)),
    Value::Map(_) | Value::Variant { .. } | Value::Ref { .. } => out.push_str("[object Object]"),
    scalar => out.push_str(&scalar_str(scalar)?),
  }
  Ok(())
}

pub(super) fn is_boolean(name: &str) -> bool {
  BOOLEAN.contains(&name)
}

/// React 18 does not know `inert` or `popover` and drops a boolean on an attribute it does not know.
pub(super) fn drops_true(name: &str) -> bool {
  matches!(name, "inert" | "popover")
}
