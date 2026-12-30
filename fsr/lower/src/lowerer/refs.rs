//! Vue's refs outside a component's own script, where a composable makes them: an object holding its value, marked so a template finds the value under the name, as Vue unwraps a ref a setup hands its template.

use crate::*;

/// The key marking an object as a ref.
const MARK: &str = "$ref";

fn made_ref(value: Expr) -> Expr {
  Expr::Object(vec![Entry::Field("value".to_owned(), value), Entry::Field(MARK.to_owned(), Expr::Lit(Lit::Bool(true)))])
}

/// What a template reads from `value`: what it holds when it is a ref, else the value.
pub(crate) fn unwrapped(value: Expr) -> Expr {
  if matches!(value, Expr::Lit(_)) {
    return value;
  }
  let name = "$held".to_owned();
  let held = || Expr::Coalesce(Box::new(Expr::Var(name.clone())), Box::new(Expr::Object(Vec::new())));
  let read = Expr::Ternary(Box::new(held().field(MARK)), Box::new(held().field("value")), Box::new(Expr::Var(name.clone())));
  Expr::Apply { f: Box::new(Expr::Lambda { params: vec![name], body: Box::new(read) }), args: vec![value] }
}

impl Lowerer<'_> {
  /// A call of Vue's `name` as the server runs it: a ref made, a `computed` read once, a reactive object the object itself and what the browser alone runs nothing.
  pub(crate) fn vue_call(&mut self, name: &str, call: &js::CallExpression) -> Lowered<Option<Expr>> {
    let given = call.arguments.first().map(syntax::arg_expr);
    Ok(Some(match name {
      "ref" | "shallowRef" => made_ref(match given {
        Some(value) => unwrapped(self.expr(value)?),
        None => Expr::Lit(Lit::Undefined),
      }),
      "computed" => {
        let Some(getter) = given.map(strip_parens).filter(|getter| matches!(getter, js::Expression::ArrowFunctionExpression(_) | js::Expression::FunctionExpression(_))) else {
          return Err(self.residue(call.span, "`computed` of something other than a function"));
        };
        let getter = self.expr(getter)?;
        made_ref(Expr::Apply { f: Box::new(getter), args: Vec::new() })
      }
      "reactive" | "shallowReactive" | "readonly" | "unref" | "toValue" => {
        let Some(value) = given else { return Err(self.residue(call.span, format!("`{name}` without a value"))) };
        let value = self.expr(value)?;
        match name {
          "unref" | "toValue" => unwrapped(value),
          _ => value,
        }
      }
      "onMounted" | "onBeforeMount" | "onUnmounted" | "onBeforeUnmount" | "onUpdated" | "onBeforeUpdate" | "onActivated" | "onDeactivated" | "watch" | "watchEffect" | "watchPostEffect" | "watchSyncEffect" | "nextTick" => Expr::Handler(snapfire_fsr_ir::render::BROWSER_HANDLER),
      _ => return Ok(None),
    }))
  }
}
