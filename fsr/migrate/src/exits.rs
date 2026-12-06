//! `process.exit(code)` inside a component or a hook written as Ink's
//! `useApp().exit(code)`, which the terminal runs once the handler's step is done.

use std::ops::Range;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Expression, ImportDeclarationSpecifier, PropertyKey, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeFlags;

use crate::edit::Edits;
use crate::syntax::{export_ident, import_specifiers, is_script, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

pub(crate) fn passes() -> Vec<Box<dyn Pass>> {
  vec![Box::new(Exits)]
}

/// Each `process.exit(code)` a component or a hook holds, in a handler or any function inside it, becomes a call of the `exit` its `useApp()` gives, which the component takes at its top when it does not already. One outside every component is left for the `node` pass to note.
struct Exits;

const INK: &str = snapfire_fsr_lower::terminal::INK_MODULE;

impl Pass for Exits {
  fn name(&self) -> &'static str {
    "exits"
  }

  fn run(&self, tree: &mut Tree, _report: &mut Report) {
    let paths: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    for path in paths {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains("process.exit") {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      if crate::node::declares(&parsed, "process") {
        continue;
      }
      let mut components = Components { parsed: &parsed, depth: 0, named: None, found: Vec::new() };
      components.visit_program(&parsed.program);
      let found: Vec<Component> = components.found.into_iter().filter(|component| !component.exits.is_empty()).collect();
      if found.is_empty() {
        continue;
      }
      let mut bound = Bound(Vec::new());
      bound.visit_program(&parsed.program);
      let taken = |name: &str| bound.0.iter().any(|held| held == name);
      let imported = use_app(&parsed);
      let hook = match &imported {
        Some(local) => local.clone(),
        None if taken("useApp") => "useInkApp".to_owned(),
        None => "useApp".to_owned(),
      };
      let mut edits = Edits::default();
      for component in &found {
        let exit = match component.takes.iter().find(|(from, _)| *from == hook) {
          Some((_, name)) => name.clone(),
          None => {
            let name = if taken("exit") { "exitApp" } else { "exit" };
            let taking = if name == "exit" { "exit".to_owned() } else { format!("exit: {name}") };
            let at = component.first.start;
            let indent = &text[text[..at].rfind('\n').map_or(0, |line| line + 1)..at];
            edits.replace(at..at, format!("const {{ {taking} }} = {hook}();\n{indent}"));
            name.to_owned()
          }
        };
        for callee in &component.exits {
          edits.replace(callee.clone(), exit.clone());
        }
      }
      if imported.is_none() {
        let specifier = if hook == "useApp" { "useApp".to_owned() } else { format!("useApp as {hook}") };
        let line = format!("import {{ {specifier} }} from \"{INK}\";");
        match parsed.body().iter().filter(|item| matches!(item, Statement::ImportDeclaration(_))).next_back() {
          Some(last) => {
            let end = parsed.range(last.span()).end;
            edits.replace(end..end, format!("\n{line}"));
          }
          None => edits.replace(0..0, format!("{line}\n")),
        }
      }
      tree.insert(path, edits.apply(&text));
    }
  }
}

/// A component or a hook declared at the module's top: where its first statement starts, the callee of each `process.exit` call inside it and each `exit` its own statements take from a call, `(callee, name)` for `const { exit: name } = callee()`.
struct Component {
  first: Range<usize>,
  exits: Vec<Range<usize>>,
  takes: Vec<(String, String)>,
}

struct Components<'p, 'a> {
  parsed: &'p Parsed<'a>,
  depth: usize,
  /// The name a top-level `const` gives the function that is its value.
  named: Option<String>,
  found: Vec<Component>,
}

impl<'a> Components<'_, 'a> {
  fn consider(&mut self, name: Option<String>, body: &js::FunctionBody<'a>) {
    let Some(first) = body.statements.first() else { return };
    if !name.as_deref().is_some_and(renders_or_hooks) {
      return;
    }
    let mut exits = Exiting { parsed: self.parsed, found: Vec::new() };
    exits.visit_function_body(body);
    self.found.push(Component { first: self.parsed.range(first.span()), exits: exits.found, takes: taken_exits(&body.statements) });
  }
}

