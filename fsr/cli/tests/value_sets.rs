//! The sets of values a timing takes, compared across every place one is written: the Rust lists the build checks against and each TypeScript type.

use std::path::Path;

fn read(relative: &str) -> String {
  let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(relative);
  std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The string literals of the union that follows `before` in `source`, up to the end of the union.
fn union_after(source: &str, before: &str) -> Vec<String> {
  let rest = source.split_once(before).unwrap_or_else(|| panic!("`{before}` is not in the source")).1;
  let end = rest.find([';', ')', '}', ',']).unwrap_or(rest.len());
  rest[..end].split('|').map(|part| part.trim().trim_matches('"').to_owned()).collect()
}

/// DEFECTS 1.401.
#[test]
fn a_mount_timing_is_the_same_three_values_everywhere() {
  let listed: Vec<String> = snapfire_fsr_lower::MOUNT_TIMINGS.iter().map(|timing| (*timing).to_owned()).collect();
  assert_eq!(union_after(&read("client/src/boot.ts"), "export type MountTiming = "), listed);
  assert_eq!(union_after(&read("cli/embedded/authoring/template.d.ts"), "export type MountTiming = "), listed);
  assert_eq!(union_after(&read("client/src/jsx-runtime.ts"), "export function Mount({ when }: { module: string; props?: Record<string, unknown>; when?: "), listed);
}

/// DEFECTS 1.401.
#[test]
fn a_prefetch_timing_is_the_same_three_values_in_the_dialect_and_the_client() {
  let dialect = union_after(&read("cli/embedded/authoring/template.d.ts"), "export type PrefetchTiming = ");
  assert_eq!(dialect, ["hover", "viewport", "none"]);
  assert_eq!(union_after(&read("client/src/navigator.ts"), "export type PrefetchTiming = "), dialect);
}

/// DEFECTS 1.401.
#[test]
fn a_script_timing_is_the_same_three_values_everywhere() {
  let listed: Vec<String> = snapfire_fsr_runtime::meta::SCRIPT_WHEN.iter().map(|timing| (*timing).to_owned()).collect();
  assert_eq!(union_after(&read("client/src/script.ts"), "export type ScriptTiming = "), listed);
  assert_eq!(union_after(&read("cli/src/generated.rs"), "export function scriptTag(src: string, when?: "), listed);
}

/// Each union that follows `before` in `source`.
fn unions_after(source: &str, before: &str) -> Vec<Vec<String>> {
  source.match_indices(before).map(|(at, _)| union_after(&source[at..], before)).collect()
}

/// DEFECTS 1.401.
#[test]
fn an_island_mode_is_the_same_two_values_everywhere() {
  let listed: Vec<String> = snapfire_fsr_runtime::islands::MODES.iter().map(|mode| (*mode).to_owned()).collect();
  for file in ["cli/embedded/authoring/template.d.ts", "client/src/react.ts"] {
    let written = unions_after(&read(file), " mode?: ");
    assert_eq!(written.len(), 2, "{file} types an island's mode on `IslandProps` and on `island`");
    for union in written {
      assert_eq!(union, listed, "{file}");
    }
  }
}

/// DEFECTS 1.384.
#[test]
fn a_specs_mock_is_the_one_the_table_writes_and_its_ctx_sends_every_field() {
  use snapfire_fsr_core::testing::{mock_fields, mock_interface, Dialect, MockField};
  let fsr = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
  let stale = snapfire_fsr_test_internal::stale_lists(&fsr, &[("client/src/testing.ts", "spec-mock", format!("\n{}// ", mock_interface(Dialect::Spec)))]);
  assert!(stale.is_empty(), "written from the table with FSR_WRITE_REFERENCE=1: {stale:?}");
  let testing = read("client/src/testing.ts");
  for field in mock_fields(Dialect::Spec) {
    assert!(testing.contains(&format!("mock.{}", field.name())), "`ctx` reads no `mock.{}`", field.name());
  }
  for field in MockField::ALL.iter().filter(|field| field.ty(Dialect::Spec).is_none()) {
    assert!(!testing.contains(&format!("mock.{}", field.name())), "`ctx` reads `mock.{}`, which a spec's mock does not have", field.name());
  }
}

/// DEFECTS 1.383.
#[test]
fn a_specs_modifiers_are_the_ones_the_table_writes() {
  use snapfire_fsr_core::testing::{modified_type, modifier_list};
  let fsr = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
  let stale = snapfire_fsr_test_internal::stale_lists(&fsr, &[("client/src/testing.ts", "spec-modified", format!("\n{}{}// ", modified_type(), modifier_list()))]);
  assert!(stale.is_empty(), "written from the table with FSR_WRITE_REFERENCE=1: {stale:?}");
}


/// DEFECTS 1.388.
#[test]
fn the_testing_module_defines_every_name_the_engine_calls_it_by() {
  let testing = read("client/src/testing.ts");
  let assigned = testing.split_once("Object.assign(globalThis, {").map(|(_, rest)| rest.split_once("\n});").map_or(rest, |(body, _)| body)).expect("the testing module assigns its globals in one place");
  let defined: Vec<&str> = assigned.lines().filter_map(|line| line.strip_prefix("  __sf_")).filter_map(|rest| rest.split(':').next()).collect();
  let mut expected: Vec<&str> = snapfire_fsr_engine::bridge::FROM_TESTING.iter().filter_map(|name| name.strip_prefix("__sf_")).collect();
  let mut found = defined.clone();
  expected.sort_unstable();
  found.sort_unstable();
  assert_eq!(found, expected, "the globals the testing module assigns are the ones the engine and the runner call");
}
