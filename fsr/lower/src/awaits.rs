//! An `await` nested inside an expression, moved in front of the statement that holds it, so the async passes meet one only as a statement, a declaration's value or an assignment's right side. A body that suspends on its service calls, a loader's or an action's, needs none of it; the async passes rewrite the body they take with [`lifted`] as they take it.
//!
//! Every operand JavaScript evaluates before the `await` moves out first, in order, so nothing runs in another order: `[f(), await g(), h()]` becomes `const $lifted0 = f(); const $lifted1 = await g(); [$lifted0, $lifted1, h()]`. A method call keeps its receiver: the object moves out and the call stays a call on it. An `await` on the right of `&&`, `||` or `??` or in a branch of `?:` may never run, so it moves into an `if` that tests what the operator tests: `a ?? (await b())` becomes `let $lifted0 = a; if ($lifted0 == null) { $lifted0 = await b(); }`. An `await` inside an optional chain stays where it is and the async passes refuse it, naming where it sits.

#[cfg(test)]
use oxc_allocator::Allocator;
use oxc_ast::ast as js;
use oxc_ast_visit::{Visit, VisitMut};
use oxc_span::{GetSpan, Span};

use crate::scope::Scope;
use crate::syntax::Build;

#[cfg(test)]
fn desugar<'a>(arena: &'a Allocator, scope: &Scope, module: &mut js::Program<'a>) {
  Desugar { scope, b: Build::new(arena), next: 0 }.visit_program(module);
}

/// `stmts`, an async function's body, with every `await` nested in an expression moved out in front of its statement, nested blocks and branches included; `None` when it holds none to move.
pub(crate) fn lifted<'a>(parsed: &'a crate::Parsed<'a>, stmts: &[js::Statement]) -> Option<&'a [js::Statement<'a>]> {
  let mut desugar = Desugar { scope: &parsed.scope, b: Build::new(parsed.arena()), next: 0 };
  if !stmts.iter().any(|stmt| desugar.needs(stmt)) {
    return None;
  }
  let b = desugar.b;
  let mut body = b.vec(stmts.iter().map(|stmt| b.copy(stmt)));
  desugar.visit_statements(&mut body);
  Some(b.stmts(body))
}

/// Whether `e` holds an `await` that runs when `e` does, outside any function it defines.
pub(crate) fn holds_await(e: &js::Expression) -> bool {
  let mut found = Awaits(false);
  found.visit_expression(e);
  found.0
}

/// Finds an `await` outside any function or class the visited node defines.
struct Awaits(bool);

