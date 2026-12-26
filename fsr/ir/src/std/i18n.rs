//! `i18n.t`, which `t` from the standard library lowers to: a key looked up
//! in the ambient locale's catalog and the message under it filled with the
//! arguments. `i18n.rich` answers the same message as pieces. `rich` lowers
//! to a call of it and applies each tag's function to what the tag wraps.

use snapfire_fsr_core::{Value, ValueMap};

use crate::ext::{text, Ambient, Extensions, Reach};
use crate::interp::Fail;

pub fn register(extensions: &mut Extensions) {
  extensions.register("i18n.t", Reach::Render, t);
  extensions.register("i18n.rich", Reach::Render, rich);
}

/// The pieces of the message under `key` filled with the arguments object at `args[1]`. A key no catalog holds answers as itself.
fn filled(what: &str, ambient: &Ambient, args: &[Value]) -> Result<(String, Vec<super::message::Piece>), Fail> {
  let key = text(what, args, 0)?;
  let options = match args.get(1) {
    Some(Value::Map(map)) => Some(map),
    None | Some(Value::Null | Value::Undefined) => None,
    Some(other) => return Err(crate::interp::type_error(what, "an arguments object", other)),
  };
  let pieces = match ambient.catalogs.as_ref().and_then(|catalogs| catalogs.lookup(&ambient.locale, key)) {
    Some(message) => super::message::fill(ambient, message, options)?,
    None => vec![super::message::Piece::Text(key.to_owned())],
  };
  Ok((key.to_owned(), pieces))
}

fn t(ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let (key, pieces) = filled("i18n.t", ambient, args)?;
  match super::message::text(pieces) {
    Ok(text) => Ok(Value::str(text)),
    Err(tag) => Err(Fail::internal(format!("i18n.t: `{key}` holds the tag `<{tag}>`, which `t` has no element for; read it with `rich`, which takes what each tag becomes"))),
  }
}

/// `i18n.rich(key, args?)`: the message as a list of pieces, each a string or `{ tag, children }` with the pieces the tag wraps.
fn rich(ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let (_, pieces) = filled("i18n.rich", ambient, args)?;
  Ok(listed(pieces))
}

fn listed(pieces: Vec<super::message::Piece>) -> Value {
  Value::seq(
    pieces
      .into_iter()
      .map(|piece| match piece {
        super::message::Piece::Text(text) => Value::str(text),
        super::message::Piece::Tag { name, children } => {
          let mut map = ValueMap::default();
          map.insert("tag".to_owned(), Value::str(name));
          map.insert("children".to_owned(), listed(children));
          Value::Map(map)
        }
      })
      .collect::<Vec<_>>(),
  )
}
