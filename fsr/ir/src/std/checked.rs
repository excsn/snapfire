//! `server.checked(value, type)`: what the build writes around an answer a body reads as a contract type, `(await response.json()) as Item`. The host that has the contract holds the answer against the type and conforms it. An answer that is not one is the backend's fault.

use crate::ext::{text, Ambient, Extensions, Reach};
use crate::interp::Fail;
use snapfire_fsr_core::Value;
use snapfire_fsr_runtime::FailureKind;

/// The module and the name the extension is registered under and a lowered read names.
pub const MODULE: &str = "server";
pub const NAME: &str = "checked";

pub fn register(extensions: &mut Extensions) {
  extensions.register("server.checked", Reach::Body, checked);
}

fn checked(ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let value = args.first().cloned().unwrap_or(Value::Undefined);
  let name = text("server.checked", args, 1)?;
  match &ambient.types {
    None => Ok(value),
    Some(types) => types.check(name, value).map_err(|why| Fail::new(FailureKind::BadGateway, format!("the answer is not `{name}`: {why}"))),
  }
}
