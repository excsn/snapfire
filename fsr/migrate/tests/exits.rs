//! `process.exit(code)` in a component written as Ink's `useApp().exit(code)`, which the terminal runs.

use snapfire_fsr_migrate::{migrate, Tree};

fn tree(files: &[(&str, &str)]) -> Tree {
  let mut t = Tree::new();
  for (p, s) in files {
    t.insert(*p, *s);
  }
  t
}

const PACKAGE: &str = r#"{ "name": "tool", "type": "module", "dependencies": { "ink": "^5", "react": "^18" } }"#;
const ENTRY: &str = "import React from 'react';\nimport {render} from 'ink';\nimport Ui from './ui.js';\n\nrender(<Ui />);\n";

fn migrated(ui: &str) -> (String, Vec<String>) {
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", ui)]);
  let (out, report) = migrate(&t);
  (out.text("app/src/ui.tsx").unwrap().to_owned(), report.notes.iter().map(|n| n.to_string()).collect())
}

#[test]
fn a_component_that_exits_the_process_asks_the_app_to_exit() {
  let ui = "import React from 'react';\nimport {Text, useInput} from 'ink';\n\nexport default function Ui() {\n  const close = () => {\n    process.exit(2);\n  };\n  useInput((input, key) => {\n    if (key.ctrl && input === 'c') {\n      process.exit(0);\n    }\n    if (input === 'q') close();\n  });\n  return <Text>hi</Text>;\n}\n";
  let (text, notes) = migrated(ui);
  assert!(text.contains("export default function Ui() {\n  const { exit } = useApp();\n  const close = () => {\n    exit(2);\n  };\n"), "{text}");
  assert!(text.contains("    if (key.ctrl && input === 'c') {\n      exit(0);\n    }\n"), "{text}");
  assert!(text.lines().any(|line| line.starts_with("import ") && line.contains("useApp") && line.contains("\"@snapfire/fsr/terminal/ink\"")), "{text}");
  assert!(!text.contains("process"), "{text}");
  assert!(!notes.iter().any(|n| n.contains("process.exit")), "{notes:?}");
}

#[test]
fn a_component_that_already_has_the_apps_exit_uses_it() {
  let ui = "import React from 'react';\nimport {Text, useApp, useInput} from 'ink';\n\nexport default function Ui() {\n  const {exit: leave} = useApp();\n  useInput((input) => {\n    if (input === 'q') leave();\n    if (input === 'x') process.exit(1);\n  });\n  return <Text>hi</Text>;\n}\n";
  let (text, _) = migrated(ui);
  assert!(text.contains("    if (input === 'x') leave(1);\n"), "{text}");
  assert_eq!(text.matches("useApp()").count(), 1, "{text}");
}

#[test]
fn a_component_with_an_exit_of_its_own_takes_the_apps_under_another_name() {
  let ui = "import React from 'react';\nimport {Text, useInput} from 'ink';\n\nexport const Ui = () => {\n  const exit = 'q';\n  useInput((input) => {\n    if (input === exit) process.exit(0);\n  });\n  return <Text>hi</Text>;\n};\n\nexport default Ui;\n";
  let (text, _) = migrated(ui);
  assert!(text.contains("export const Ui = () => {\n  const { exit: exitApp } = useApp();\n  const exit = 'q';\n"), "{text}");
  assert!(text.contains("    if (input === exit) exitApp(0);\n"), "{text}");
}

#[test]
fn an_exit_outside_any_component_is_left_and_noted() {
  let ui = "import React from 'react';\nimport {Text} from 'ink';\n\nconst quit = () => {\n  process.exit(3);\n};\n\nexport default function Ui() {\n  return <Text onClick={quit}>hi</Text>;\n}\n";
  let (text, notes) = migrated(ui);
  assert!(text.contains("const quit = () => {\n  process.exit(3);\n};\n"), "{text}");
  assert!(notes.iter().any(|n| n.contains("process.exit") && n.contains("useApp")), "{notes:?}");
}
