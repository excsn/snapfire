//! An application's Vitest, Jest and Testing Library tests on FSR's testing API. Such a test is a spec in FSR: it runs as JavaScript and imports what it tests, where a body test is lowered and imports only a loader, an action, a handler or middleware. A file whose every name from those modules, every `vi` member and every matcher is one a spec has imports them from `@snapfire/fsr/client/testing` and takes a spec's name. A file that uses one a spec lacks could not run, so it is left out of the project and the results say why.

use std::collections::BTreeSet;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Expression, ImportDeclarationSpecifier, ModuleExportName, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::GetSpan;

use crate::edit::Edits;
use crate::items::line_range;
use crate::syntax::{import_specifiers, is_script, lossy, parse, Parsed};
use crate::{Report, Tree};

use snapfire_fsr_core::testing::SPEC_MODULE as TESTING;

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

/// The name a test has as a spec: `x.test.ts` is `x.spec.ts`, `x.test.jsx` is `x.spec.tsx` and `x.tsx` under `app/tests/`, as Jest reads `__tests__/`, is `x.spec.tsx`. Any other name is kept.
fn spec_path(path: &str) -> String {
  let Some((stem, ext)) = path.rsplit_once('.') else { return path.to_owned() };
  let ext = if ext.ends_with('x') { "tsx" } else { "ts" };
  match stem.strip_suffix(".test").or_else(|| stem.strip_suffix(".spec")) {
    Some(stem) => format!("{stem}.spec.{ext}"),
    None if path.starts_with("app/tests/") => format!("{stem}.spec.{ext}"),
    None => path.to_owned(),
  }
}

/// The names `@testing-library/react` exports that a spec's testing API has, `render` and every event answering a promise there.
pub const LIBRARY_NAMES: &[&str] = &["render", "screen", "within", "waitFor", "waitForElementToBeRemoved", "fireEvent", "createEvent", "act", "cleanup", "renderHook", "configure", "logRoles", "prettyDOM"];

/// The names Jest gives a test with no import.
const JEST_GLOBALS: &[&str] = &["describe", "it", "test", "expect", "jest", "beforeEach", "afterEach", "beforeAll", "afterAll"];

/// Why `path` is a test FSR has no runner for.
fn foreign(path: &str, text: &str, sources: &[String], unbound: &BTreeSet<String>) -> Option<&'static str> {
  let from = |package: &str| sources.iter().any(|source| snapfire_fsr_lower::names_module(source, package));
  if from("@playwright/test") || from("playwright") {
    return Some("a Playwright test: it drives a browser from outside, against the address `fsr dev` or `fsr serve` answers, so run it from a project of its own");
  }
  if from("cypress") || text.contains("types=\"cypress\"") || path.contains(".cy.") || (path.starts_with("app/tests/") && ["cy", "Cypress"].iter().any(|name| unbound.contains(*name))) {
    return Some("a Cypress test: it drives a browser from outside, against the address `fsr dev` or `fsr serve` answers, so run it from a project of its own");
  }
  if path.contains(".stories.") || sources.iter().any(|source| source.starts_with("@storybook/")) {
    return Some("a Storybook story, which FSR has no counterpart for");
  }
  None
}

fn is_test(path: &str) -> bool {
  path.contains(".test.") || path.contains(".spec.") || path.starts_with("app/tests/")
}

