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
