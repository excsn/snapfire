//! Svelte stores on the server, where a store is the value it holds. One built around another, `{ subscribe, increment }`, holds that value under its `subscribe`, where `$name` finds it.

use oxc_ast_visit::Visit;

use crate::*;

/// The key the object standing for a store's `subscribe` holds its value under, in an array so an `undefined` value is told from none.
const HELD: &str = "$store";

/// The fields of a spring store, each with what `svelte/motion` starts it at.
pub(crate) const SPRING_FIELDS: [(&str, f64); 3] = [("stiffness", 0.15), ("damping", 0.8), ("precision", 0.01)];

fn subscribe_of(value: Expr) -> Expr {
  Expr::Object(vec![Entry::Field(HELD.to_owned(), Expr::Array(vec![Entry::Item(value)]))])
}

/// What `$name` reads from `store`: the value under its `subscribe` when it is an object built around a store, itself when it is the value already.
pub(crate) fn store_value(store: Expr) -> Expr {
  if matches!(store, Expr::Lit(_)) {
    return store;
  }
  let name = "$held".to_owned();
  let held = || Expr::Field(Box::new(or_empty(Expr::Field(Box::new(or_empty(Expr::Var(name.clone()))), "subscribe".to_owned()))), HELD.to_owned());
  let read = Expr::Ternary(Box::new(held()), Box::new(Expr::Index(Box::new(held()), Box::new(Expr::Lit(Lit::Int(0))))), Box::new(Expr::Var(name.clone())));
  Expr::Apply { f: Box::new(Expr::Lambda { params: vec![name], body: Box::new(read) }), args: vec![store] }
}

fn or_empty(value: Expr) -> Expr {
  Expr::Coalesce(Box::new(value), Box::new(Expr::Object(Vec::new())))
}

struct Declared<'n> {
  meanings: &'n crate::meaning::Meanings,
  /// Where a call starts that a declarator takes apart, `const { subscribe } = writable(0)`.
  opened: Option<u32>,
  /// The name a declarator binds to a store.
  name: Option<&'n str>,
  found: bool,
}

impl<'a> Visit<'a> for Declared<'_> {
  fn visit_variable_declarator(&mut self, decl: &js::VariableDeclarator<'a>) {
    if let Some(js::Expression::CallExpression(call)) = decl.init.as_ref().map(strip_parens) {
      match &decl.id {
        js::BindingPattern::ObjectPattern(_) => self.found |= self.opened == Some(call.span.start),
        js::BindingPattern::BindingIdentifier(id) => self.found |= self.name == Some(id.name.as_str()) && matches!(self.meanings.of_expr(&call.callee), Some(meaning::Meaning::Library(meaning::Construct::SvelteStore(_)))),
        _ => {}
      }
    }
    oxc_ast_visit::walk::walk_variable_declarator(self, decl);
  }
}

impl Lowerer<'_> {
  /// A spring's fields under `options`, each as given or as it starts.
  pub(crate) fn spring_fields(&mut self, options: Option<&js::Expression>) -> Lowered<Vec<(&'static str, Expr)>> {
    let options = options.map(|options| self.expr(options)).transpose()?;
    Ok(
      SPRING_FIELDS
        .iter()
        .map(|(name, start)| {
          let start = Expr::Lit(Lit::Float(*start));
          (*name, match &options {
            Some(options) => Expr::Coalesce(Box::new(Expr::Field(Box::new(options.clone()), (*name).to_owned())), Box::new(start)),
            None => start,
          })
        })
        .collect(),
    )
  }

  /// The store `call` makes, holding `value`: the value itself or, where a declarator takes the store apart, an object with its `subscribe` and the functions that write it, which only the browser calls.
  pub(crate) fn made_store(&self, call: &js::CallExpression, value: Expr) -> Expr {
    let Some(meanings) = &self.meanings else { return value };
    let mut declared = Declared { meanings, opened: Some(call.span.start), name: None, found: false };
    declared.visit_program(&self.parsed.program);
    if !declared.found {
      return value;
    }
    let browser = |name: &str| Entry::Field(name.to_owned(), Expr::Handler(snapfire_fsr_ir::render::BROWSER_HANDLER));
    Expr::Object(vec![Entry::Field("subscribe".to_owned(), subscribe_of(value)), browser("set"), browser("update")])
  }

  /// `inner.subscribe` handed on as a value, for a name declared as a call of `svelte/store`.
  pub(crate) fn store_subscribe(&mut self, id: &js::IdentifierReference) -> Lowered<Option<Expr>> {
    let Some(meanings) = &self.meanings else { return Ok(None) };
    let mut declared = Declared { meanings, opened: None, name: Some(id.name.as_str()), found: false };
    declared.visit_program(&self.parsed.program);
    if !declared.found {
      return Ok(None);
    }
    let value = self.ident(id)?;
    Ok(Some(subscribe_of(store_value(value))))
  }
}