/// Moves each Vitest, Jest and Testing Library test of `tree` onto a spec's testing API under a spec's name. A test that uses what a spec lacks is left out and `report` says why, as is one of a runner FSR has none of. Answers each test that took a new name, as the name it had and the one it has.
pub(crate) fn settle(tree: &mut Tree, report: &mut Report) -> Vec<(String, String)> {
  let mut renamed = Vec::new();
  let beyond = crate::absent::beyond_a_spec(tree);
  let mut gone: BTreeSet<String> = BTreeSet::new();
  let paths: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
  let targets: Vec<(String, Vec<String>)> = paths
    .iter()
    .filter(|path| is_test(path))
    .filter_map(|path| {
      let allocator = Allocator::default();
      let parsed = parse(&allocator, path, tree.text(path)?).ok()?;
      Some((path.clone(), sources(&parsed).iter().filter_map(|source| crate::unused::resolve(tree, path, source)).collect()))
    })
    .collect();
  for path in paths {
    let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
    let runner = ["vitest", "@jest/", "@testing-library/", "playwright", "cypress", "@storybook/"].iter().any(|name| text.contains(name));
    if !runner && !is_test(&path) && !path.contains(".cy.") && !path.contains(".stories.") {
      continue;
    }
    let allocator = Allocator::default();
    let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
    let mut names = Names::default();
    names.visit_program(&parsed.program);
    let unbound: BTreeSet<String> = names.read.difference(&names.bound).cloned().collect();
    if let Some(why) = foreign(&path, &text, &sources(&parsed), &unbound) {
      tree.remove(&path);
      gone.insert(path.clone());
      report.removed(path, why);
      continue;
    }
    let globals: Vec<&str> = JEST_GLOBALS.iter().copied().filter(|name| is_test(&path) && unbound.contains(*name)).collect();
    let moved = match (moved(&parsed, &text, &globals), beyond.get(&path)) {
      (Some(_), Some(why)) => Some(Err(why.clone())),
      (moved, _) => moved,
    };
    match moved {
      None => {}
      Some(Ok(rewritten)) => {
        let spec = spec_path(&path);
        tree.remove(&path);
        if spec != path && tree.text(&spec).is_some() {
          report.removed(path, format!("a test whose name as a spec, `{spec}`, another file has"));
        } else {
          tree.insert(spec.clone(), rewritten);
          if spec != path {
            renamed.push((path, spec));
          }
        }
      }
      Some(Err(lacking)) => {
        tree.remove(&path);
        gone.insert(path.clone());
        report.removed(path, format!("a test that {lacking}"));
      }
    }
  }
  // What only a test left out was made of goes with it.
  while let Some((path, target)) = targets.iter().filter(|(path, _)| tree.text(path).is_some()).find_map(|(path, targets)| targets.iter().find(|target| gone.contains(*target)).map(|target| (path.clone(), target.clone()))) {
    tree.remove(&path);
    gone.insert(path.clone());
    report.removed(path, format!("it imports `{target}`, which is not in the project"));
  }
  renamed
}

#[derive(Default)]
struct Names {
  read: BTreeSet<String>,
  bound: BTreeSet<String>,
}

impl<'a> Visit<'a> for Names {
  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    self.read.insert(identifier.name.to_string());
  }

  fn visit_binding_identifier(&mut self, identifier: &js::BindingIdentifier<'a>) {
    self.bound.insert(identifier.name.to_string());
  }
}

fn sources(parsed: &Parsed) -> Vec<String> {
  parsed
    .body()
    .iter()
    .filter_map(|item| match item {
      Statement::ImportDeclaration(import) => Some(lossy(import.source.value)),
      _ => None,
    })
    .collect()
}

/// `text` importing a spec's testing API where it imported Vitest, Jest or Testing Library, with `globals` imported beside them and each `render` and event awaited. The error is what it uses that a spec lacks. `None` for a file that uses none of them.
fn moved(parsed: &Parsed, text: &str, globals: &[&str]) -> Option<Result<String, String>> {
  let mut edits = Edits::default();
  let mut vi: Option<String> = globals.contains(&"jest").then(|| "jest".to_owned());
  let mut imports = !globals.is_empty();
  let mut library: Vec<(String, String)> = Vec::new();
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    let source = lossy(import.source.value);
    let line = parsed.line(import.span);
    let allowed: &[&str] = match source.as_str() {
      "vitest" => TESTING_NAMES,
      "@jest/globals" => JEST_GLOBALS,
      "@testing-library/react" | "@testing-library/dom" => LIBRARY_NAMES,
      "@testing-library/user-event" => &[],
      _ if snapfire_fsr_lower::names_module(&source, "@testing-library/jest-dom") => {
        imports = true;
        edits.replace(line_range(text, parsed.range(import.span)), "");
        continue;
      }
      _ if source.starts_with("@testing-library/") => return Some(Err(format!("imports `{source}` (line {line}), which FSR's testing API has no form for"))),
      _ => continue,
    };
    imports = true;
    for specifier in import_specifiers(import) {
      if let (ImportDeclarationSpecifier::ImportDefaultSpecifier(default), "@testing-library/user-event") = (specifier, source.as_str()) {
        let local = default.local.name.to_string();
        let clause = if local == "userEvent" { local.clone() } else { format!("userEvent as {local}") };
        edits.replace(parsed.range(import.span), format!("import {{ {clause} }} from \"{TESTING}\";"));
        library.push((local, "userEvent".to_owned()));
        continue;
      }
      let ImportDeclarationSpecifier::ImportSpecifier(named) = specifier else {
        return Some(Err(format!("uses all of `{source}` under one name (line {line}), which FSR's testing API has no form for")));
      };
      let name = match &named.imported {
        ModuleExportName::IdentifierName(i) => i.name.to_string(),
        ModuleExportName::IdentifierReference(i) => i.name.to_string(),
        ModuleExportName::StringLiteral(s) => lossy(s.value),
      };
      if !allowed.contains(&name.as_str()) {
        return Some(Err(format!("uses `{name}` from `{source}` (line {line}), which FSR's testing API does not have")));
      }
      if name == "vi" || name == "jest" {
        vi = Some(named.local.name.to_string());
      }
      if source.starts_with("@testing-library/") {
        library.push((named.local.name.to_string(), name));
      }
    }
    if source != "@testing-library/user-event" {
      edits.replace(parsed.range(import.source.span), format!("\"{TESTING}\""));
    }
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
  let mut awaits = Awaits { parsed, library: &library, functions: Vec::new(), tests: Vec::new(), awaited: false, member: false, edits: &mut edits, lacking: None };
  awaits.visit_program(&parsed.program);
  if let Some(lacking) = awaits.lacking {
    return Some(Err(lacking));
  }
  let rewritten = edits.apply(text);
  Some(Ok(match globals.is_empty() {
    true => rewritten,
    false => format!("import {{ {} }} from \"{TESTING}\";\n{rewritten}", globals.join(", ")),
  }))
}

