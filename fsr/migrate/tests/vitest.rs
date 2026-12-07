//! An application's vitest tests on FSR's testing API: the import moved to `@snapfire/fsr/testing` where every name and every `vi` member the file uses is one FSR has, the file left out of the project with why where one is not.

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
const UI: &str = "import React from 'react';\nimport {Text} from 'ink';\nimport { double } from './math.js';\n\nexport default function Ui() {\n  return <Text>{double(2)}</Text>;\n}\n";
const MATH: &str = "export const double = (n: number) => n * 2;\n";

fn migrated(test: &str) -> (Option<String>, snapfire_fsr_migrate::Report) {
  let (out, report) = migrate(&tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/math.ts", MATH), ("src/math.test.ts", test)]));
  (out.text("app/tests/math.test.ts").map(str::to_owned), report)
}

#[test]
fn a_vitest_file_imports_fsrs_testing_api() {
  let test = "import { describe, it, expect, vi, beforeEach } from 'vitest';\nimport { double } from './math.js';\n\ndescribe('double', () => {\n  const seen = vi.fn();\n  beforeEach(() => {\n    vi.clearAllMocks();\n  });\n  it('doubles', () => {\n    seen(double(2));\n    expect(seen).toHaveBeenCalledWith(4);\n  });\n});\n";
  let (text, report) = migrated(test);
  let text = text.expect("the test is in the project");
  assert!(text.starts_with("import { describe, it, expect, vi, beforeEach } from \"@snapfire/fsr/testing\";\n"), "{text}");
  assert!(!text.contains("vitest"), "{text}");
  assert!(report.removed.is_empty(), "{:?}", report.removed);
  assert!(!report.packages.contains_key("vitest"), "{:?}", report.packages);
}

#[test]
fn a_vitest_file_that_uses_what_fsrs_testing_api_lacks_is_left_out_with_why() {
  let mocks = "import { describe, it, expect, vi } from 'vitest';\nimport { double } from './math.js';\n\nvi.mock('./math.js');\n\ndescribe('double', () => {\n  it('is mocked', () => {\n    expect(vi.mocked(double)).toBeDefined();\n  });\n});\n";
  let (text, report) = migrated(mocks);
  assert_eq!(text, None, "the test is not in the project");
  let removed = report.removed.iter().find(|r| r.file == "app/tests/math.test.ts").unwrap_or_else(|| panic!("{:?}", report.removed));
  assert!(removed.why.contains("`vi.mock`") && removed.why.contains("line 4"), "{}", removed.why);
  let types = "import { describe, it, expect, type Mock } from 'vitest';\n\ndescribe('typed', () => {\n  it('holds a mock', () => {\n    const held: Mock | null = null;\n    expect(held).toBeNull();\n  });\n});\n";
  let (text, report) = migrated(types);
  assert_eq!(text, None);
  assert!(report.removed.iter().any(|r| r.why.contains("`Mock`")), "{:?}", report.removed);
}

#[test]
fn a_body_test_is_held_to_what_a_lowered_test_has() {
  let lacking = |test: &str| -> String {
    let (text, report) = migrated(test);
    assert_eq!(text, None, "{test}");
    report.removed.iter().find(|r| r.file == "app/tests/math.test.ts").map(|r| r.why.clone()).unwrap_or_else(|| panic!("{:?}", report.removed))
  };
  let head = "import { describe, it, expect, vi } from 'vitest';\nimport { double } from './math.js';\n\n";
  let spies = format!("{head}it('spies', () => {{\n  const seen = vi.spyOn(console, 'log');\n  expect(double(1)).toBe(2);\n  expect(seen).not.toHaveBeenCalled();\n}});\n");
  assert!(lacking(&spies).contains("`vi.spyOn` (line 5)"), "{}", lacking(&spies));
  let instance = format!("{head}it('is an error', () => {{\n  expect(new Error('x')).toBeInstanceOf(Error);\n}});\n");
  assert!(lacking(&instance).contains("`expect(…).toBeInstanceOf` (line 5)"), "{}", lacking(&instance));
  let class = format!("{head}it('throws', () => {{\n  expect(() => double(1)).not.toThrow(RangeError);\n}});\n");
  assert!(lacking(&class).contains("`toThrow` of something other than a message (line 5)"), "{}", lacking(&class));
  let node = format!("{head}it('holds bytes', () => {{\n  expect(Buffer.from('a').length).toBe(1);\n}});\n");
  assert!(lacking(&node).contains("Node's `Buffer` (line 5)"), "{}", lacking(&node));
  let env = format!("{head}it('reads the machine', () => {{\n  expect(process.env.HOME).toBeDefined();\n}});\n");
  assert!(migrated(&env).0.is_some_and(|text| text.contains("system.env(\"HOME\")")), "what the other passes rewrite is no reason to leave a test out");
  let kept = format!("{head}it('doubles', async () => {{\n  await expect(Promise.resolve(double(2))).resolves.toBe(4);\n  expect(() => double(1)).not.toThrow('no');\n  expect(vi.fn()).not.toHaveBeenCalled();\n}});\n");
  let (text, report) = migrated(&kept);
  assert!(text.is_some_and(|text| text.contains("@snapfire/fsr/testing")), "{:?}", report.removed);
}

#[test]
fn every_name_the_pass_moves_is_one_fsrs_testing_api_has() {
  let generated = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../cli/src/generated.rs")).unwrap();
  let matchers = generated.split_once("interface Matchers<R> {").and_then(|(_, rest)| rest.split_once("\n}")).map(|(body, _)| body).unwrap();
  for matcher in snapfire_fsr_migrate::BODY_MATCHERS {
    assert!(matchers.contains(&format!("  {matcher}(")) || matchers.contains(&format!("  {matcher}<")), "`{matcher}` is not a matcher of a lowered test");
  }
  let vi = generated.split_once("export const vi = {").and_then(|(_, rest)| rest.split_once("};")).map(|(body, _)| body).unwrap();
  for member in snapfire_fsr_migrate::BODY_VI_MEMBERS {
    assert!(vi.contains(&format!(" {member},")) || vi.contains(&format!(" {member}:")), "`vi.{member}` is not in a lowered test's `vi`");
  }
  let testing = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../client/src/testing.ts")).unwrap();
  for name in snapfire_fsr_migrate::TESTING_NAMES {
    let exported = [format!("export const {name}:"), format!("export function {name}("), format!(" {name},"), format!(" {name} }}"), format!("{{ {name},")].iter().any(|form| testing.contains(form.as_str()));
    assert!(exported, "`{name}` is not exported by client/src/testing.ts");
  }
  let vi = testing.split_once("export interface Vi {").and_then(|(_, rest)| rest.split_once("\n}")).map(|(body, _)| body).unwrap();
  for member in snapfire_fsr_migrate::VI_MEMBERS {
    assert!(vi.contains(&format!("  {member}:")) || vi.contains(&format!("  {member}(")) || vi.contains(&format!("  {member}<")), "`vi.{member}` is not in the client's `Vi`");
  }
}
