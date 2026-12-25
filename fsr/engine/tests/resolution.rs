//! A bare specifier resolves through the import map as a browser resolves it: an exact key first, else the longest key ending in `/` that starts it.

use std::collections::HashMap;
use std::path::PathBuf;

use snapfire_fsr_engine::Resolution;

#[test]
fn a_prefix_key_resolves_what_follows_it_and_an_exact_key_wins() {
  let map: HashMap<String, String> = [
    ("@snapfire/fsr/client", "/static/js/fsr/index.js"),
    ("@snapfire/fsr/client/", "/static/js/fsr/"),
    ("@snapfire/fsr/client/react", "/static/js/fsr/react-override.js"),
    ("lib/", "/static/js/lib/"),
    ("lib/deep/", "/static/js/deep/"),
  ]
  .into_iter()
  .map(|(k, v)| (k.to_owned(), v.to_owned()))
  .collect();
  let resolution = Resolution::new(map, vec![("/static/js".to_owned(), PathBuf::from("/root"))], HashMap::new());
  assert_eq!(resolution.resolve("@snapfire/fsr/client"), Some(PathBuf::from("/root/fsr/index.js")));
  assert_eq!(resolution.resolve("@snapfire/fsr/client/intl.js"), Some(PathBuf::from("/root/fsr/intl.js")));
  assert_eq!(resolution.resolve("@snapfire/fsr/client/react"), Some(PathBuf::from("/root/fsr/react-override.js")));
  assert_eq!(resolution.resolve("lib/deep/x.js"), Some(PathBuf::from("/root/deep/x.js")), "the longest prefix");
  assert_eq!(resolution.resolve("lib/x.js"), Some(PathBuf::from("/root/lib/x.js")));
  assert_eq!(resolution.resolve("other"), None);
}

proptest::proptest! {
  /// DEFECTS 1.412.
  #[test]
  fn the_key_that_answers_is_the_one_the_core_names(keys in proptest::collection::btree_set("(a|b|@s)(/(a|b)){0,2}/?", 0..6), specifier in "(a|b|@s)(/(a|b|c)){0,3}") {
    let map: HashMap<String, String> = keys.iter().map(|key| (key.clone(), format!("/served/{key}"))).collect();
    let resolution = Resolution::new(map, vec![("/served".to_owned(), PathBuf::from("/root"))], HashMap::new());
    let expected = snapfire_fsr_core::specifier::import_key(keys.iter().map(String::as_str), &specifier).map(|key| PathBuf::from(format!("/root/{key}{}", &specifier[key.len()..])));
    proptest::prop_assert_eq!(resolution.resolve(&specifier), expected);
  }
}

/// DEFECTS 1.388.
#[test]
fn the_prelude_reads_every_name_the_engine_gives_and_defines_every_name_it_calls() {
  let prelude = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/prelude.js")).unwrap();
  for name in snapfire_fsr_engine::bridge::GIVEN {
    assert!(prelude.contains(name), "prelude.js reads no `{name}`, which the engine registers");
  }
  for name in snapfire_fsr_engine::bridge::FROM_PRELUDE {
    assert!(prelude.contains(&format!("globalThis.{name} = ")), "prelude.js defines no `{name}`, which the engine calls");
  }
}

/// DEFECTS 1.417.
#[test]
fn a_scope_answers_a_specifier_for_the_modules_under_it_alone() {
  let imports: HashMap<String, String> = [("shared", "/static/js/vendor/shared@2/index.js")].into_iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
  let scoped: HashMap<String, String> = [("shared", "/static/js/vendor/shared@1/index.js"), ("only-here", "/static/js/vendor/only/index.js")].into_iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
  let resolution = Resolution::new(imports, vec![("/static/js".to_owned(), PathBuf::from("/root"))], HashMap::new()).scopes(vec![("/static/js/vendor/legacy/".to_owned(), scoped)]);
  let inside = PathBuf::from("/root/vendor/legacy/widget.js");
  let outside = PathBuf::from("/root/src/main.js");
  assert_eq!(resolution.resolve_from("shared", &inside), Some(PathBuf::from("/root/vendor/shared@1/index.js")), "a module under the scope reads the scope's entry");
  assert_eq!(resolution.resolve_from("shared", &outside), Some(PathBuf::from("/root/vendor/shared@2/index.js")), "a module outside it reads the map's own");
  assert_eq!(resolution.resolve_from("only-here", &inside), Some(PathBuf::from("/root/vendor/only/index.js")));
  assert_eq!(resolution.resolve_from("only-here", &outside), None);
  assert_eq!(resolution.resolve("shared"), Some(PathBuf::from("/root/vendor/shared@2/index.js")), "with no importer the map's own entry answers");
}
