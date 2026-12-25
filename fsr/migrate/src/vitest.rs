//! An application's vitest tests on FSR's testing API. A vitest test is a spec in FSR: it runs as JavaScript and imports what it tests, where a body test is lowered and imports only a loader, an action, a handler or middleware. A file whose every name from `vitest`, every `vi` member and every matcher is one a spec has imports them from `@snapfire/fsr/client/testing` and takes a spec's name. A file that uses one a spec lacks could not run, so it is left out of the project and the results say why.

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Expression, ImportDeclarationSpecifier, ModuleExportName, Statement};
use oxc_ast_visit::{walk, Visit};

use crate::edit::Edits;
use crate::syntax::{import_specifiers, is_script, lossy, parse, Parsed};
use crate::{Report, Tree};

/// Where a spec imports FSR's testing API from.
const TESTING: &str = "@snapfire/fsr/client/testing";

/// The names vitest exports that a spec's testing API has under the same name with the same meaning.
pub const TESTING_NAMES: &[&str] = &["describe", "it", "test", "expect", "vi", "beforeEach", "afterEach", "beforeAll", "afterAll"];

/// The members of vitest's `vi` that a spec's `vi` has.
pub const VI_MEMBERS: &[&str] = &["fn", "spyOn", "isMockFunction", "mocked", "clearAllMocks", "resetAllMocks", "restoreAllMocks", "useFakeTimers", "useRealTimers", "isFakeTimers", "advanceTimersByTime", "advanceTimersByTimeAsync", "waitFor"];

/// The matchers `expect` has in a spec, in the order `Matchers` in the client's `expect.ts` declares them.
pub const MATCHERS: &[&str] = &[
  "toBe", "toEqual", "toStrictEqual", "toBeTruthy", "toBeFalsy", "toBeNull", "toBeUndefined", "toBeDefined", "toBeNaN", "toBeGreaterThan", "toBeGreaterThanOrEqual", "toBeLessThan", "toBeLessThanOrEqual", "toBeCloseTo", "toContain",
  "toContainEqual", "toHaveLength", "toHaveProperty", "toMatch", "toMatchObject", "toThrow", "toThrowError", "toBeInstanceOf", "toBeTypeOf", "toSatisfy", "toBeOneOf", "toHaveBeenCalled", "toHaveBeenCalledOnce", "toHaveBeenCalledTimes",
  "toHaveBeenCalledWith", "toHaveBeenCalledExactlyOnceWith", "toHaveBeenLastCalledWith", "toHaveBeenNthCalledWith", "toHaveReturned", "toHaveReturnedTimes", "toHaveReturnedWith", "toHaveLastReturnedWith", "toHaveNthReturnedWith",
  "toBeCalled", "toBeCalledTimes", "toBeCalledWith", "lastCalledWith", "nthCalledWith", "toReturn", "toReturnTimes", "toReturnWith", "lastReturnedWith", "nthReturnedWith", "toBeInTheDocument", "toHaveTextContent", "toHaveAttribute",
  "toHaveClass", "toBeVisible", "toBeDisabled", "toBeEnabled", "toBeRequired", "toBeInvalid", "toBeValid", "toBeChecked", "toBePartiallyChecked", "toHaveValue", "toHaveDisplayValue", "toHaveFocus", "toBeEmptyDOMElement",
  "toContainElement", "toContainHTML", "toHaveStyle", "toHaveFormValues", "toHaveAccessibleName", "toHaveAccessibleDescription", "toHaveRole", "toMatchSnapshot", "toMatchInlineSnapshot", "toThrowErrorMatchingSnapshot",
  "toThrowErrorMatchingInlineSnapshot",
];

const LACKED: &str = "which FSR's testing API does not have";

/// Node's globals a script reads with no import, which FSR has no declaration for.
const NODE_GLOBALS: &[&str] = &["process", "Buffer", "__dirname", "__filename", "require"];

/// The name a vitest test has as a spec: `x.test.ts` is `x.spec.ts` and `x.test.tsx` is `x.spec.tsx`. Any other name is kept.
fn spec_path(path: &str) -> String {
  [(".test.tsx", ".spec.tsx"), (".test.ts", ".spec.ts")].iter().find_map(|(test, spec)| path.strip_suffix(test).map(|stem| format!("{stem}{spec}"))).unwrap_or_else(|| path.to_owned())
}

