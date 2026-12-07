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
  assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn a_module_that_cannot_load_without_an_absent_package_is_left_out_and_its_types_are_any() {
  let native = "import LIEF from 'node-lief';

export interface Binary {
  name: string;
}

export function parse(path: string): Binary {
  return LIEF.parse(path);
}
";
  let user = "import type { Binary, parse as Parse } from './native';

export const held: { binary: Binary | null; parse: typeof Parse | null } = { binary: null, parse: null };
";
  let through = "import { parse } from './native';

export const first = (path: string) => parse(path);
";
  let files = [("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/loader.ts", LOADER), ("src/native.ts", native), ("src/user.ts", user), ("src/through.ts", through), ("migrate.toml", ABSENT)];
  let (out, report) = migrate(&tree(&files));
  assert_eq!(out.text("app/src/native.ts"), None, "nothing could load it");
  assert_eq!(out.text("app/src/through.ts"), None, "nor a module that imports it for a value");
  let why = |file: &str| report.removed.iter().find(|r| r.file == file).map(|r| r.why.clone()).unwrap_or_else(|| panic!("{file}: {:?}", report.removed));
  assert!(why("app/src/native.ts").contains("imports `node-lief`, which the map marks absent"), "{}", why("app/src/native.ts"));
  assert!(why("app/src/through.ts").contains("imports `app/src/native.ts`") && why("app/src/through.ts").contains("`node-lief`"), "{}", why("app/src/through.ts"));
  assert_eq!(out.text("app/src/user.ts").unwrap(), "type Binary = any;
declare const Parse: any;

export const held: { binary: Binary | null; parse: typeof Parse | null } = { binary: null, parse: null };
");
  assert!(report.notes.iter().any(|n| n.file.ends_with("src/user.ts") && n.message.contains("`Binary`") && n.message.contains("`any`")), "{:?}", report.notes);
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
