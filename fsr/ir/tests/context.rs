//! The IR's reads of the request context agree with the table of its fields.

use snapfire_fsr_core::context::{Access, ContextField};
use snapfire_fsr_ir::ast::Expr;

#[test]
fn a_field_has_a_read_as_a_value_exactly_when_the_table_says_it_is_one() {
  for field in ContextField::ALL {
    let read = Expr::of_context(*field);
    assert_eq!(read.is_some(), field.access().whole(), "{}", field.name());
    if let Some(read) = read {
      assert_eq!(read.context_field(), Some(*field), "{}", field.name());
    }
  }
}

#[test]
fn a_field_has_a_read_by_key_exactly_when_the_table_says_it_has_one() {
  for field in ContextField::ALL {
    let read = Expr::of_context_key(*field, "k".to_owned());
    let by_key = field.access().keyed() || field.access() == Access::WholeOrPath;
    assert_eq!(read.is_some(), by_key, "{}", field.name());
    if let Some(read) = read {
      assert_eq!(read.context_field(), Some(*field), "{}", field.name());
    }
  }
}

/// DEFECTS 1.365.
#[test]
fn the_browser_falls_back_to_the_same_default_locale() {
  use snapfire_fsr_core::context::DEFAULT_LOCALE;
  let std_ts = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../client/src/std.ts")).unwrap();
  let fallback = format!("return tag ? tag.replace(/_/g, \"-\") : \"{DEFAULT_LOCALE}\";");
  assert!(std_ts.contains(&fallback), "`client/src/std.ts` no longer falls back to `{DEFAULT_LOCALE}` as `Ambient::bcp47` does");
}
