//! A method in an object literal read as the function-valued field it is,
//! so the lowerer meets one shape of function in an object.

use oxc_allocator::{Allocator, TakeIn};
use oxc_ast::{ast as js, builder::AstBuilder};
use oxc_ast_visit::VisitMut;

/// Rewrites every `key() {}` and `async key() {}` in an object literal into `key: function () {}`, in place. A getter or a setter stays what it is.
pub(crate) fn desugar<'a>(arena: &'a Allocator, module: &mut js::Program<'a>) {
  Methods { ast: AstBuilder::new(arena) }.visit_program(module);
}

struct Methods<'a> {
  ast: AstBuilder<'a>,
}

impl<'a> VisitMut<'a> for Methods<'a> {
  fn visit_object_property_kind(&mut self, prop: &mut js::ObjectPropertyKind<'a>) {
    let method = matches!(prop, js::ObjectPropertyKind::MethodProperty(m) if m.kind == js::ObjectMethodKind::Method);
    if method && let js::ObjectPropertyKind::MethodProperty(method) = prop.take_in(&self.ast) {
      let method = method.unbox();
      *prop = js::ObjectPropertyKind::new_object_property(method.span, method.key, js::Expression::FunctionExpression(method.value), false, &self.ast);
    }
    oxc_ast_visit::walk_mut::walk_object_property_kind(self, prop);
  }
}
