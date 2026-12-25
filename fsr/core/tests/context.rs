//! The tables of the request context and of the kinds of body: each field is found by its own name and declared with its type, and each kind names what it is read from.

use std::path::Path;

use snapfire_fsr_core::context::{ctx_members, field_names, mock_keys, mock_request_fields, mock_request_type, request_fields, request_line_members, test_imports, Access, BodyKind, ContextField, Exports, RequestField, Written};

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
fn the_interface_says_how_the_locale_is_spelled_above_the_field() {
  let members = ctx_members();
  assert!(members.contains("  /** The request's locale as the configuration spells it, `fr_FR` or `fr`; `en` without a `[locales]` section. */\n  locale: string;\n"), "{members}");
}

#[test]
fn the_files_a_build_reads_at_the_top_of_an_application_are_the_middleware_and_the_theme() {
  assert_eq!(BodyKind::root_files(), ["middleware.ts", "theme.ts"]);
  assert!(BodyKind::Middleware.at_root() && BodyKind::Theme.at_root() && !BodyKind::Action.at_root() && !BodyKind::Loader.at_root());
}

#[test]
fn the_request_line_declares_each_field_and_a_test_writes_the_ones_the_host_does_not_work_out() {
  for field in RequestField::ALL {
    assert_eq!(RequestField::from_name(field.name()), Some(*field));
  }
  let members = request_line_members();
  assert_eq!(members.lines().filter(|l| !l.trim_start().starts_with("/**")).count(), RequestField::ALL.len());
  assert!(members.contains("  site: string | null;\n") && members.contains("  payload: boolean;\n") && members.contains("  headers: Record<string, string>;\n"), "{members}");
  assert_eq!(mock_request_type(), "{ method: string; path: string; search?: string; site?: string | null; headers?: Record<string, string> }");
  assert_eq!(RequestField::Payload.written(), Written::Never);
  assert_eq!(mock_request_fields(), "`method`, `path`, `search`, `site` and `headers`");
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

/// Each document and the lists it carries between `<!-- fsr:<name> -->` and `<!-- /fsr:<name> -->`.
#[test]
fn the_documents_carry_the_lists_the_tables_write() {
  let fsr = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
  let carried: [(&str, &str, String); 16] = [
    ("docs/guide/103-testing-a-body.md", "trace-fields", snapfire_fsr_core::testing::trace_fields()),
    ("docs/guide/103-testing-a-body.md", "expect-helpers", snapfire_fsr_core::testing::expect_helpers()),
    ("docs/guide/103-testing-a-body.md", "negated-helpers", snapfire_fsr_core::testing::negated_helpers()),
    ("lower/API_REFERENCE.md", "expect-helpers", snapfire_fsr_core::testing::expect_helpers()),
    ("lower/API_REFERENCE.md", "negated-helpers", snapfire_fsr_core::testing::negated_helpers()),
    ("docs/guide/103-testing-a-body.md", "declarations", snapfire_fsr_core::testing::declarations("and")),
    ("docs/guide/103-testing-a-body.md", "modifiers", snapfire_fsr_core::testing::modifiers()),
    ("docs/guide/103-testing-a-body.md", "assert-methods", snapfire_fsr_core::testing::assert_methods()),
    ("lower/API_REFERENCE.md", "assert-methods", snapfire_fsr_core::testing::assert_methods()),
    ("cli/README.USAGE.md", "request-fields", request_fields()),
    ("cli/README.USAGE.md", "mock-request-fields", mock_request_fields()),
    ("docs/guide/103-testing-a-body.md", "any-types", snapfire_fsr_core::testing::any_types()),
    ("lower/API_REFERENCE.md", "context-fields", field_names()),
    ("lower/API_REFERENCE.md", "test-imports", test_imports()),
    ("cli/API_REFERENCE.md", "context-fields", field_names()),
    ("docs/guide/103-testing-a-body.md", "test-context", mock_keys()),
  ];
  let stale = snapfire_fsr_test_internal::stale_lists(&fsr, &carried);
  assert!(stale.is_empty(), "these differ from the tables; FSR_WRITE_REFERENCE=1 rewrites them:\n{}", stale.join("\n"));
}

/// DEFECTS 1.410.
#[test]
fn each_body_file_name_is_the_one_its_kind_lists() {
  use snapfire_fsr_core::context::{route_files, BodyKind};
  let file = |kind: BodyKind, at: usize| format!("{}.ts", kind.files()[at]);
  assert_eq!([file(BodyKind::Loader, 0), file(BodyKind::Loader, 1)], [route_files::PAGE_LOADER, route_files::LAYOUT_LOADER]);
  assert_eq!([file(BodyKind::Action, 0), file(BodyKind::Handler, 0), file(BodyKind::Middleware, 0), file(BodyKind::Theme, 0)], [route_files::ACTIONS, route_files::HANDLER, route_files::MIDDLEWARE, route_files::THEME]);
  assert_eq!([route_files::PAGE_LOADER, route_files::LAYOUT_LOADER], [format!("{}{}", route_files::PAGE, route_files::LOADER_ENDING), format!("{}{}", route_files::LAYOUT, route_files::LOADER_ENDING)]);
  assert_eq!(BodyKind::root_files(), [route_files::MIDDLEWARE, route_files::THEME]);
}

