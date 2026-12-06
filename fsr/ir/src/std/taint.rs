//! `taint(value, why)` from `@snapfire/fsr/host`: marks a value as server only for the rest of the request. The host refuses any response to the browser that carries it.

use crate::ext::{Ambient, Extensions, Reach};
use crate::interp::Fail;
use snapfire_fsr_core::ext::Taints;
use snapfire_fsr_core::Value;
use snapfire_fsr_runtime::FailureKind;

pub fn register(extensions: &mut Extensions) {
  extensions.register("server.taint", Reach::Body, taint);
}

/// Marks a string, or each string of at least [`Taints::SHORTEST`] characters an object or an array holds, and answers the value unchanged.
fn taint(ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let (Some(value), Some(Value::Str(why))) = (args.first(), args.get(1)) else {
    return Err(Fail::new(FailureKind::Internal, "taint takes a value and the reason it is server only, a string"));
  };
  match value {
    Value::Str(text) => ambient.taints.mark(text.as_str(), why.as_str())?,
    Value::Map(_) | Value::Seq(_) => {
      let mut marked = 0;
      let mut waiting = vec![value];
      while let Some(held) = waiting.pop() {
        match held {
          Value::Str(text) if text.chars().count() >= Taints::SHORTEST => {
            ambient.taints.mark(text.as_str(), why.as_str())?;
            marked += 1;
          }
          Value::Map(map) => waiting.extend(map.values()),
          Value::Seq(items) => waiting.extend(items.iter()),
          _ => {}
        }
      }
      if marked == 0 {
        return Err(Fail::new(FailureKind::Internal, format!("taint found no string of at least {} characters in the value to mark", Taints::SHORTEST)));
      }
    }
    _ => return Err(Fail::new(FailureKind::Internal, "taint marks a string, or the strings an object or an array holds")),
  }
  Ok(value.clone())
}
