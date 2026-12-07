//! A script only a left-out file imported is left out with it. One nothing imported in the application as it came stays.

use snapfire_fsr_migrate::{migrate, Tree};

fn tree(files: &[(&str, &str)]) -> Tree {
  let mut t = Tree::new();
  for (p, s) in files {
    t.insert(*p, *s);
  }
  t
}

const PACKAGE: &str = r#"{ "name": "tool", "type": "module", "dependencies": { "ink": "^5", "react": "^18" }, "devDependencies": { "vitest": "^3" } }"#;
const ENTRY: &str = "import React from 'react';\nimport {render} from 'ink';\nimport Ui from './ui.js';\n\nrender(<Ui />);\n";
const UI: &str = "import React from 'react';\nimport {Text} from 'ink';\nimport { double } from './math.js';\n\nexport default function Ui() {\n  const load = () => import('./later.js');\n  return <Text>{double(2)}{String(load)}</Text>;\n}\n";

#[test]
fn a_script_only_a_left_out_test_imported_goes_with_it() {
  let files = [
    ("package.json", PACKAGE),
    ("src/cli.tsx", ENTRY),
    ("src/ui.tsx", UI),
    ("src/math.ts", "import { unit } from './deep/unit.js';\nexport const double = (n: number) => n * 2 * unit;\n"),
    ("src/deep/unit.ts", "export const unit = 1;\n"),
    ("src/later.ts", "export const later = true;\n"),
    ("src/orphan.ts", "import { lonely } from './lonely.js';\nexport const orphan = lonely;\n"),
    ("src/lonely.ts", "export const lonely = 1;\n"),
    ("src/checked.ts", "export const checked = 3;\n"),
    ("src/checked.test.ts", "import { it, expect } from 'vitest';\nimport { checked } from './checked.js';\n\nit('holds', () => {\n  expect(checked).toBe(3);\n});\n"),
    ("src/mocked.ts", "import { shared } from './shared.js';\nexport const mocked = 4 + shared;\n"),
    ("src/shared.ts", "export const shared = 0;\n"),
    ("src/library.ts", "export { shared } from './shared.js';\n"),
    ("src/mocked.test.ts", "import { it, expect, vi } from 'vitest';\nimport { mocked } from './mocked.js';\n\nvi.mock('./mocked.js');\n\nit('holds', () => {\n  expect(mocked).toBe(4);\n});\n"),
  ];
  let (out, report) = migrate(&tree(&files));
  for kept in ["app/src/ui.tsx", "app/src/math.ts", "app/src/deep/unit.ts", "app/src/later.ts", "app/src/checked.ts", "app/tests/checked.test.ts"] {
    assert!(out.text(kept).is_some(), "{kept} is reached: {:?}", report.removed);
  }
  for kept in ["app/src/orphan.ts", "app/src/lonely.ts"] {
    assert!(out.text(kept).is_some(), "{kept} was not reached in the application as it came, so it is not the migration's to leave out: {:?}", report.removed);
  }
  assert!(out.text("app/src/shared.ts").is_some(), "a file that stays still imports it: {:?}", report.removed);
  assert_eq!(out.text("app/src/mocked.ts"), None, "{:?}", report.removed);
  let removed = report.removed.iter().find(|r| r.file == "app/src/mocked.ts").unwrap_or_else(|| panic!("{:?}", report.removed));
  assert!(removed.why.contains("only what was left out imported it"), "{}", removed.why);
}