/// Moves each vitest test of `tree` onto a spec's testing API under a spec's name. A test that uses what a spec lacks is left out and `report` says why. Answers each test that took a new name, as the name it had and the one it has.
pub(crate) fn settle(tree: &mut Tree, report: &mut Report) -> Vec<(String, String)> {
  let mut renamed = Vec::new();
  let beyond = crate::absent::beyond_a_spec(tree);
  let paths: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
  for path in paths {
    let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
    if !text.contains("vitest") {
      continue;
    }
    let allocator = Allocator::default();
    let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
    let moved = match (moved(&parsed, &text), beyond.get(&path)) {
      (Some(_), Some(why)) => Some(Err(why.clone())),
      (moved, _) => moved,
    };
    match moved {
      None => {}
      Some(Ok(rewritten)) => {
        let spec = spec_path(&path);
        tree.remove(&path);
        if spec != path && tree.text(&spec).is_some() {
          report.removed(path, format!("a vitest test whose name as a spec, `{spec}`, another file has"));
        } else {
          tree.insert(spec.clone(), rewritten);
          if spec != path {
            renamed.push((path, spec));
          }
        }
      }
      Some(Err(lacking)) => {
        tree.remove(&path);
        report.removed(path, format!("a vitest test that {lacking}"));
      }
    }
  }
  renamed
}

/// `text` importing a spec's testing API where it imported vitest. The error is what it uses that a spec lacks. `None` for a file that does not import vitest.
fn moved(parsed: &Parsed, text: &str) -> Option<Result<String, String>> {
  let mut edits = Edits::default();
  let mut vi: Option<String> = None;
  let mut imports = false;
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    if lossy(import.source.value) != "vitest" {
      continue;
    }
    imports = true;
    for specifier in import_specifiers(import) {
      let ImportDeclarationSpecifier::ImportSpecifier(named) = specifier else {
        return Some(Err(format!("uses all of `vitest` under one name (line {}), which FSR's testing API has no form for", parsed.line(import.span))));
      };
      let name = match &named.imported {
        ModuleExportName::IdentifierName(i) => i.name.to_string(),
        ModuleExportName::IdentifierReference(i) => i.name.to_string(),
        ModuleExportName::StringLiteral(s) => lossy(s.value),
      };
      if !TESTING_NAMES.contains(&name.as_str()) {
        return Some(Err(format!("uses `{name}` from `vitest` (line {}), which FSR's testing API does not have", parsed.line(import.span))));
      }
      if name == "vi" {
        vi = Some(named.local.name.to_string());
      }
    }
    edits.replace(parsed.range(import.source.span), format!("\"{TESTING}\""));
  }
  if !imports {
    return None;
  }
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    let source = lossy(import.source.value);
    if source.starts_with("node:") {
      return Some(Err(format!("uses Node's `{source}` (line {}), which FSR has no member for", parsed.line(import.span))));
    }
  }
  let mut members = Members { parsed, vi: vi.as_deref(), lacking: None };
  members.visit_program(&parsed.program);
  if let Some(lacking) = members.lacking {
    return Some(Err(lacking));
  }
  Some(Ok(edits.apply(text)))
}

struct Members<'a> {
  parsed: &'a Parsed<'a>,
  vi: Option<&'a str>,
  /// The first thing the file uses that FSR's testing API has not, with its line.
  lacking: Option<String>,
}

/// Whether `expr` is `expect(…)` or a link after it: `.not`, `.resolves` or `.rejects`.
fn expects(expr: &Expression) -> bool {
  match expr {
    Expression::CallExpression(call) => matches!(&call.callee, Expression::Identifier(callee) if callee.name == "expect"),
    Expression::StaticMemberExpression(link) => matches!(link.property.name.as_str(), "not" | "resolves" | "rejects") && expects(&link.object),
    _ => false,
  }
}

impl Members<'_> {
  fn lacks(&mut self, what: String, span: oxc_span::Span, tail: &str) {
    if self.lacking.is_none() {
      self.lacking = Some(format!("uses {what} (line {}), {tail}", self.parsed.line(span)));
    }
  }
}

impl<'a> Visit<'a> for Members<'_> {
  fn visit_static_member_expression(&mut self, member: &js::StaticMemberExpression<'a>) {
    if let Expression::Identifier(object) = &member.object {
      let name = member.property.name.as_str();
      if Some(object.name.as_str()) == self.vi && !VI_MEMBERS.contains(&name) {
        self.lacks(format!("`vi.{name}`"), member.span, LACKED);
      }
    }
    walk::walk_static_member_expression(self, member);
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let Expression::StaticMemberExpression(matcher) = &call.callee {
      let name = matcher.property.name.as_str();
      if expects(&matcher.object) && !MATCHERS.contains(&name) {
        self.lacks(format!("`expect(…).{name}`"), matcher.span, LACKED);
      }
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_identifier_reference(&mut self, name: &js::IdentifierReference<'a>) {
    if NODE_GLOBALS.contains(&name.name.as_str()) {
      self.lacks(format!("Node's `{}`", name.name), name.span, "which FSR has no member for");
    }
  }
}
