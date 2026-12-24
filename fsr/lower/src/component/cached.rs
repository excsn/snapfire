//! `const f = cached(fn, policy)` at module level: the function lowered once,
//! the policy read off the call as a literal and `f` lowered as a function
//! that applies it through an [`Expr::Memo`] under its id.

use super::*;

const FIELDS: &str = "it takes `ttl`, `stale`, `tags` and `scope`";

impl ComponentSet {
  /// `name` in `file`, declared as `cached(call)`: the wrapping function, with the cached entry recorded.
  pub(super) fn cached_global(&mut self, file: &str, name: &str, parsed: &Parsed<'_>, call: &js::CallExpression<'_>) -> Result<Expr, LowerError> {
    let refuse = |span: Span, message: String| LowerError::Residue(parsed.residue(span, message));
    let [function, policy] = call.arguments.as_slice() else {
      return Err(refuse(call.span, "`cached` takes a function and its policy: `cached(async (...) => ..., { ttl: \"5m\" })`".to_owned()));
    };
    if matches!(function, js::Argument::SpreadElement(_)) || matches!(policy, js::Argument::SpreadElement(_)) {
      return Err(refuse(call.span, "`cached` takes a function and its policy, not a spread".to_owned()));
    }
    let policy = read_policy(parsed, crate::syntax::arg_expr(policy))?;
    let function = self.lower_global(file, Global::Const(crate::syntax::arg_expr(function)))?;
    let params = match &function {
      Expr::Lambda { params, .. } => params.clone(),
      Expr::Fix { f, .. } => match &**f {
        Expr::Lambda { params, .. } => params.clone(),
        _ => return Err(refuse(call.span, "the first argument of `cached` is a function".to_owned())),
      },
      _ => return Err(refuse(call.span, "the first argument of `cached` is a function the module declares or one written in place".to_owned())),
    };
    if params.iter().any(|param| param.starts_with("...")) {
      return Err(refuse(call.span, "a `cached` function takes named parameters, not a rest parameter, so each argument is part of its key".to_owned()));
    }
    let id = snapfire_fsr_core::FunctionId::new(file, name, snapfire_fsr_ir::function_fingerprint(&function, &self.consts));
    let wrapper = Expr::Lambda {
      params: params.clone(),
      body: Box::new(Expr::Memo { id: id.to_string(), f: Box::new(function.clone()), args: params.into_iter().map(Expr::Var).collect() }),
    };
    if !self.functions.contains(&id) {
      self.functions.push(id.clone());
    }
    if !self.cached.iter().any(|entry| entry.id == id) {
      self.cached.push(crate::CachedFunction { id, policy, function });
    }
    Ok(wrapper)
  }
}

/// The literal policy a `cached` call names, checked the way a contract method's cache is.
fn read_policy(parsed: &Parsed<'_>, policy: &js::Expression<'_>) -> Result<snapfire_fsr_runtime::CachePolicy, LowerError> {
  let refuse = |span: Span, message: String| LowerError::Residue(parsed.residue(span, message));
  let js::Expression::ObjectExpression(object) = crate::strip_parens(policy) else {
    return Err(refuse(policy.span(), "a `cached` policy is an object literal the build reads, `{ ttl: \"5m\", tags: [\"catalog\"] }`, not a value it would have to run".to_owned()));
  };
  let mut ttl = None;
  let mut stale = None;
  let mut tags = Vec::new();
  let mut scope = snapfire_fsr_runtime::CacheScope::Private;
  for property in &object.properties {
    let js::ObjectPropertyKind::ObjectProperty(property) = property else {
      return Err(refuse(property.span(), format!("a spread in a `cached` policy; {FIELDS} written out")));
    };
    let field = match &property.key {
      js::PropertyKey::StaticIdentifier(id) => id.name.to_string(),
      js::PropertyKey::StaticStringLiteral(s) | js::PropertyKey::StringLiteral(s) => crate::lossy(s.value),
      other => return Err(refuse(other.span(), format!("a computed field in a `cached` policy; {FIELDS}"))),
    };
    let text = |value: &js::Expression<'_>| literal_text(value).ok_or_else(|| refuse(value.span(), format!("`{field}` in a `cached` policy is a string literal")));
    match field.as_str() {
      "ttl" => ttl = Some(text(&property.value)?),
      "stale" => stale = Some(text(&property.value)?),
      "scope" => {
        scope = match text(&property.value)?.as_str() {
          "shared" => snapfire_fsr_runtime::CacheScope::Shared,
          "subject" => snapfire_fsr_runtime::CacheScope::Subject,
          other => return Err(refuse(property.value.span(), format!("`scope` in a `cached` policy is \"shared\" or \"subject\", not \"{other}\""))),
        }
      }
      "tags" => {
        let js::Expression::ArrayExpression(array) = crate::strip_parens(&property.value) else {
          return Err(refuse(property.value.span(), "`tags` in a `cached` policy is an array of string literals".to_owned()));
        };
        for element in &array.elements {
          let tag = element.as_expression().and_then(literal_text).ok_or_else(|| refuse(element.span(), "`tags` in a `cached` policy is an array of string literals".to_owned()))?;
          tags.push(tag);
        }
      }
      other => return Err(refuse(property.key.span(), format!("`{other}` is not a field of a `cached` policy; {FIELDS}"))),
    }
  }
  let Some(ttl) = ttl else {
    return Err(refuse(object.span, "a `cached` policy names its `ttl`, `{ ttl: \"5m\" }`".to_owned()));
  };
  snapfire_fsr_runtime::CachePolicy::parse(&ttl, stale.as_deref(), tags, scope).map_err(|e| refuse(object.span, format!("a `cached` policy: {e}")))
}

/// A string literal or a template with nothing interpolated.
fn literal_text(value: &js::Expression<'_>) -> Option<String> {
  match crate::strip_parens(value) {
    js::Expression::StringLiteral(s) => Some(crate::lossy(s.value)),
    js::Expression::TemplateLiteral(t) if t.expressions.is_empty() => t.quasis.first().map(crate::quasi_text),
    _ => None,
  }
}
