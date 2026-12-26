//! `terminal-size`, whose function answers the terminal's columns and rows wherever it is called. FSR's terminal hands its size to a component through `useWindowSize()`, so a call inside a component or a hook becomes that one and a call anywhere else is left with a note.

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Expression, ImportDeclarationSpecifier, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::Span;

use crate::edit::Edits;
use crate::syntax::{import_specifiers, is_script, lossy, parse};
use crate::{Pass, Report, Tree};

const PACKAGE: &str = "terminal-size";
const HOOK: &str = "useWindowSize";

pub(crate) struct TerminalSize;

impl Pass for TerminalSize {
  fn name(&self) -> &'static str {
    "terminal-size"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let paths: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    for path in paths {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains(PACKAGE) {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      let Some((import, local)) = parsed.body().iter().find_map(|item| match item {
        Statement::ImportDeclaration(import) if lossy(import.source.value) == PACKAGE => match import_specifiers(import) {
          [ImportDeclarationSpecifier::ImportDefaultSpecifier(d)] => Some((import.span, d.local.name.to_string())),
          _ => None,
        },
        _ => None,
      }) else {
        continue;
      };
      let mut calls = Calls { local: &local, names: Vec::new(), found: Vec::new(), other: false };
      calls.visit_program(&parsed.program);
      let outside: Vec<Span> = calls.found.iter().filter(|(_, inside)| !inside).map(|(span, _)| *span).collect();
      if !outside.is_empty() || calls.other {
        for span in outside {
          report.note(&path, parsed.line(span), format!("`{local}()` is called outside a component, where FSR's terminal has no size to hand over; read `{HOOK}()` from `{}` in the component and pass the size down, so this file was left for you", snapfire_fsr_lower::terminal::INK_MODULE));
        }
        continue;
      }
      let mut edits = Edits::default();
      edits.replace(parsed.range(import), format!("import {{ {HOOK} }} from \"{}\";", snapfire_fsr_lower::terminal::INK_MODULE));
      for (span, _) in calls.found {
        edits.replace(parsed.range(span), HOOK);
      }
      tree.insert(path, edits.apply(&text));
    }
  }
}

/// Each call of the package's function: its callee and whether it stands in a component or a hook, a function named with a capital or `use`.
struct Calls<'l> {
  local: &'l str,
  names: Vec<Option<String>>,
  found: Vec<(Span, bool)>,
  /// Whether the function is read any other way than called.
  other: bool,
}

fn renders(name: &Option<String>) -> bool {
  name.as_ref().is_some_and(|name| name.chars().next().is_some_and(char::is_uppercase) || (name.starts_with("use") && name[3..].chars().next().is_some_and(char::is_uppercase)))
}

impl<'a> Visit<'a> for Calls<'_> {
  fn visit_function(&mut self, function: &js::Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
    self.names.push(function.id.as_ref().map(|id| id.name.to_string()));
    walk::walk_function(self, function, flags);
    self.names.pop();
  }

  fn visit_variable_declarator(&mut self, declarator: &js::VariableDeclarator<'a>) {
    let named = match (&declarator.id, &declarator.init) {
      (BindingPattern::BindingIdentifier(name), Some(Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_))) => Some(name.name.to_string()),
      _ => None,
    };
    match named {
      Some(name) => {
        self.names.push(Some(name));
        walk::walk_variable_declarator(self, declarator);
        self.names.pop();
      }
      None => walk::walk_variable_declarator(self, declarator),
    }
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    match &call.callee {
      Expression::Identifier(callee) if callee.name == self.local && call.arguments.is_empty() => self.found.push((callee.span, self.names.iter().any(renders))),
      _ => walk::walk_call_expression(self, call),
    }
  }

  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    self.other |= identifier.name == self.local;
  }
}