/// Whether `name` is a component's, `Ui`, or a hook's, `useThing`: the functions that may call `useApp`.
fn renders_or_hooks(name: &str) -> bool {
  let hook = name.strip_prefix("use").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase() || c.is_ascii_digit()));
  hook || name.starts_with(|c: char| c.is_ascii_uppercase())
}

impl<'a> Visit<'a> for Components<'_, 'a> {
  fn visit_variable_declarator(&mut self, declarator: &js::VariableDeclarator<'a>) {
    let holds_function = matches!(declarator.init.as_ref(), Some(Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)));
    if let (0, true, BindingPattern::BindingIdentifier(id)) = (self.depth, holds_function, &declarator.id) {
      self.named = Some(id.name.to_string());
    }
    walk::walk_variable_declarator(self, declarator);
    self.named = None;
  }

  fn visit_function(&mut self, function: &js::Function<'a>, flags: ScopeFlags) {
    let named = self.named.take();
    if let (0, Some(body)) = (self.depth, function.body.as_deref()) {
      self.consider(function.id.as_ref().map(|id| id.name.to_string()).or(named), body);
    }
    self.depth += 1;
    walk::walk_function(self, function, flags);
    self.depth -= 1;
  }

  fn visit_arrow_function_expression(&mut self, arrow: &js::ArrowFunctionExpression<'a>) {
    let named = self.named.take();
    if let (0, js::ArrowFunctionBody::FunctionBody(body)) = (self.depth, &arrow.body) {
      self.consider(named, body);
    }
    self.depth += 1;
    walk::walk_arrow_function_expression(self, arrow);
    self.depth -= 1;
  }
}

/// The callee of every `process.exit(…)` call.
struct Exiting<'p, 'a> {
  parsed: &'p Parsed<'a>,
  found: Vec<Range<usize>>,
}

impl<'a> Visit<'a> for Exiting<'_, 'a> {
  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let Expression::StaticMemberExpression(member) = &call.callee {
      if member.property.name == "exit" && matches!(&member.object, Expression::Identifier(id) if id.name == "process") {
        self.found.push(self.parsed.range(member.span));
      }
    }
    walk::walk_call_expression(self, call);
  }
}

/// Every name the file binds.
struct Bound(Vec<String>);

impl<'a> Visit<'a> for Bound {
  fn visit_binding_identifier(&mut self, id: &js::BindingIdentifier<'a>) {
    self.0.push(id.name.to_string());
  }
}

/// The name the file imports Ink's `useApp` under.
fn use_app(parsed: &Parsed) -> Option<String> {
  parsed.body().iter().find_map(|item| {
    let Statement::ImportDeclaration(import) = item else { return None };
    let source = lossy(import.source.value);
    if source != INK && source != "ink" {
      return None;
    }
    import_specifiers(import).iter().find_map(|specifier| match specifier {
      ImportDeclarationSpecifier::ImportSpecifier(named) if export_ident(&named.imported) == Some("useApp") => Some(named.local.name.to_string()),
      _ => None,
    })
  })
}

/// Each `exit` the statements take from a call, `(callee, name)`: `const { exit } = useApp()` is `("useApp", "exit")` and `const { exit: leave } = useApp()` is `("useApp", "leave")`.
fn taken_exits(body: &[Statement]) -> Vec<(String, String)> {
  let mut out = Vec::new();
  for stmt in body {
    let Statement::VariableDeclaration(declared) = stmt else { continue };
    for declarator in &declared.declarations {
      let (BindingPattern::ObjectPattern(taken), Some(Expression::CallExpression(call))) = (&declarator.id, declarator.init.as_ref()) else { continue };
      let Expression::Identifier(callee) = &call.callee else { continue };
      for property in &taken.properties {
        if let (PropertyKey::StaticIdentifier(key), BindingPattern::BindingIdentifier(held)) = (&property.key, &property.value) {
          if key.name == "exit" {
            out.push((callee.name.to_string(), held.name.to_string()));
          }
        }
      }
    }
  }
  out
}
