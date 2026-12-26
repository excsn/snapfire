//! `env(name, options?)` from `@snapfire/fsr/host`: a variable of the host process's environment. The value is marked server only unless `options.plain` is true, so no response to the browser may carry it.

use crate::ext::{Ambient, Extensions, Reach};
use crate::interp::Fail;
use snapfire_fsr_core::ext::Taints;
use snapfire_fsr_core::Value;
use snapfire_fsr_runtime::FailureKind;

/// The module and the name the extension is registered under and a lowered call names.
pub const MODULE: &str = "server";
pub const NAME: &str = "env";

pub fn register(extensions: &mut Extensions) {
  extensions.register("server.env", Reach::Body, env);
}

/// The variable a lowered `env` call reads, when its first argument is a name written out.
pub fn variable<'a>(module: &str, name: &str, args: &'a [crate::ast::Expr]) -> Option<&'a str> {
  match (module == MODULE && name == NAME, args.first()) {
    (true, Some(crate::ast::Expr::Lit(crate::ast::Lit::Str(variable)))) => Some(variable.as_str()),
    _ => None,
  }
}

fn env(ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let Some(Value::Str(name)) = args.first() else {
    return Err(Fail::new(FailureKind::Internal, "env takes the variable's name, a string"));
  };
  let plain = match args.get(1) {
    Some(Value::Map(options)) => matches!(options.get("plain"), Some(Value::Bool(true))),
    None | Some(Value::Null | Value::Undefined) => false,
    Some(_) => return Err(Fail::new(FailureKind::Internal, "env takes its options as an object, `{ plain: true }`")),
  };
  let Ok(value) = std::env::var(name.as_str()) else {
    return Err(Fail::new(FailureKind::Internal, format!("the environment has no `{name}`, which a body reads with `env`")));
  };
  if !plain {
    if value.chars().count() < Taints::SHORTEST {
      return Err(Fail::new(FailureKind::Internal, format!("`{name}` holds fewer than {} characters, too few to keep out of a response; read it as `env(\"{name}\", {{ plain: true }})`", Taints::SHORTEST)));
    }
    ambient.taints.mark(&value, &format!("the environment's `{name}`"))?;
  }
  Ok(Value::str(value))
}
