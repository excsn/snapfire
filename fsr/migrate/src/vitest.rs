//! An application's vitest tests on FSR's testing API. A file whose every name from `vitest` and every `vi` member is one FSR has imports them from `@snapfire/fsr/testing`. A file that uses one FSR lacks could not run, so it is left out of the project and the results say why.

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Expression, ImportDeclarationSpecifier, ModuleExportName, Statement};
use oxc_ast_visit::{walk, Visit};

use crate::edit::Edits;
use crate::syntax::{import_specifiers, is_script, lossy, parse, Parsed};
use crate::{Report, Tree};

/// Where FSR's testing API is imported from.
const TESTING: &str = "@snapfire/fsr/testing";

/// The names vitest exports that FSR's testing API has under the same name with the same meaning.
pub const TESTING_NAMES: &[&str] = &["describe", "it", "test", "expect", "vi", "beforeEach", "afterEach", "beforeAll", "afterAll"];

/// The members of vitest's `vi` that FSR's `vi` has in a test the browser half runs.
pub const VI_MEMBERS: &[&str] = &["fn", "spyOn", "isMockFunction", "mocked", "clearAllMocks", "resetAllMocks", "restoreAllMocks", "useFakeTimers", "useRealTimers", "isFakeTimers", "advanceTimersByTime", "advanceTimersByTimeAsync", "waitFor"];

/// The members `vi` has in a `.test.ts`, which FSR lowers and runs without JavaScript.
pub const BODY_VI_MEMBERS: &[&str] = &["fn", "clearAllMocks", "resetAllMocks", "restoreAllMocks"];

/// The matchers `expect` has in a `.test.ts`.
pub const BODY_MATCHERS: &[&str] = &[
  "toBe", "toEqual", "toStrictEqual", "toBeTruthy", "toBeFalsy", "toBeNull", "toBeUndefined", "toBeDefined", "toBeNaN", "toBeGreaterThan", "toBeGreaterThanOrEqual", "toBeLessThan", "toBeLessThanOrEqual", "toBeCloseTo", "toContain",
  "toContainEqual", "toHaveLength", "toHaveProperty", "toMatch", "toMatchObject", "toBeTypeOf", "toBeOneOf", "toThrow", "toThrowError", "toHaveBeenCalled", "toHaveBeenCalledOnce", "toHaveBeenCalledTimes", "toHaveBeenCalledWith",
  "toHaveBeenCalledExactlyOnceWith", "toHaveBeenLastCalledWith", "toHaveBeenNthCalledWith", "toHaveReturned", "toHaveReturnedTimes", "toHaveReturnedWith", "toHaveLastReturnedWith", "toBeCalled", "toBeCalledTimes", "toBeCalledWith",
  "lastCalledWith", "nthCalledWith", "toReturn", "toReturnTimes", "toReturnWith", "lastReturnedWith",
];

const LACKED: &str = "which FSR's testing API does not have";

/// Node's globals a script reads with no import, which FSR has no declaration for.
const NODE_GLOBALS: &[&str] = &["process", "Buffer", "__dirname", "__filename", "require"];

/// Moves each vitest test of `tree` onto FSR's testing API. A test that uses what FSR lacks is left out and `report` says why.
pub(crate) fn settle(tree: &mut Tree, report: &mut Report) {
  let paths: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
  for path in paths {
    let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
    if !text.contains("vitest") {
      continue;
    }
    let allocator = Allocator::default();
    let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
    match moved(&parsed, &text, path.ends_with(".test.ts")) {
      None => {}
      Some(Ok(rewritten)) => tree.insert(path, rewritten),
      Some(Err(lacking)) => {
        tree.remove(&path);
        report.removed(path, format!("a vitest test that uses {lacking}"));
      }
    }
  }
}

/// `text` importing FSR's testing API where it imported vitest. The error is what it uses that FSR lacks. `body` is a test FSR lowers, which has fewer members than one the browser half runs. `None` for a file that does not import vitest.
fn moved(parsed: &Parsed, text: &str, body: bool) -> Option<Result<String, String>> {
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
        return Some(Err(format!("all of `vitest` under one name (line {}), which FSR's testing API has no form for", parsed.line(import.span))));
      };
      let name = match &named.imported {
        ModuleExportName::IdentifierName(i) => i.name.to_string(),
        ModuleExportName::IdentifierReference(i) => i.name.to_string(),
        ModuleExportName::StringLiteral(s) => lossy(s.value),
      };
      if !TESTING_NAMES.contains(&name.as_str()) {
        return Some(Err(format!("`{name}` from `vitest` (line {}), which FSR's testing API does not have", parsed.line(import.span))));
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
  if body {
    for item in parsed.body() {
      let Statement::ImportDeclaration(import) = item else { continue };
      let source = lossy(import.source.value);
      if source.starts_with("node:") {
        return Some(Err(format!("Node's `{source}` (line {}), which FSR has no member for", parsed.line(import.span))));
      }
    }
  }
  let mut members = Members { parsed, vi: vi.as_deref(), body, lacking: None };
  members.visit_program(&parsed.program);
  if let Some(lacking) = members.lacking {
    return Some(Err(lacking));
  }
  Some(Ok(edits.apply(text)))
}

struct Members<'a> {
  parsed: &'a Parsed<'a>,
  vi: Option<&'a str>,
  body: bool,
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
      self.lacking = Some(format!("{what} (line {}), {tail}", self.parsed.line(span)));
    }
  }
}

impl<'a> Visit<'a> for Members<'_> {
  fn visit_static_member_expression(&mut self, member: &js::StaticMemberExpression<'a>) {
    if let Expression::Identifier(object) = &member.object {
      let name = member.property.name.as_str();
      let has = if self.body { BODY_VI_MEMBERS } else { VI_MEMBERS };
      if Some(object.name.as_str()) == self.vi && !has.contains(&name) {
        self.lacks(format!("`vi.{name}`"), member.span, LACKED);
      }
    }
    walk::walk_static_member_expression(self, member);
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let (true, Expression::StaticMemberExpression(matcher)) = (self.body, &call.callee) {
      if expects(&matcher.object) {
        let name = matcher.property.name.as_str();
        if !BODY_MATCHERS.contains(&name) {
          self.lacks(format!("`expect(…).{name}`"), matcher.span, LACKED);
        } else if matches!(name, "toThrow" | "toThrowError") && call.arguments.first().is_some_and(|given| !matches!(given, js::Argument::StringLiteral(_) | js::Argument::TemplateLiteral(_) | js::Argument::RegExpLiteral(_))) {
          self.lacks(format!("`{name}` of something other than a message"), matcher.span, LACKED);
        }
      }
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_identifier_reference(&mut self, name: &js::IdentifierReference<'a>) {
    if self.body && NODE_GLOBALS.contains(&name.name.as_str()) {
      self.lacks(format!("Node's `{}`", name.name), name.span, "which FSR has no member for");
    }
  }
}