impl<'a> Visit<'a> for Awaits {
  fn visit_await_expression(&mut self, _: &js::AwaitExpression<'a>) {
    self.0 = true;
  }
  fn visit_arrow_function_expression(&mut self, _: &js::ArrowFunctionExpression<'a>) {}
  fn visit_function(&mut self, _: &js::Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
  fn visit_class(&mut self, _: &js::Class<'a>) {}
}

struct Desugar<'s, 'a> {
  scope: &'s Scope,
  b: Build<'a>,
  next: usize,
}

impl<'a> VisitMut<'a> for Desugar<'_, 'a> {
  fn visit_statements(&mut self, stmts: &mut oxc_allocator::Vec<'a, js::Statement<'a>>) {
    oxc_ast_visit::walk_mut::walk_statements(self, stmts);
    if !stmts.iter().any(|stmt| self.liftable(stmt)) {
      return;
    }
    let taken: Vec<js::Statement<'a>> = stmts.drain(..).collect();
    for stmt in taken {
      for lifted in self.lifted(stmt) {
        stmts.push(lifted);
      }
    }
  }
}

impl<'a> Desugar<'_, 'a> {
  /// Whether `stmt`, or a statement nested in it outside any function it defines, holds an `await` to move.
  fn needs(&self, stmt: &js::Statement<'a>) -> bool {
    struct Needs<'d, 's, 'a>(&'d Desugar<'s, 'a>, bool);
    impl<'a> Visit<'a> for Needs<'_, '_, 'a> {
      fn visit_statement(&mut self, stmt: &js::Statement<'a>) {
        if self.1 || self.0.liftable(stmt) {
          self.1 = true;
          return;
        }
        oxc_ast_visit::walk::walk_statement(self, stmt);
      }
      fn visit_arrow_function_expression(&mut self, _: &js::ArrowFunctionExpression<'a>) {}
      fn visit_function(&mut self, _: &js::Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
    }
    let mut found = Needs(self, false);
    found.visit_statement(stmt);
    found.1
  }

  /// Whether `stmt` holds an `await` the async passes cannot meet where it is.
  fn liftable(&self, stmt: &js::Statement<'a>) -> bool {
    match stmt {
      js::Statement::ExpressionStatement(e) => holds_await(&e.expression) && !plain_await(&e.expression),
      js::Statement::VariableDeclaration(var) => {
        let awaiting: Vec<&js::VariableDeclarator> = var.declarations.iter().filter(|d| d.init.as_ref().is_some_and(holds_await)).collect();
        !awaiting.is_empty() && (var.declarations.len() > 1 || awaiting.iter().any(|d| d.init.as_ref().is_some_and(|init| !matches!(crate::meaning::bare(init), js::Expression::AwaitExpression(a) if !holds_await(&a.argument)))))
      }
      js::Statement::ReturnStatement(ret) => ret.argument.as_ref().is_some_and(holds_await),
      js::Statement::ThrowStatement(throw) => holds_await(&throw.argument),
      js::Statement::IfStatement(branch) => holds_await(&branch.test),
      _ => false,
    }
  }

  /// `stmt` as the statements that run its `await`s first and then it.
  fn lifted(&mut self, stmt: js::Statement<'a>) -> Vec<js::Statement<'a>> {
    if !self.liftable(&stmt) {
      return vec![stmt];
    }
    let mut lift = Lift { desugar: self, before: Vec::new() };
    let mut stmt = stmt;
    match &mut stmt {
      js::Statement::ExpressionStatement(e) => match &mut e.expression {
        js::Expression::AssignmentExpression(assign) if matches!(assign.left, js::AssignmentTarget::AssignmentTargetIdentifier(_)) => lift.expression(&mut assign.right),
        expression => lift.expression(expression),
      },
      js::Statement::VariableDeclaration(var) if var.declarations.len() > 1 => {
        let ast = lift.desugar.b.ast();
        let (span, kind) = (var.span, var.kind);
        let split: Vec<js::Statement<'a>> = var.declarations.drain(..).map(|declarator| js::Statement::new_variable_declaration(span, kind, lift.desugar.b.vec([declarator]), false, &ast)).collect();
        return split.into_iter().flat_map(|one| self.lifted(one)).collect();
      }
      js::Statement::VariableDeclaration(var) => {
        if let Some(init) = var.declarations.first_mut().and_then(|d| d.init.as_mut()) {
          match init {
            js::Expression::AwaitExpression(a) => lift.expression(&mut a.argument),
            init => lift.expression(init),
          }
        }
      }
      js::Statement::ReturnStatement(ret) => {
        if let Some(argument) = ret.argument.as_mut() {
          lift.expression(argument);
        }
      }
      js::Statement::ThrowStatement(throw) => lift.expression(&mut throw.argument),
      js::Statement::IfStatement(branch) => lift.expression(&mut branch.test),
      _ => {}
    }
    let mut out = lift.before;
    out.push(stmt);
    out
  }

  fn name(&mut self) -> String {
    let name = format!("$lifted{}", self.next);
    self.next += 1;
    name
  }
}

/// An `await` alone, or alone on the right of an assignment to a name, with nothing nested in what it awaits: the forms the async passes take as they are.
fn plain_await(e: &js::Expression) -> bool {
  let bare = |e: &js::Expression| matches!(crate::meaning::bare(e), js::Expression::AwaitExpression(a) if !holds_await(&a.argument));
  match crate::meaning::bare(e) {
    js::Expression::AssignmentExpression(assign) => assign.operator == js::AssignmentOperator::Assign && matches!(assign.left, js::AssignmentTarget::AssignmentTargetIdentifier(_)) && bare(&assign.right),
    e => bare(e),
  }
}

/// One statement's lifting: the declarations that run before it, in order.
struct Lift<'d, 's, 'a> {
  desugar: &'d mut Desugar<'s, 'a>,
  before: Vec<js::Statement<'a>>,
}

impl<'a> Lift<'_, '_, 'a> {
  /// Moves every `await` `e` runs out in front, and every operand evaluated before one, leaving `e` reading what they answered.
  fn expression(&mut self, e: &mut js::Expression<'a>) {
    if !holds_await(e) {
      return;
    }
    match e {
      js::Expression::AwaitExpression(a) => {
        self.expression(&mut a.argument);
        self.held(e);
      }
      js::Expression::ParenthesizedExpression(p) => self.expression(&mut p.expression),
      js::Expression::TSAsExpression(t) => self.expression(&mut t.expression),
      js::Expression::TSSatisfiesExpression(t) => self.expression(&mut t.expression),
      js::Expression::TSNonNullExpression(t) => self.expression(&mut t.expression),
      js::Expression::TSTypeAssertion(t) => self.expression(&mut t.expression),
      js::Expression::UnaryExpression(u) => self.expression(&mut u.argument),
      js::Expression::StaticMemberExpression(m) if !m.optional => self.expression(&mut m.object),
      js::Expression::PrivateFieldExpression(m) if !m.optional => self.expression(&mut m.object),
      js::Expression::ComputedMemberExpression(m) if !m.optional => {
        let m = &mut **m;
        self.ordered(vec![&mut m.object, &mut m.expression])
      }
      js::Expression::BinaryExpression(bin) => {
        let bin = &mut **bin;
        self.ordered(vec![&mut bin.left, &mut bin.right])
      }
      js::Expression::LogicalExpression(l) if !holds_await(&l.right) => self.expression(&mut l.left),
      js::Expression::LogicalExpression(_) => self.short_circuit(e),
      js::Expression::ConditionalExpression(c) if !holds_await(&c.consequent) && !holds_await(&c.alternate) => self.expression(&mut c.test),
      js::Expression::ConditionalExpression(_) => self.chosen(e),
      js::Expression::SequenceExpression(seq) => self.ordered(seq.expressions.iter_mut().collect()),
      js::Expression::TemplateLiteral(t) => self.ordered(t.expressions.iter_mut().collect()),
      js::Expression::TaggedTemplateExpression(t) => {
        let t = &mut **t;
        let mut parts: Vec<&mut js::Expression<'a>> = vec![&mut t.tag];
        parts.extend(t.quasi.expressions.iter_mut());
        self.ordered(parts)
      }
      js::Expression::ArrayExpression(arr) => self.ordered(arr.elements.iter_mut().filter_map(element).collect()),
      js::Expression::ObjectExpression(obj) => {
        let mut parts: Vec<&mut js::Expression<'a>> = Vec::new();
        for property in obj.properties.iter_mut() {
          match property {
            js::ObjectPropertyKind::ObjectProperty(p) => {
              let p = &mut **p;
              p.shorthand = false;
              if let Some(key) = p.key.as_expression_mut() {
                parts.push(key);
              }
              parts.push(&mut p.value);
            }
            js::ObjectPropertyKind::MethodProperty(m) => {
              if let Some(key) = m.key.as_expression_mut() {
                parts.push(key);
              }
            }
            js::ObjectPropertyKind::SpreadProperty(spread) => parts.push(&mut spread.argument),
          }
        }
        self.ordered(parts)
      }
      js::Expression::CallExpression(call) if !call.optional => {
        let call = &mut **call;
        let mut parts: Vec<&mut js::Expression<'a>> = Vec::new();
        let receiver = match &call.callee {
          js::Expression::StaticMemberExpression(m) => !m.optional,
          js::Expression::ComputedMemberExpression(m) => !m.optional,
          _ => false,
        };
        if receiver {
          match &mut call.callee {
            js::Expression::StaticMemberExpression(m) => parts.push(&mut m.object),
            js::Expression::ComputedMemberExpression(m) => {
              let m = &mut **m;
              parts.push(&mut m.object);
              parts.push(&mut m.expression);
            }
            _ => {}
          }
        } else if !matches!(call.callee, js::Expression::Identifier(_)) {
          parts.push(&mut call.callee);
        }
        parts.extend(call.arguments.iter_mut().filter_map(argument));
        self.ordered(parts)
      }
      js::Expression::NewExpression(made) => {
        let made = &mut **made;
        let mut parts: Vec<&mut js::Expression<'a>> = vec![&mut made.callee];
        parts.extend(made.arguments.iter_mut().filter_map(argument));
        self.ordered(parts)
      }
      _ => {}
    }
  }

  /// Lifts each of `parts`, which JavaScript evaluates in this order. Each part before the last one holding an `await` is evaluated in front too, so it runs before that `await` as it did.
  fn ordered(&mut self, parts: Vec<&mut js::Expression<'a>>) {
    let Some(last) = parts.iter().rposition(|part| holds_await(part)) else { return };
    for (at, part) in parts.into_iter().enumerate() {
      if at > last {
        break;
      }
      self.expression(part);
      if at < last && !settled(self.desugar.scope, part) {
        self.held(part);
      }
    }
  }

  /// `left && right`, `left || right` or `left ?? right` whose right side awaits: `let $liftedN = left; if (…) { $liftedN = right; }` in front of the statement, the `if` testing what the operator tests. `e` is left reading `$liftedN`. The right side runs only where JavaScript runs it.
  fn short_circuit(&mut self, e: &mut js::Expression<'a>) {
    let js::Expression::LogicalExpression(logical) = e else { return };
    let logical = &mut **logical;
    let (span, operator) = (logical.span, logical.operator);
    self.expression(&mut logical.left);
    let name = self.desugar.name();
    let b = self.desugar.b;
    let ast = b.ast();
    let left = std::mem::replace(&mut logical.left, b.ident(&name, span));
    let right = std::mem::replace(&mut logical.right, b.ident(&name, span));
    self.declare(&name, Some(left), span);
    let read = self.read(&name, span);
    let test = match operator {
      js::LogicalOperator::And => read,
      js::LogicalOperator::Or => js::Expression::new_unary_expression(span, js::UnaryOperator::LogicalNot, read, &ast),
      js::LogicalOperator::Coalesce => b.binary(read, js::BinaryOperator::Equality, js::Expression::new_null_literal(span, &ast), span),
    };
    let then = self.branch(&name, right, span);
    self.before.push(js::Statement::new_if_statement(span, test, then, None, &ast));
    *e = self.read(&name, span);
  }

  /// `test ? a : b` with an `await` in a branch: `let $liftedN; if (test) { $liftedN = a; } else { $liftedN = b; }` in front of the statement and `e` left reading `$liftedN`.
  fn chosen(&mut self, e: &mut js::Expression<'a>) {
    let js::Expression::ConditionalExpression(cond) = e else { return };
    let cond = &mut **cond;
    let span = cond.span;
    self.expression(&mut cond.test);
    let name = self.desugar.name();
    let b = self.desugar.b;
    let test = std::mem::replace(&mut cond.test, b.ident(&name, span));
    let consequent = std::mem::replace(&mut cond.consequent, b.ident(&name, span));
    let alternate = std::mem::replace(&mut cond.alternate, b.ident(&name, span));
    self.declare(&name, None, span);
    let then = self.branch(&name, consequent, span);
    let otherwise = self.branch(&name, alternate, span);
    self.before.push(js::Statement::new_if_statement(span, test, then, Some(otherwise), &b.ast()));
    *e = self.read(&name, span);
  }

  /// A block that runs `value`'s `await`s and then writes `value` to `name`.
  fn branch(&mut self, name: &str, mut value: js::Expression<'a>, span: Span) -> js::Statement<'a> {
    let b = self.desugar.b;
    let ast = b.ast();
    let mut inner = Lift { desugar: &mut *self.desugar, before: Vec::new() };
    match &mut value {
      js::Expression::AwaitExpression(awaited) => inner.expression(&mut awaited.argument),
      js::Expression::ParenthesizedExpression(p) if matches!(p.expression, js::Expression::AwaitExpression(_)) => {
        if let js::Expression::AwaitExpression(awaited) = &mut p.expression {
          inner.expression(&mut awaited.argument);
        }
      }
      other => inner.expression(other),
    }
    let mut body = inner.before;
    let target = js::SimpleAssignmentTarget::new_assignment_target_identifier(span, b.str(name), &ast);
    if let js::SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = &target {
      self.desugar.scope.mark_top(id);
    }
    body.push(b.expr_stmt(js::Expression::new_assignment_expression(span, js::AssignmentOperator::Assign, js::AssignmentTarget::from(target), value, &ast)));
    b.block(body, span)
  }

  /// `let name = value;` in front of the statement, `let name;` with no value.
  fn declare(&mut self, name: &str, value: Option<js::Expression<'a>>, span: Span) {
    let b = self.desugar.b;
    let binding = b.binding(name, span);
    if let js::BindingPattern::BindingIdentifier(id) = &binding {
      self.desugar.scope.mark_top_binding(id);
    }
    let declarator = js::VariableDeclarator::new(span, binding, None, value, false, &b.ast());
    self.before.push(js::Statement::new_variable_declaration(span, js::VariableDeclarationKind::Let, b.vec([declarator]), false, &b.ast()));
  }

  fn read(&self, name: &str, span: Span) -> js::Expression<'a> {
    let reference = self.desugar.b.ident(name, span);
    if let js::Expression::Identifier(id) = &reference {
      self.desugar.scope.mark_top(id);
    }
    reference
  }

  /// Declares what `e` answers in front of the statement, `const $liftedN = e`, and leaves `e` reading it.
  fn held(&mut self, e: &mut js::Expression<'a>) {
    let span = e.span();
    let name = self.desugar.name();
    let b = self.desugar.b;
    let reference = b.ident(&name, span);
    if let js::Expression::Identifier(id) = &reference {
      self.desugar.scope.mark_top(id);
    }
    let value = std::mem::replace(e, reference);
    let declarator = js::VariableDeclarator::new(span, b.binding(&name, span), None, Some(value), false, &b.ast());
    self.before.push(js::Statement::new_variable_declaration(span, js::VariableDeclarationKind::Const, b.vec([declarator]), false, &b.ast()));
  }
}

/// A value nothing between its reading and an `await` can change: a literal, a name the build wrote or a standard global nothing binds, such as `JSON` or `Math`.
fn settled(scope: &Scope, e: &js::Expression) -> bool {
  match e {
    js::Expression::StringLiteral(_) | js::Expression::NumericLiteral(_) | js::Expression::BooleanLiteral(_) | js::Expression::NullLiteral(_) | js::Expression::BigIntLiteral(_) => true,
    js::Expression::TemplateLiteral(t) => t.expressions.is_empty(),
    js::Expression::Identifier(id) => id.name.starts_with("$lifted") || (scope.of(id) == crate::Ctxt::Unresolved && crate::lowerer::standard_global(id.name.as_str())),
    _ => false,
  }
}

fn element<'r, 'a>(element: &'r mut js::ArrayExpressionElement<'a>) -> Option<&'r mut js::Expression<'a>> {
  match element {
    js::ArrayExpressionElement::SpreadElement(spread) => Some(&mut spread.argument),
    js::ArrayExpressionElement::Elision(_) => None,
    element => element.as_expression_mut(),
  }
}

fn argument<'r, 'a>(argument: &'r mut js::Argument<'a>) -> Option<&'r mut js::Expression<'a>> {
  match argument {
    js::Argument::SpreadElement(spread) => Some(&mut spread.argument),
    argument => argument.as_expression_mut(),
  }
}

/// Where an `await` that stays nested sits, for the refusal: the right of `&&`, `||` or `??`, a branch of `?:` or an optional chain, else `None`.
pub(crate) fn unlifted(e: &js::Expression) -> Option<(Span, &'static str)> {
  struct Found(Option<(Span, &'static str)>);
  impl<'a> Visit<'a> for Found {
    fn visit_logical_expression(&mut self, l: &js::LogicalExpression<'a>) {
      if self.0.is_none() && holds_await(&l.right) {
        self.0 = Some((l.span, match l.operator {
          js::LogicalOperator::And => "an `await` on the right of `&&`, which runs only when the left is truthy; await it in a statement of its own inside an `if`",
          js::LogicalOperator::Or => "an `await` on the right of `||`, which runs only when the left is falsy; await it in a statement of its own inside an `if`",
          js::LogicalOperator::Coalesce => "an `await` on the right of `??`, which runs only when the left is null or undefined; await it in a statement of its own inside an `if`",
        }));
      }
      oxc_ast_visit::walk::walk_logical_expression(self, l);
    }
    fn visit_conditional_expression(&mut self, c: &js::ConditionalExpression<'a>) {
      if self.0.is_none() && (holds_await(&c.consequent) || holds_await(&c.alternate)) {
        self.0 = Some((c.span, "an `await` in a branch of `?`, which runs only when that branch is taken; await it in a statement of its own inside an `if`"));
      }
      oxc_ast_visit::walk::walk_conditional_expression(self, c);
    }
    fn visit_chain_expression(&mut self, chain: &js::ChainExpression<'a>) {
      if self.0.is_none() {
        let mut inside = Awaits(false);
        inside.visit_chain_expression(chain);
        if inside.0 {
          self.0 = Some((chain.span, "an `await` inside an optional chain, which runs only when the chain reaches it; await it in a statement of its own"));
        }
      }
    }
    fn visit_arrow_function_expression(&mut self, _: &js::ArrowFunctionExpression<'a>) {}
    fn visit_function(&mut self, _: &js::Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
  }
  let mut found = Found(None);
  found.visit_expression(e);
  found.0
}

#[cfg(test)]
mod tests {
  use super::*;

  fn desugared(source: &str) -> String {
    let arena = Allocator::default();
    let analysed = crate::scope::analyse(&arena, source, oxc_span::SourceType::ts());
    let mut program = analysed.program;
    desugar(&arena, &analysed.scope, &mut program);
    oxc_codegen::Codegen::new().build(&program).code.split_whitespace().collect::<Vec<_>>().join(" ")
  }

  #[test]
  fn what_is_evaluated_before_an_await_moves_out_first_and_what_after_stays() {
    let out = desugared("async function f() { const p = [a(), await b(), c()]; }");
    assert!(out.contains("const $lifted0 = a(); const $lifted1 = await b(); const p = [ $lifted0, $lifted1, c() ];"), "{out}");
  }

  #[test]
  fn a_method_call_keeps_its_receiver() {
    let out = desugared("async function f() { return o.m(await x()); }");
    assert!(out.contains("const $lifted0 = o; const $lifted1 = await x(); return $lifted0.m($lifted1);"), "{out}");
  }

  #[test]
  fn an_await_inside_a_returned_object_moves_out_and_a_shorthand_before_it_reads_its_value() {
    let out = desugared("async function f(v) { return { v, file: (await load(v)).file }; }");
    assert!(out.contains("const $lifted0 = v; const $lifted1 = await load(v); return { v: $lifted0, file: $lifted1.file };"), "{out}");
  }

  #[test]
  fn each_declarator_of_a_declaration_runs_in_order() {
    let out = desugared("async function f() { const a = g(), b = await h(); }");
    assert!(out.contains("const a = g(); const b = await h();"), "{out}");
  }

  #[test]
  fn an_await_in_a_function_it_defines_an_optional_chain_or_alone_stays_where_it_is() {
    for source in ["async function f() { const v = o?.m(await x()); }", "async function f() { const g = async () => [a(), await b()]; }", "async function f() { const v = await x(); }"] {
      assert!(!desugared(source).contains("$lifted"), "{source}");
    }
  }

  #[test]
  fn an_await_on_the_right_of_an_operator_runs_inside_an_if_on_the_left() {
    let and = desugared("async function f() { const v = c() && await x(); }");
    assert!(and.contains("let $lifted0 = c(); if ($lifted0) { $lifted0 = await x(); } const v = $lifted0;"), "{and}");
    let or = desugared("async function f() { const v = c || g(await x()); }");
    assert!(or.contains("let $lifted0 = c; if (!$lifted0) { const $lifted1 = await x(); $lifted0 = g($lifted1); } const v = $lifted0;"), "{or}");
    let coalesce = desugared("async function f() { return c ?? (await x()); }");
    assert!(coalesce.contains("let $lifted0 = c; if ($lifted0 == null) { $lifted0 = await x(); } return $lifted0;"), "{coalesce}");
  }

  #[test]
  fn an_await_in_a_branch_of_a_conditional_runs_inside_that_branch_of_an_if() {
    let out = desugared("async function f() { const v = c ? await x() : y(); }");
    assert!(out.contains("let $lifted0; if (c) { $lifted0 = await x(); } else { $lifted0 = y(); } const v = $lifted0;"), "{out}");
  }
}
