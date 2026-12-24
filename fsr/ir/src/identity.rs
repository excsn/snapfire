//! The fingerprint a lowered function is known by.

use snapfire_fsr_core::CanonicalKey;

use crate::ast::{Consts, Expr};
use crate::sexpr::{expr_to_sx, inline, Sx};

/// A hash of a lowered function: its s-expression, then the name and the
/// s-expression of each constant it reads from `consts`, the constants those
/// read included. Helpers it calls are inlined in the function, so a change
/// to one changes this hash too; a change anywhere else in the file does not.
///
/// The lowerer names some locals it makes after the byte offset it made them
/// at, `$caught812`. Each such name the function binds is numbered by where it
/// first appears instead, so text moving above the function leaves the hash
/// as it was. Any other name is hashed as written.
pub fn function_fingerprint(function: &Expr, consts: &Consts) -> u64 {
  let mut key = CanonicalKey::new();
  key.push_str(&canonical(function));
  let mut read = Vec::new();
  consts_read(function, &mut read);
  let mut at = 0;
  while at < read.len() {
    let name = read[at].clone();
    key.push_str(&name);
    match consts.get(&name) {
      Some(expr) => {
        key.push_u64(1).push_str(&canonical(expr));
        consts_read(expr, &mut read);
      }
      None => {
        key.push_u64(0);
      }
    }
    at += 1;
  }
  key.fingerprint()
}

fn consts_read(expr: &Expr, out: &mut Vec<String>) {
  expr.visit(&mut |e| {
    if let Expr::Const(name) = e {
      if !out.contains(name) {
        out.push(name.clone());
      }
    }
  });
}

fn canonical(expr: &Expr) -> String {
  let mut free = Vec::new();
  expr.free_vars(&mut free);
  let mut sx = expr_to_sx(expr);
  let mut renamed = Vec::new();
  renumber(&mut sx, &free, &mut renamed);
  inline(&sx)
}

/// `$word123...` split at its offset: the word with its `$` and what follows the digits. `None` for any other name.
fn offset_name(name: &str) -> Option<(&str, &str)> {
  let rest = name.strip_prefix('$')?;
  let word = rest.bytes().take_while(u8::is_ascii_lowercase).count();
  let digits = rest[word..].bytes().take_while(u8::is_ascii_digit).count();
  if word == 0 || digits == 0 {
    return None;
  }
  Some((&name[..1 + word], &rest[word + digits..]))
}

fn renumber(sx: &mut Sx, free: &[String], renamed: &mut Vec<(String, String)>) {
  match sx {
    Sx::Sym(name) => {
      if free.contains(name) {
        return;
      }
      if let Some((_, to)) = renamed.iter().find(|(from, _)| from == name) {
        *name = to.clone();
        return;
      }
      if let Some((word, tail)) = offset_name(name) {
        let to = format!("{word}#{}{tail}", renamed.len());
        renamed.push((name.clone(), to.clone()));
        *name = to;
      }
    }
    Sx::Str(_) => {}
    Sx::List(items) => items.iter_mut().for_each(|item| renumber(item, free, renamed)),
    Sx::Interp(inner) => renumber(inner, free, renamed),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn an_offset_name_splits_at_its_digits() {
    assert_eq!(offset_name("$caught812"), Some(("$caught", "")));
    assert_eq!(offset_name("$set40$count"), Some(("$set", "$count")));
    assert_eq!(offset_name("$fx7:name"), Some(("$fx", ":name")));
    for plain in ["$props", "$1", "caught812", "$", "$Caught812"] {
      assert_eq!(offset_name(plain), None, "{plain}");
    }
  }
}