/// Awaits each `render`, `renderHook`, `act` and event of Testing Library, making the test it stands in async.
struct Awaits<'a, 'e> {
  parsed: &'a Parsed<'a>,
  /// Each name imported of Testing Library, as the file has it and as the library does.
  library: &'a [(String, String)],
  /// The functions the walk is inside, innermost last: where each starts, whether it is async and whether it is the body of a test or a hook.
  functions: Vec<(usize, bool, bool)>,
  /// Where each function a test or a hook is given starts.
  tests: Vec<u32>,
  awaited: bool,
  /// Whether the call is the object of a member read.
  member: bool,
  edits: &'e mut Edits,
  lacking: Option<String>,
}

impl Awaits<'_, '_> {
  fn settles(&self, callee: &Expression) -> bool {
    let named = |local: &str, wanted: &[&str]| self.library.iter().any(|(held, name)| held == local && wanted.contains(&name.as_str()));
    match callee {
      Expression::Identifier(id) => named(&id.name, &["render", "renderHook", "act", "fireEvent"]),
      Expression::StaticMemberExpression(member) => matches!(&member.object, Expression::Identifier(id) if named(&id.name, &["fireEvent"]) || (named(&id.name, &["userEvent"]) && member.property.name != "setup")),
      _ => false,
    }
  }

  fn enter(&mut self, start: u32, is_async: bool) {
    let test = self.tests.contains(&start);
    self.functions.push((self.parsed.range(oxc_span::Span::new(start, start)).start, is_async, test));
  }
}

impl<'a> Visit<'a> for Awaits<'_, '_> {
  fn visit_await_expression(&mut self, awaited: &js::AwaitExpression<'a>) {
    self.awaited = true;
    walk::walk_await_expression(self, awaited);
    self.awaited = false;
  }

  fn visit_static_member_expression(&mut self, member: &js::StaticMemberExpression<'a>) {
    self.member = matches!(&member.object, Expression::CallExpression(_));
    walk::walk_static_member_expression(self, member);
    self.member = false;
  }

  fn visit_function(&mut self, function: &js::Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
    self.enter(function.span.start, function.r#async);
    walk::walk_function(self, function, flags);
    self.functions.pop();
  }

  fn visit_arrow_function_expression(&mut self, arrow: &js::ArrowFunctionExpression<'a>) {
    self.enter(arrow.span.start, arrow.r#async);
    walk::walk_arrow_function_expression(self, arrow);
    self.functions.pop();
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    let awaited = std::mem::take(&mut self.awaited);
    let member = std::mem::take(&mut self.member);
    let root = match &call.callee {
      Expression::Identifier(id) => Some(id.name.as_str()),
      Expression::StaticMemberExpression(link) => match &link.object {
        Expression::Identifier(id) => Some(id.name.as_str()),
        _ => None,
      },
      _ => None,
    };
    if root.is_some_and(|root| ["it", "test", "beforeEach", "afterEach", "beforeAll", "afterAll"].contains(&root)) {
      self.tests.extend(call.arguments.iter().filter(|argument| matches!(argument.as_expression(), Some(Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)))).map(|argument| argument.span().start));
    }
    if self.settles(&call.callee) && !awaited {
      let range = self.parsed.range(call.span);
      match self.functions.last().copied() {
        Some((start, is_async, true)) => {
          self.edits.replace(range.start..range.start, if member { "(await " } else { "await " });
          if member {
            self.edits.replace(range.end..range.end, ")");
          }
          if !is_async {
            self.edits.replace(start..start, "async ");
            self.functions.last_mut().expect("read above").1 = true;
          }
        }
        _ if self.lacking.is_none() => self.lacking = Some(format!("renders or sends an event in a function of its own (line {}), which answers a promise under `fsr test`; await it there and in each test that calls it", self.parsed.line(call.span))),
        _ => {}
      }
    }
    walk::walk_call_expression(self, call);
  }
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
