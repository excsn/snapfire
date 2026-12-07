//! `for (key in object)` read as the `for…of` over the object's keys it
//! stands for, so the lowerer meets one loop over a collection:
//! `for (key of Object.keys(object ?? {}))`. A key the object inherits from
//! its prototype is not visited.

use oxc_allocator::Allocator;
use oxc_ast::ast as js;
use oxc_ast_visit::VisitMut;
use oxc_span::GetSpan;

use crate::scope::Scope;
use crate::syntax::Build;

/// Rewrites every `for…in` into the `for…of` over its object's keys, in place.
pub(crate) fn desugar<'a>(arena: &'a Allocator, scope: &Scope, module: &mut js::Program<'a>) {
  Desugar { scope, b: Build::new(arena) }.visit_program(module);
}

struct Desugar<'s, 'a> {
  scope: &'s Scope,
  b: Build<'a>,
}

impl<'a> VisitMut<'a> for Desugar<'_, 'a> {
  fn visit_statement(&mut self, stmt: &mut js::Statement<'a>) {
    oxc_ast_visit::walk_mut::walk_statement(self, stmt);
    let js::Statement::ForInStatement(looped) = stmt else { return };
    let b = self.b;
    let ast = b.ast();
    let span = looped.right.span();
    let object = b.ident("Object", span);
    if let js::Expression::Identifier(id) = &object {
      self.scope.mark_unresolved(id);
    }
    let keys = js::Expression::new_static_member_expression(span, object, js::IdentifierName::new(span, b.str("keys"), &ast), false, &ast);
    let empty = js::Expression::new_object_expression(span, b.vec([]), &ast);
    let over = js::Expression::new_logical_expression(span, b.copy(&looped.right), js::LogicalOperator::Coalesce, empty, &ast);
    let right = js::Expression::new_call_expression(span, keys, None::<oxc_allocator::Box<'a, js::TSTypeParameterInstantiation<'a>>>, b.vec([js::Argument::from(over)]), false, &ast);
    *stmt = js::Statement::new_for_of_statement(looped.span, false, b.copy(&looped.left), right, b.copy(&looped.body), &ast);
  }
}
