//! `migration_results.md`: what a migration left for a person, what it removed and what to run next, written into the new project.

use snapfire_fsr_migrate::{migrate, Tree, RESULTS_FILE};

fn tree(files: &[(&str, &str)]) -> Tree {
  let mut t = Tree::new();
  for (p, s) in files {
    t.insert(*p, *s);
  }
  t
}

const PACKAGE: &str = r#"{ "name": "tool", "type": "module", "dependencies": { "ink": "^5", "react": "^18", "left-pad": "^1" } }"#;
const ENTRY: &str = "import React from 'react';\nimport {render} from 'ink';\nimport Ui from './ui.js';\n\nrender(<Ui />);\n";
const UI: &str = "import React from 'react';\nimport {Text} from 'ink';\nimport pad from 'left-pad';\nimport fs from 'node:fs';\n\nexport default function Ui() {\n  fs.watch('.', () => {});\n  return <Text>{pad('hi', 4)}</Text>;\n}\n";

#[test]
fn the_results_name_each_note_by_file_and_line_and_what_to_run_next() {
  let (out, report) = migrate(&tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI)]));
  assert_eq!(RESULTS_FILE, "migration_results.md");
  assert!(out.text(RESULTS_FILE).is_none(), "the results are the command's to write, beside the project");
  let results = report.results("my-tool/app");
  assert!(results.starts_with("# Migration results\n\nMigrated from Ink by `fsr migrate`."), "{results}");
  assert!(results.contains("## Left for a person\n"), "{results}");
  assert!(results.contains("### `app/src/ui.tsx`\n\n- Line 7: `fs.watch('.', () => {})`: FSR has no member for this use of a Node module"), "{results}");
  assert!(results.contains("## Next\n\n- `fsr add my-tool/app left-pad@^1`\n- `fsr check my-tool/app`\n"), "{results}");
  assert!(!results.contains("## Removed"), "nothing was removed: {results}");
}
