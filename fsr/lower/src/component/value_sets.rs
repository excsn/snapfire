//! The states of a component that a function kept as a value sets: `toggle: () => setOpen(true)` in a list of items. A handler that calls such a function runs the set where the call stands, so every set of those states is a `set-state` of the step and the order of sets holds whoever makes them.

use std::collections::BTreeSet;

use oxc_ast::ast as js;
use oxc_ast_visit::{walk, Visit};

/// The name the key of `state` is bound under in a component's body.
pub(crate) fn state_key_name(state: &str) -> String {
  format!("{state}$key")
}

/// Each `useState` setter of `stmts` that a function kept as a value names, with the state it sets. A function is kept as a value when it is a field of an object, an item of an array or written inside another function.
pub(super) fn value_setters(stmts: &[js::Statement]) -> Vec<(String, String)> {
  let mut setters = Vec::new();
  for stmt in stmts {
    let js::Statement::VariableDeclaration(var) = stmt else { continue };
    for decl in &var.declarations {
      let (js::BindingPattern::ArrayPattern(bound), Some(js::Expression::CallExpression(call))) = (&decl.id, decl.init.as_ref()) else { continue };
      let hook = match &call.callee {
        js::Expression::Identifier(callee) => callee.name.as_str(),
        js::Expression::StaticMemberExpression(member) => member.property.name.as_str(),
        _ => continue,
      };
      if hook != "useState" {
        continue;
      }
      if let [Some(js::BindingPattern::BindingIdentifier(state)), Some(js::BindingPattern::BindingIdentifier(setter))] = bound.elements.as_slice() {
        setters.push((setter.name.to_string(), state.name.to_string()));
      }
    }
  }
  if setters.is_empty() {
    return setters;
  }
  let mut scan = Scan { setters: &setters, enclosing: Vec::new(), kept: false, found: BTreeSet::new() };
  for stmt in stmts {
    scan.visit_statement(stmt);
  }
  let found = scan.found;
  setters.retain(|(setter, _)| found.contains(setter));
  setters
}

struct Scan<'s> {
  setters: &'s [(String, String)],
  /// The functions around the node being visited, each with whether it is a field of an object or an item of an array.
  enclosing: Vec<bool>,
  /// Whether the function about to be entered is such a field or item.
  kept: bool,
  found: BTreeSet<String>,
}

fn is_function(expr: &js::Expression) -> bool {
  matches!(expr, js::Expression::ArrowFunctionExpression(_) | js::Expression::FunctionExpression(_))
}

impl<'a> Visit<'a> for Scan<'_> {
  fn visit_object_property(&mut self, property: &js::ObjectProperty<'a>) {
    let outer = std::mem::replace(&mut self.kept, is_function(&property.value));
    walk::walk_object_property(self, property);
    self.kept = outer;
  }

  fn visit_array_expression_element(&mut self, element: &js::ArrayExpressionElement<'a>) {
    let outer = std::mem::replace(&mut self.kept, element.as_expression().is_some_and(is_function));
    walk::walk_array_expression_element(self, element);
    self.kept = outer;
  }

  fn visit_arrow_function_expression(&mut self, arrow: &js::ArrowFunctionExpression<'a>) {
    self.enclosing.push(std::mem::take(&mut self.kept));
    walk::walk_arrow_function_expression(self, arrow);
    self.enclosing.pop();
  }

  fn visit_function(&mut self, function: &js::Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
    self.enclosing.push(std::mem::take(&mut self.kept));
    walk::walk_function(self, function, flags);
    self.enclosing.pop();
  }

  fn visit_identifier_reference(&mut self, name: &js::IdentifierReference<'a>) {
    let kept = self.enclosing.len() > 1 || self.enclosing.first() == Some(&true);
    if kept && self.setters.iter().any(|(setter, _)| name.name == setter.as_str()) {
      self.found.insert(name.name.to_string());
    }
  }
}
