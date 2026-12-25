//! What the generated testing module declares is what `fsr test` takes: each body test here is type-checked by the real checker and run. When no checker is built, each test says so on the terminal and passes.

use std::path::{Path, PathBuf};

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::test::Summary;
use snapfire_fsr_cli::typecheck::Typecheck;
use snapfire_fsr_cli::{check, test, Options};
use snapfire_fsr_test_internal::Scratch;

const LOADER: &str = "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load(_ctx: Ctx<\"/\">) {\n  return { greeting: \"x\", open: 2 };\n}\n";

fn checker(test: &str) -> Option<PathBuf> {
  let checker = snapfire_fsr_test_internal::snapfiretc();
  match checker.is_file() {
    true => Some(checker),
    false => {
      snapfire_fsr_test_internal::skipped(test, &format!("no checker at {}", checker.display()));
      None
    }
  }
}

/// What the checker says of a new application whose one body test is `source` and what running that test answers.
fn judged(tag: &str, source: &str, checker: &Path) -> (Vec<String>, Summary) {
  let root = Scratch::new(tag);
  create(root.path(), NewOptions::default().fetch(false)).unwrap();
  root.write(Path::new("app/routes/page.loader.ts"), LOADER);
  root.write(Path::new("app/tests/page.test.ts"), source);
  let app = root.join(Path::new("app"));
  let typecheck = Typecheck::beside(&app).checker(Some(checker.to_path_buf()));
  let (_, checked) = check(&app, &Options::beside(&app), &typecheck, |_| {}).unwrap_or_else(|e| panic!("{e}"));
  let errors = checked.expect("the checker ran").diagnostics.iter().map(|d| d.to_string()).collect();
  let summary = test::run(&app, &Options::beside(&app), &Typecheck::default(), None).unwrap_or_else(|e| panic!("{e}"));
  (errors, summary)
}

/// DEFECTS 1.341.
#[test]
fn every_modifier_a_test_and_a_describe_take_and_mock_restore_are_declared() {
  let Some(checker) = checker("every_modifier_a_test_and_a_describe_take_and_mock_restore_are_declared") else { return };
  let source = "import { load } from \"@routes/page.loader\";\nimport { ctx, describe, expect, fn, test } from \"@snapfire/fsr/testing\";\n\nconst list = fn(() => [1]);\n\ndescribe.concurrent(\"side by side\", () => {\n  test.sequential(\"one after another\", async () => {\n    const data = await load(ctx({}));\n    expect(data.open).toEqual(2);\n    list.mockRestore();\n  });\n});\n\ndescribe.sequential(\"in turn\", () => {\n  test.concurrent(\"at once\", async () => {\n    const data = await load(ctx({}));\n    expect(data.open).toEqual(2);\n  });\n  test.concurrent.skip(\"left out\", async () => {\n    const data = await load(ctx({}));\n    expect(data.open).toEqual(3);\n  });\n});\n";
  let (errors, summary) = judged("testing-declared-modifiers", source, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  assert_eq!((summary.passed, summary.failed, summary.skipped), (2, 0, 1), "{summary}");
}
