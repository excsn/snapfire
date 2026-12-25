//! Each kind of body lowers with the context, the one extra value and the calls its row in the table of kinds gives it.

use std::path::Path;

use snapfire_fsr_core::context::{BodyKind, ContextField};
use snapfire_fsr_lower::component::ComponentSet;
use snapfire_fsr_lower::testing::lower_tests;
use snapfire_fsr_lower::{lower_actions, lower_defaults_with, lower_handlers, lower_loader, lower_meta_with, lower_middleware, lower_paths_with, lower_store_with, lower_theme, SessionDefaults};

const LOADER: &str = "routes/page.loader.ts";
const HOST: &str = "import { action, redirect } from \"@snapfire/fsr/host\";\n";

/// Lowers a body of `kind` whose parameter is `param` and whose statements are `body`. The error is the message the lowerer gave.
fn lower(kind: BodyKind, param: &str, body: &str) -> Result<(), String> {
  let defaults = SessionDefaults::new();
  let function = |name: &str| format!("{HOST}export async function {name}({param}) {{\n{body}\n}}\n");
  let beside_a_loader = |name: &str| format!("{}export async function load() {{\n  return {{ name: \"x\" }};\n}}\n", function(name));
  let done = match kind {
    BodyKind::Loader => lower_loader(LOADER, &function("load")).map(drop),
    BodyKind::Meta => lower_meta_with(LOADER, &beside_a_loader("meta"), &defaults).map(drop),
    BodyKind::Store => lower_store_with(LOADER, &beside_a_loader("store"), &defaults).map(drop),
    BodyKind::Defaults => lower_defaults_with(LOADER, &beside_a_loader("defaults"), &defaults).map(drop),
    BodyKind::Paths => lower_paths_with(LOADER, &beside_a_loader("paths"), &defaults).map(drop),
    BodyKind::Action => lower_actions("routes/actions.ts", &format!("{HOST}export const save = action(async ({param}) => {{\n{body}\n}});\n")).map(drop),
    BodyKind::Handler => lower_handlers("routes/route.ts", &function("POST")).map(drop),
    BodyKind::Middleware => lower_middleware("middleware.ts", &function("middleware")).map(drop),
    BodyKind::Theme => lower_theme("theme.ts", &function("theme")).map(drop),
    BodyKind::Images => ComponentSet::new(Path::new("")).provide("routes/opengraph-image.tsx", function("images")).lower_images("routes/opengraph-image.tsx").map(drop),
  };
  done.map_err(|e| e.to_string())
}

fn refused(result: &Result<(), String>, message: &str) -> bool {
  matches!(result, Err(e) if e.contains(message))
}

#[test]
fn a_kind_reads_the_context_fields_its_row_has_and_no_others() {
  for kind in BodyKind::ALL {
    for field in ContextField::ALL {
      let name = field.name();
      let result = lower(*kind, &format!("{{ {name} }}"), "  return {};");
      let message = format!("`{name}` is not a field of the context of {}", kind.label());
      assert_eq!(refused(&result, &message), !kind.has(*field), "{name} in {}: {result:?}", kind.label());
    }
  }
}

#[test]
fn a_kind_reads_the_extra_value_its_row_names_and_no_other_kinds() {
  let mut names: Vec<&str> = BodyKind::ALL.iter().filter_map(|kind| kind.extra()).map(|extra| extra.name).collect();
  names.push("next");
  names.sort_unstable();
  names.dedup();
  for kind in BodyKind::ALL {
    for name in &names {
      let given = kind.extra().is_some_and(|extra| extra.name == *name) || (*name == "next" && kind.next());
      let result = lower(*kind, &format!("{{ {name} }}"), "  return {};");
      assert_eq!(refused(&result, &format!("`{name}` is not a field of the context")), !given, "{name} in {}: {result:?}", kind.label());
    }
  }
}

#[test]
fn session_extend_lowers_in_the_kinds_whose_row_allows_it() {
  for kind in BodyKind::ALL {
    let result = lower(*kind, "{ session }", "  session.extend(60);\n  return {};");
    assert_eq!(refused(&result, "`session.extend` outside"), !kind.extends(), "{}: {result:?}", kind.label());
  }
}

#[test]
fn redirect_lowers_in_the_kinds_whose_row_allows_it() {
  for kind in BodyKind::ALL {
    let result = lower(*kind, "{ session }", "  redirect(\"/elsewhere\");\n  return {};");
    assert_eq!(refused(&result, "`redirect` outside"), !kind.redirects(), "{}: {result:?}", kind.label());
  }
}

#[test]
fn a_tests_context_takes_the_keys_the_tables_say_a_test_may_set_and_no_others() {
  let lowers = |key: &str| {
    let source = format!("import {{ load }} from \"./page.loader\";\nimport {{ ctx, test }} from \"@snapfire/fsr/testing\";\ntest(\"t\", async () => {{\n  const c = ctx({{ {key}: {{}} }});\n  await load(c);\n}});\n");
    lower_tests("routes/page.test.ts", &source).map(drop).map_err(|e| e.to_string())
  };
  for field in ContextField::ALL {
    let result = lowers(field.name());
    assert_eq!(refused(&result, "is not a part of a mocked context"), !field.mocked(), "{}: {result:?}", field.name());
  }
  for extra in BodyKind::mocked() {
    let result = lowers(extra.name);
    assert!(!refused(&result, "is not a part of a mocked context"), "{}: {result:?}", extra.name);
  }
  assert!(refused(&lowers("data"), "is not a part of a mocked context"));
}

#[test]
fn a_member_of_a_context_that_a_body_only_calls_is_refused_as_a_value() {
  let read = |member: &str| {
    let source = format!("import {{ load }} from \"./page.loader\";\nimport {{ ctx, expect, test }} from \"@snapfire/fsr/testing\";\ntest(\"t\", async () => {{\n  const c = ctx({{}});\n  await load(c);\n  expect(c.{member}).toEqual(1);\n}});\n");
    lower_tests("routes/page.test.ts", &source).map(drop).map_err(|e| e.to_string())
  };
  for member in ["services", "native", "next"] {
    let result = read(member);
    assert!(refused(&result, &format!("`c.{member}` as a value")), "{member}: {result:?}");
  }
  for member in ["locale", "trace.next", "session.cart"] {
    let result = read(member);
    assert!(result.is_ok(), "{member}: {result:?}");
  }
}
