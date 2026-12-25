//! What a module specifier names and which key of an import map answers it.

/// Whether `specifier` is bare: it names a package or an alias. A relative one starts with `.` and an absolute one with `/`.
pub fn is_bare(specifier: &str) -> bool {
  !specifier.starts_with('.') && !specifier.starts_with('/')
}

/// Whether `specifier` names `module` or a path inside it: `react/jsx-runtime` names `react` and `reactive` does not.
pub fn names_module(specifier: &str, module: &str) -> bool {
  specifier == module || specifier.strip_prefix(module).is_some_and(|rest| rest.starts_with('/'))
}

/// The package a bare specifier names, as npm cuts it: `@scope/name` of `@scope/name/sub` and `name` of `name/sub`.
pub fn package_of(specifier: &str) -> &str {
  let parts = if specifier.starts_with('@') { 2 } else { 1 };
  match specifier.match_indices('/').nth(parts - 1) {
    Some((at, _)) => &specifier[..at],
    None => specifier,
  }
}

/// Whether an import map's `key` stands for every specifier that starts with it, which a key ending in `/` does.
pub fn is_prefix_key(key: &str) -> bool {
  key.ends_with('/')
}

/// The key of an import map that answers `specifier`: the key equal to it, else the longest prefix key it starts with.
pub fn import_key<'k>(keys: impl IntoIterator<Item = &'k str>, specifier: &str) -> Option<&'k str> {
  let mut longest: Option<&'k str> = None;
  for key in keys {
    if key == specifier {
      return Some(key);
    }
    if is_prefix_key(key) && specifier.starts_with(key) && longest.is_none_or(|held| key.len() > held.len()) {
      longest = Some(key);
    }
  }
  longest
}

#[cfg(test)]
mod tests {
  use super::*;

  /// DEFECTS 1.413.
  #[test]
  fn a_specifier_names_a_module_or_a_path_inside_it() {
    assert!(names_module("react", "react") && names_module("react/jsx-runtime", "react") && names_module("@shell/nav/deep/link", "@shell/nav/deep"));
    assert!(!names_module("reactive", "react") && !names_module("react", "react/jsx-runtime") && !names_module("@shell/navigation", "@shell/nav"));
  }

  #[test]
  fn a_bare_specifier_is_cut_to_its_package() {
    for (specifier, package) in [("react", "react"), ("react/jsx-runtime", "react"), ("@scope/name", "@scope/name"), ("@scope/name/sub/file.js", "@scope/name"), ("@scope", "@scope"), ("node:fs/promises", "node:fs")] {
      assert_eq!(package_of(specifier), package);
    }
  }

  /// DEFECTS 1.412.
  #[test]
  fn a_relative_or_an_absolute_specifier_is_not_bare() {
    assert!(is_bare("react") && is_bare("@scope/name") && is_bare("@src/cart"));
    assert!(!is_bare("./cart") && !is_bare("../cart") && !is_bare("/static/js/app.js"));
  }

  /// DEFECTS 1.412.
  #[test]
  fn the_key_equal_to_a_specifier_answers_it_before_the_longest_prefix_key() {
    let keys = ["@acme/", "@acme/ui/", "@acme/ui/button.js", "react"];
    assert_eq!(import_key(keys, "@acme/ui/button.js"), Some("@acme/ui/button.js"));
    assert_eq!(import_key(keys, "@acme/ui/card.js"), Some("@acme/ui/"));
    assert_eq!(import_key(keys, "@acme/forms/input.js"), Some("@acme/"));
    assert_eq!(import_key(keys, "react"), Some("react"));
    assert_eq!(import_key(keys, "react/jsx-runtime"), None, "a key that does not end in a slash answers itself alone");
  }
}
