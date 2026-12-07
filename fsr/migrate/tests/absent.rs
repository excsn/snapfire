//! A package `migrate.toml` marks absent: each `import()` of it becomes the rejection the application's own code handles.

use snapfire_fsr_migrate::{migrate, Tree};

fn tree(files: &[(&str, &str)]) -> Tree {
  let mut t = Tree::new();
  for (p, s) in files {
    t.insert(*p, *s);
  }
  t
}

const PACKAGE: &str = r#"{ "name": "tool", "type": "module", "dependencies": { "ink": "^5", "react": "^18", "node-lief": "^1" } }"#;
const ENTRY: &str = "import React from 'react';\nimport {render} from 'ink';\nimport Ui from './ui.js';\n\nrender(<Ui />);\n";
const UI: &str = "import React from 'react';\nimport {Text} from 'ink';\n\nexport default function Ui() {\n  return <Text>hi</Text>;\n}\n";
const LOADER: &str = "let cached = null;\n\nexport async function load() {\n  try {\n    await import('node-lief');\n    cached = await import('./native');\n    return cached;\n  } catch (err) {\n    return null;\n  }\n}\n";
const NATIVE: &str = "import LIEF from 'node-lief';\n\nexport function parse(path) {\n  return LIEF.parse(path);\n}\n";
const ABSENT: &str = "[map.\"node-lief\"]\nabsent = true\n";
const REJECTION: &str = "Promise.reject(new TypeError(\"Failed to resolve module specifier 'node-lief'\"))";

fn migrated(map: Option<&str>, native: &str) -> (String, Vec<String>) {
  let mut files = vec![("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/loader.ts", LOADER), ("src/native.ts", native)];
  if let Some(map) = map {
    files.push(("migrate.toml", map));
  }
  let (out, report) = migrate(&tree(&files));
  (out.text("app/src/loader.ts").unwrap().to_owned(), report.notes.iter().map(|n| n.to_string()).collect())
}

#[test]
fn an_import_of_a_package_marked_absent_and_of_a_module_that_needs_it_is_a_rejection() {
  let (text, notes) = migrated(Some(ABSENT), NATIVE);
  assert!(text.contains(&format!("    await {REJECTION};\n    cached = await {REJECTION};\n")), "{text}");
  assert!(!text.contains("import("), "{text}");
  assert!(notes.iter().any(|n| n.contains("src/native.ts") && n.contains("`node-lief`") && n.contains("absent")), "{notes:?}");
}

#[test]
fn an_import_of_a_package_the_map_does_not_mark_is_left_as_written() {
  let (text, _) = migrated(None, NATIVE);
  assert!(text.contains("    await import('node-lief');\n    cached = await import('./native');\n"), "{text}");
}

#[test]
fn a_module_that_imports_only_types_from_an_absent_package_still_loads() {
  let native = "import type { Binary } from 'node-lief';\n\nexport function name(binary: Binary) {\n  return binary.name;\n}\n";
  let (text, _) = migrated(Some(ABSENT), native);
  assert!(text.contains(&format!("    await {REJECTION};\n    cached = await import('./native');\n")), "{text}");
}

#[test]
fn absent_goes_on_a_module_and_with_nothing_else_but_a_note() {
  let (text, notes) = migrated(Some("[map.\"node-lief\"]\nabsent = true\ndrop = true\n"), NATIVE);
  assert!(text.contains("await import('node-lief')"), "{text}");
  assert!(notes.iter().any(|n| n.contains("`node-lief`") && n.contains("`absent`")), "{notes:?}");
  let (text, notes) = migrated(Some("[map.\"node-lief#parse\"]\nabsent = true\n"), NATIVE);
  assert!(text.contains("await import('node-lief')"), "{text}");
  assert!(notes.iter().any(|n| n.contains("`node-lief#parse`") && n.contains("a module")), "{notes:?}");
}

#[test]
fn a_package_marked_absent_is_not_among_the_packages_to_add() {
  let files = [("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/loader.ts", LOADER), ("src/native.ts", NATIVE)];
  let (_, report) = migrate(&tree(&files));
  assert!(report.packages.contains_key("node-lief"), "{:?}", report.packages);
  let mut files = files.to_vec();
  files.push(("migrate.toml", ABSENT));
  let (_, report) = migrate(&tree(&files));
  assert!(!report.packages.contains_key("node-lief"), "{:?}", report.packages);
}
