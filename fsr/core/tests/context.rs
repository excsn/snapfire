//! The tables of the request context and of the kinds of body: each field is found by its own name and declared with its type, and each kind names what it is read from.

use snapfire_fsr_core::context::{ctx_members, Access, BodyKind, ContextField, Exports};

#[test]
fn every_field_is_found_by_its_name_and_no_other_name_finds_one() {
  for field in ContextField::ALL {
    assert_eq!(ContextField::from_name(field.name()), Some(*field));
  }
  for other in ["input", "data", "request", "theme", "next", "ctx", ""] {
    assert_eq!(ContextField::from_name(other), None, "{other}");
  }
}

#[test]
fn the_interface_declares_each_field_once_with_its_type() {
  let members = ctx_members();
  for (line, expected) in [("query", "  query: Record<string, string>;\n"), ("host", "  host: string | null;\n"), ("locales", "  locales: string[];\n"), ("now", "  now: bigint;\n"), ("params", "  params: Routes[P];\n")] {
    assert_eq!(members.matches(&format!("  {line}: ")).count(), 1, "{line}");
    assert!(members.contains(expected), "{line}: {members}");
  }
  assert_eq!(members.lines().filter(|l| !l.trim_start().starts_with("/**")).count(), ContextField::ALL.len());
}

#[test]
fn a_field_read_only_by_key_or_only_by_a_call_is_not_a_value_on_its_own() {
  for (field, whole, keyed) in [(ContextField::Session, false, true), (ContextField::Config, false, true), (ContextField::Services, false, false), (ContextField::Native, false, false), (ContextField::Params, true, true), (ContextField::Locale, true, false), (ContextField::Identity, true, false)] {
    assert_eq!((field.access().whole(), field.access().keyed()), (whole, keyed), "{field:?}");
  }
  assert_eq!(ContextField::Identity.access(), Access::WholeOrPath);
}

#[test]
fn the_extra_value_of_a_kind_is_not_named_as_a_context_field_is() {
  for kind in BodyKind::ALL {
    if let Some(extra) = kind.extra() {
      assert_eq!(ContextField::from_name(extra.name), None, "{}", kind.label());
    }
  }
}

#[test]
fn every_kind_names_a_file_and_an_export_to_be_read_from() {
  for kind in BodyKind::ALL {
    assert!(!kind.files().is_empty(), "{}", kind.label());
    assert!(!matches!(kind.exports(), Exports::Named([])), "{}", kind.label());
  }
}
