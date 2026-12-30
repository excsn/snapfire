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
  assert_eq!(out.text("app/tests/math.test.ts"), None, "a vitest test is no body test, which imports only a loader, an action, a handler or middleware");
  (out.text("app/tests/math.spec.ts").map(str::to_owned), report)
}

/// DEFECTS 1.351 and 1.379.
#[test]
fn a_vitest_file_moves_as_a_spec_on_the_spec_module() {
  let test = "import { describe, it, expect, vi, beforeEach } from 'vitest';\nimport { double } from './math.js';\n\ndescribe('double', () => {\n  const seen = vi.fn();\n  beforeEach(() => {\n    vi.clearAllMocks();\n  });\n  it('doubles', () => {\n    seen(double(2));\n    expect(seen).toHaveBeenCalledWith(4);\n  });\n});\n";
  let (text, report) = migrated(test);
  let text = text.expect("the test is in the project");
  assert!(text.starts_with("import { describe, it, expect, vi, beforeEach } from \"@snapfire/fsr/client/testing\";\n"), "{text}");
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
fn a_vitest_file_is_held_to_what_a_spec_has() {
  let lacking = |test: &str| -> String {
    let (text, report) = migrated(test);
    assert_eq!(text, None, "{test}");
    report.removed.iter().find(|r| r.file == "app/tests/math.test.ts").map(|r| r.why.clone()).unwrap_or_else(|| panic!("{:?}", report.removed))
  };
  let head = "import { describe, it, expect, vi } from 'vitest';\nimport { double } from './math.js';\n\n";
  let stubs = format!("{head}it('stubs', () => {{\n  vi.stubGlobal('n', 1);\n  expect(double(1)).toBe(2);\n}});\n");
  assert!(lacking(&stubs).contains("`vi.stubGlobal` (line 5)"), "{}", lacking(&stubs));
  let resolved = format!("{head}it('resolved', () => {{\n  expect(vi.fn()).toHaveResolved();\n}});\n");
  assert!(lacking(&resolved).contains("`expect(…).toHaveResolved` (line 5)"), "{}", lacking(&resolved));
  let node = format!("{head}it('holds bytes', () => {{\n  expect(Buffer.from('a').length).toBe(1);\n}});\n");
  assert!(lacking(&node).contains("Node's `Buffer` (line 5)"), "{}", lacking(&node));
  let env = format!("{head}it('reads the machine', () => {{\n  expect(process.env.HOME).toBeDefined();\n}});\n");
  assert!(lacking(&env).contains("imports `@snapfire/fsr/terminal`, which a spec cannot load"), "{}", lacking(&env));
  let through = format!("{head}import Ui from './ui.js';\n\nit('draws', () => {{\n  expect(Ui).toBeDefined();\n  expect(double(1)).toBe(2);\n}});\n");
  assert!(lacking(&through).contains("imports `app/src/ui.tsx`, which cannot load without `@snapfire/fsr/terminal"), "{}", lacking(&through));
  let kept = format!("{head}it('doubles', async () => {{\n  const seen = vi.spyOn(console, 'log');\n  await expect(Promise.resolve(double(2))).resolves.toBe(4);\n  expect(() => double(1)).not.toThrow(RangeError);\n  expect(new Error('x')).toBeInstanceOf(Error);\n  expect(seen).not.toHaveBeenCalled();\n}});\n");
  let (text, report) = migrated(&kept);
  assert!(text.is_some_and(|text| text.contains("@snapfire/fsr/client/testing")), "{:?}", report.removed);
}

#[test]
fn every_name_the_pass_moves_is_one_the_spec_module_has() {
  let client = concat!(env!("CARGO_MANIFEST_DIR"), "/../client/src");
  let testing = std::fs::read_to_string(format!("{client}/testing.ts")).unwrap();
  for name in snapfire_fsr_migrate::TESTING_NAMES.iter().chain(snapfire_fsr_migrate::LIBRARY_NAMES) {
    let exported = [format!("export const {name}:"), format!("export function {name}("), format!("export async function {name}("), format!("export async function {name}<"), format!(" {name},"), format!(" {name} }}"), format!("{{ {name},")].iter().any(|form| testing.contains(form.as_str()));
    assert!(exported, "`{name}` is not exported by client/src/testing.ts");
  }
  let vi = testing.split_once("export interface Vi {").and_then(|(_, rest)| rest.split_once("\n}")).map(|(body, _)| body).unwrap();
  for member in snapfire_fsr_migrate::VI_MEMBERS {
    assert!(vi.contains(&format!("  {member}:")) || vi.contains(&format!("  {member}(")) || vi.contains(&format!("  {member}<")), "`vi.{member}` is not in the client's `Vi`");
  }
  let expect = std::fs::read_to_string(format!("{client}/expect.ts")).unwrap();
  let matchers = expect.split_once("export interface Matchers<R = void> {").and_then(|(_, rest)| rest.split_once("\n}")).map(|(body, _)| body).unwrap();
  let declared: Vec<&str> = matchers.lines().filter_map(|line| line.strip_prefix("  ")).filter(|line| line.starts_with(|c: char| c.is_ascii_lowercase())).filter_map(|line| line.split(['(', '<']).next()).collect();
  assert_eq!(snapfire_fsr_migrate::MATCHERS, declared.as_slice(), "the matchers the pass allows are the ones client/src/expect.ts declares, in its order");
}

fn next(files: &[(&str, &str)]) -> (Tree, snapfire_fsr_migrate::Report) {
  let mut all = vec![("package.json", r#"{ "dependencies": { "next": "latest" } }"#), ("app/page.tsx", "export default function Page() {\n  return <h1>Hi</h1>;\n}\n")];
  all.extend(files);
  migrate(&tree(&all))
}

#[test]
fn a_jest_test_with_testing_library_is_a_spec_that_awaits_what_it_renders() {
  let test = "/**\n * @jest-environment jsdom\n */\nimport { fireEvent, render, screen } from \"@testing-library/react\";\nimport userEvent from \"@testing-library/user-event\";\nimport \"@testing-library/jest-dom\";\nimport Page from \"../app/page\";\n\ndescribe(\"Page\", () => {\n  it(\"shows\", () => {\n    const { container } = render(<Page />);\n    fireEvent.click(screen.getByRole(\"heading\"));\n    expect(container).toHaveTextContent(\"Hi\");\n  });\n  it(\"types\", async () => {\n    expect(render(<Page />).container).toBeDefined();\n    await userEvent.tab();\n  });\n});\n";
  let (out, report) = next(&[("__tests__/index.test.tsx", test), ("jest.setup.js", "import \"@testing-library/jest-dom\";\n")]);
  let text = out.text("app/tests/index.spec.tsx").unwrap_or_else(|| panic!("{:?}", report.removed));
  assert_eq!(
    text,
    "import { describe, it, expect } from \"@snapfire/fsr/client/testing\";\n/**\n * @jest-environment jsdom\n */\nimport { fireEvent, render, screen } from \"@snapfire/fsr/client/testing\";\nimport { userEvent } from \"@snapfire/fsr/client/testing\";\nimport Page from \"../routes/page\";\n\ndescribe(\"Page\", () => {\n  it(\"shows\", async () => {\n    const { container } = await render(<Page />);\n    await fireEvent.click(screen.getByRole(\"heading\"));\n    expect(container).toHaveTextContent(\"Hi\");\n  });\n  it(\"types\", async () => {\n    expect((await render(<Page />)).container).toBeDefined();\n    await userEvent.tab();\n  });\n});\n"
  );
  assert!(!out.paths().any(|path| path.contains("jest.setup")));
}

#[test]
fn a_test_that_renders_through_a_helper_of_its_own_is_left_out_with_why() {
  let (_, report) = next(&[("__tests__/a.test.tsx", "import { render } from \"@testing-library/react\";\nimport Page from \"../app/page\";\n\nconst draw = () => render(<Page />);\n\nit(\"shows\", () => {\n  draw();\n});\n")]);
  assert!(report.removed.iter().any(|removed| removed.file == "app/tests/a.test.tsx" && removed.why.contains("a function of its own (line 4)")), "{:?}", report.removed);
}

#[test]
fn tests_of_a_runner_fsr_has_none_of_are_left_out_with_why() {
  let (out, report) = next(&[
    ("e2e/app.spec.ts", "import { test, expect } from \"@playwright/test\";\n\ntest(\"a\", async ({ page }) => {\n  await page.goto(\"/\");\n});\n"),
    ("cypress/e2e/app.cy.ts", "describe(\"a\", () => {\n  it(\"b\", () => {\n    cy.visit(\"/\");\n  });\n});\n"),
    ("cypress/support/commands.ts", "Cypress.Commands.add(\"a\", () => {});\n"),
    ("cypress/support/e2e.ts", "import \"./commands\";\n"),
    ("stories/Button.tsx", "export const Button = () => <button>a</button>;\n"),
    ("stories/Button.stories.ts", "import { Button } from \"./Button\";\n\nexport default { component: Button };\n"),
  ]);
  let left: Vec<&str> = out.paths().filter(|path| path.starts_with("app/tests/") || path.contains(".stories.")).collect();
  assert!(left.is_empty(), "{left:?}");
  for named in ["Playwright", "Cypress", "Storybook", "it imports `app/tests/support/commands.ts`"] {
    assert!(report.removed.iter().any(|removed| removed.why.contains(named)), "{named}: {:?}", report.removed);
  }
}
