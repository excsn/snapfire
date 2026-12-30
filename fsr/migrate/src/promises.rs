//! A promise chain in an async function, `await p.then(f).catch(g)`, written with `await`: `then(f)` calls `f` with the awaited value, `catch(g)` is a `try` whose `catch` calls `g` with what was thrown and `finally(h)` is a `try` whose `finally` awaits `h()`. Each callback is bound to a name first, so the build calls it as a named function. A chain that is a statement of its own, `p.then(f).catch(g);`, is written the same way inside an async function called in place, with an arrow written out at the call run as its own statements. Any other chain is left as written with a note: one the pass cannot write and one outside an async function that is not a statement.

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Argument, Expression, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};

use crate::edit::Edits;
use crate::syntax::{is_script, parse, Parsed};
use crate::{Pass, Report, Tree};

/// For a web application: an effect and an event handler run in the browser alone, so a chain in one stays as written.
pub(crate) fn passes() -> Vec<Box<dyn Pass>> {
  vec![Box::new(Promises { browser: true })]
}

/// For a terminal application, which the build lowers whole, its effects included.
pub(crate) fn terminal_passes() -> Vec<Box<dyn Pass>> {
  vec![Box::new(Promises { browser: false })]
}

struct Promises {
  browser: bool,
}

impl Pass for Promises {
  fn name(&self) -> &'static str {
    "promises"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let paths: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    for path in paths {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains(".then(") && !text.contains(".catch(") && !text.contains(".finally(") {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      // The browser runs a chain as it is written.
      if parsed.program.directives.iter().any(|directive| directive.directive == "use client") {
        continue;
      }
      let mut walker = Walker { browser: self.browser, typed: !matches!(path.rsplit('.').next(), Some("js" | "jsx" | "mjs")), parsed: &parsed, text: &text, asyncs: Vec::new(), edits: Edits::default(), notes: Vec::new(), names: 0, written: Vec::new() };
      walker.visit_program(&parsed.program);
      for (line, message) in walker.notes {
        report.note(&path, line, message);
      }
      if !walker.edits.is_empty() {
        tree.insert(path.clone(), walker.edits.apply(&text));
      }
    }
  }
}

/// Where a chain's value goes.
enum Sink {
  /// `const x = ...` or `let x = ...`: the keyword and the binding as written.
  Declare(String, String),
  /// `x = ...`.
  Assign(String),
  Return,
  /// `await ...;`, the value dropped.
  Drop,
}

/// One link of a chain: `then`, `catch` or `finally` and its callback as written.
struct Link {
  method: &'static str,
  callback: Option<String>,
  /// The callback's statements, when it is an arrow whose statements can stand where it would be called.
  inline: Option<Inline>,
}

/// An arrow callback written in place, with at most one parameter and a block: its parameter as written, the parameter's name and type when it is a name. Then its statements, a line each. `returns` says whether one of them is a `return`.
struct Inline {
  binding: Option<String>,
  name: Option<String>,
  ty: Option<String>,
  body: Vec<String>,
  returns: bool,
}

struct Walker<'p, 'a> {
  /// Whether an effect and an event handler run in the browser alone.
  browser: bool,
  /// Whether the file takes type annotations.
  typed: bool,
  parsed: &'p Parsed<'a>,
  text: &'p str,
  /// Whether each function the walk is inside is async, innermost last.
  asyncs: Vec<bool>,
  edits: Edits,
  notes: Vec<(usize, String)>,
  names: usize,
  /// The spans of the chains this pass wrote, so the walk notes only the ones it left.
  written: Vec<Span>,
}

impl<'a> Walker<'_, 'a> {
  fn source(&self, span: Span) -> &str {
    &self.text[self.parsed.range(span)]
  }

  fn fresh(&mut self, stem: &str) -> String {
    self.names += 1;
    format!("{stem}{}", self.names)
  }

  /// The links of `e` from the innermost out and the expression they hang from, when `e` is a call of `then`, `catch` or `finally`. `None` for a call of another shape, a `then` with a rejection handler among them.
  fn chain<'e>(&self, mut e: &'e Expression<'a>) -> Option<Result<(&'e Expression<'a>, Vec<Link>), String>> {
    let mut links = Vec::new();
    loop {
      let Expression::CallExpression(call) = e.without_parentheses() else { break };
      let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else { break };
      let method = match member.property.name.as_str() {
        "then" => "then",
        "catch" => "catch",
        "finally" => "finally",
        _ => break,
      };
      if call.arguments.iter().any(|a| matches!(a, Argument::SpreadElement(_))) {
        return Some(Err(format!("`.{method}()` with a spread argument")));
      }
      if method == "then" && call.arguments.len() > 1 {
        return Some(Err("`.then()` with a rejection handler; write it as `.then(f).catch(g)` if that is what it means".to_owned()));
      }
      let callback = call.arguments.first().map(|a| self.source(a.span()).to_owned());
      let inline = call.arguments.first().and_then(|a| a.as_expression()).and_then(|e| self.inline(e));
      links.push(Link { method, callback, inline });
      e = &member.object;
    }
    if links.is_empty() {
      return None;
    }
    links.reverse();
    Some(Ok((e, links)))
  }

  /// `e` as an [`Inline`], when it is one.
  fn inline(&self, e: &Expression<'a>) -> Option<Inline> {
    struct Returns(bool);
    impl<'a> Visit<'a> for Returns {
      fn visit_return_statement(&mut self, _: &js::ReturnStatement<'a>) {
        self.0 = true;
      }
      fn visit_function(&mut self, _: &js::Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
      fn visit_arrow_function_expression(&mut self, _: &js::ArrowFunctionExpression<'a>) {}
    }
    let Expression::ArrowFunctionExpression(arrow) = e.without_parentheses() else { return None };
    let js::ArrowFunctionBody::FunctionBody(block) = &arrow.body else { return None };
    if arrow.params.items.len() > 1 || arrow.params.rest.is_some() {
      return None;
    }
    let mut returns = Returns(false);
    block.statements.iter().for_each(|stmt| returns.visit_statement(stmt));
    let param = arrow.params.items.first();
    if param.is_some_and(|p| p.initializer.is_some()) {
      return None;
    }
    let mut body = Vec::new();
    for stmt in &block.statements {
      let start = self.parsed.range(stmt.span()).start;
      let line_start = self.text[..start].rfind('\n').map_or(0, |i| i + 1);
      let indent = start - line_start;
      for (at, line) in self.source(stmt.span()).lines().enumerate() {
        let kept = line.len() - line.trim_start().len();
        body.push(if at == 0 { line.to_owned() } else { line[kept.min(indent)..].to_owned() });
      }
    }
    Some(Inline {
      binding: param.map(|p| self.source(p.span).to_owned()),
      name: param.and_then(|p| match &p.pattern {
        js::BindingPattern::BindingIdentifier(id) => Some(id.name.to_string()),
        _ => None,
      }),
      ty: param.and_then(|p| p.type_annotation.as_ref()).map(|ty| self.source(ty.type_annotation.span()).to_owned()),
      body,
      returns: returns.0,
    })
  }

  /// The statements of a chain that is a statement of its own, `base.then(…)…`, each `then` in turn with a `catch` and a `finally` after them as a `try`: an arrow written in place runs as its own statements and a named callback is called. A `return` ends the function the statements stand in, which is what it does to the chain only in the last `then` and in a `catch`, so an arrow that returns anywhere else is not written in place. `None` for a chain of another shape, which [`Self::written`] writes with each callback bound to a name.
  fn floating(&mut self, base: &str, links: &[Link]) -> Option<Vec<String>> {
    let plain = |callback: &str| callback.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$' || c == '.');
    let block = |tried: Vec<String>, clause: &str, handled: Vec<String>| -> Vec<String> {
      let mut out = vec!["try {".to_owned()];
      out.extend(tried.into_iter().map(|line| format!("  {line}")));
      out.push(format!("}} {clause} {{"));
      out.extend(handled.into_iter().map(|line| format!("  {line}")));
      out.push("}".to_owned());
      out
    };
    let thens = links.iter().take_while(|link| link.method == "then").count();
    let (catch, finally) = match &links[thens..] {
      [] => (None, None),
      [only] if only.method == "catch" => (Some(only), None),
      [only] => (None, Some(only)),
      [first, second] if first.method == "catch" && second.method == "finally" => (Some(first), Some(second)),
      _ => return None,
    };
    let mut lines = Vec::new();
    let mut value = Some(format!("await {base}"));
    for (at, link) in links[..thens].iter().enumerate() {
      match (link.inline.as_ref().filter(|inline| !inline.returns || at + 1 == thens), &link.callback) {
        (Some(inline), _) => {
          let held = value.take().unwrap_or_else(|| "undefined".to_owned());
          match &inline.binding {
            Some(binding) => lines.push(format!("const {binding} = {held};")),
            None if held != "undefined" => lines.push(format!("{held};")),
            None => {}
          }
          lines.extend(inline.body.iter().cloned());
        }
        (None, Some(callback)) if plain(callback) => value = Some(format!("await {callback}({})", value.take().unwrap_or_else(|| "undefined".to_owned()))),
        (None, Some(_)) => return None,
        (None, None) => {}
      }
    }
    if let Some(value) = value {
      lines.push(format!("{value};"));
    }
    if let Some(link) = catch {
      let (clause, handled) = match (&link.inline, &link.callback) {
        (Some(Inline { binding: None, body, .. }), _) => ("catch".to_owned(), body.clone()),
        (Some(Inline { name: Some(name), ty: None, body, .. }), _) => (if self.typed { format!("catch ({name}: any)") } else { format!("catch ({name})") }, body.clone()),
        (Some(Inline { name: Some(name), ty: Some(ty), body, .. }), _) => {
          let caught = self.fresh("$caught");
          (format!("catch ({caught})"), std::iter::once(format!("const {name} = {caught} as {ty};")).chain(body.iter().cloned()).collect())
        }
        (None, Some(callback)) if plain(callback) => {
          let caught = self.fresh("$caught");
          (format!("catch ({caught})"), vec![format!("await {callback}({caught});")])
        }
        (None, None) => ("catch".to_owned(), Vec::new()),
        _ => return None,
      };
      lines = block(lines, &clause, handled);
    }
    if let Some(link) = finally {
      let handled = match (&link.inline, &link.callback) {
        (Some(Inline { binding: None, body, returns: false, .. }), _) => body.clone(),
        (None, Some(callback)) if plain(callback) => vec![format!("await {callback}();")],
        (None, None) => Vec::new(),
        _ => return None,
      };
      lines = block(lines, "finally", handled);
    }
    Some(lines)
  }

  /// `callback` bound to a fresh name in `lines`, the name returned. A name as written is used as it is.
  fn named(&mut self, callback: &str, lines: &mut Vec<String>) -> String {
    let plain = callback.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$' || c == '.');
    if plain {
      return callback.to_owned();
    }
    let name = self.fresh("$then");
    lines.push(format!("const {name} = {callback};"));
    name
  }

  /// The statements that put the chain's value in `sink`: `value` is the expression the links hang from, already awaited.
  fn written(&mut self, value: String, links: &[Link], sink: &Sink, lines: &mut Vec<String>, indent: &str) {
    let last = links.iter().rposition(|l| l.method != "then");
    let (inner, outer) = match last {
      Some(at) => links.split_at(at + 1),
      None => (&links[..0], links),
    };
    let mut value = value;
    if let Some((settle, before)) = inner.split_last() {
      let held = self.fresh("$settled");
      lines.push(format!("let {held};"));
      let mut tried = Vec::new();
      self.written(value, before, &Sink::Assign(held.clone()), &mut tried, &format!("{indent}  "));
      let mut handled = Vec::new();
      let clause = match (settle.method, &settle.callback) {
        ("catch", Some(callback)) => {
          let f = self.named(callback, lines);
          let caught = self.fresh("$caught");
          handled.push(format!("{held} = await {f}({caught});"));
          format!("catch ({caught})")
        }
        ("catch", None) => {
          handled.push(format!("{held} = undefined;"));
          "catch".to_owned()
        }
        (_, Some(callback)) => {
          let f = self.named(callback, lines);
          handled.push(format!("await {f}();"));
          "finally".to_owned()
        }
        (_, None) => "finally".to_owned(),
      };
      let inner_indent = format!("{indent}  ");
      lines.push(format!("try {{\n{}\n{indent}}} {clause} {{\n{}\n{indent}}}", tried.iter().map(|l| format!("{inner_indent}{l}")).collect::<Vec<_>>().join("\n"), handled.iter().map(|l| format!("{inner_indent}{l}")).collect::<Vec<_>>().join("\n")));
      value = held;
    }
    for link in outer {
      match &link.callback {
        Some(callback) => {
          let f = self.named(callback, lines);
          value = format!("await {f}({value})");
        }
        None => {}
      }
    }
    lines.push(match sink {
      Sink::Declare(keyword, binding) => format!("{keyword} {binding} = {value};"),
      Sink::Assign(name) => format!("{name} = {value};"),
      Sink::Return => format!("return {value};"),
      Sink::Drop => format!("{value};"),
    });
  }

  /// A chain that is a statement of its own, `p.then(f).catch(g);` or the same under `void`, written as an async function called in place that awaits it.
  fn floating_statement(&mut self, stmt: &Statement<'a>) -> Option<()> {
    let Statement::ExpressionStatement(only) = stmt else { return None };
    let expr = match only.expression.without_parentheses() {
      Expression::UnaryExpression(unary) if unary.operator == js::UnaryOperator::Void => unary.argument.without_parentheses(),
      other => other,
    };
    if !matches!(expr, Expression::CallExpression(_)) {
      return None;
    }
    let (base, links) = match self.chain(expr)? {
      Ok(found) => found,
      Err(why) => {
        self.notes.push((self.parsed.line(expr.span()), format!("{why}, so `fsr migrate` leaves this promise chain as written")));
        self.written.push(expr.span());
        return None;
      }
    };
    let indent = {
      let start = self.parsed.range(stmt.span()).start;
      let line_start = self.text[..start].rfind('\n').map_or(0, |i| i + 1);
      self.text[line_start..start].chars().take_while(|c| c.is_whitespace()).collect::<String>()
    };
    let inner = format!("{indent}  ");
    let base = self.source(base.span()).to_owned();
    let lines = match self.floating(&base, &links) {
      Some(lines) => lines,
      None => {
        let mut lines = Vec::new();
        self.written(format!("await {base}"), &links, &Sink::Drop, &mut lines, &inner);
        lines
      }
    };
    self.edits.replace(self.parsed.range(stmt.span()), format!("void (async () => {{\n{inner}{}\n{indent}}})();", lines.join(&format!("\n{inner}"))));
    self.written.push(expr.span());
    Some(())
  }

  /// The statement `stmt` rewritten when it awaits or returns a chain the pass can write.
  fn statement(&mut self, stmt: &Statement<'a>) -> Option<()> {
    let (expr, sink) = match stmt {
      Statement::VariableDeclaration(decl) if decl.declarations.len() == 1 => {
        let d = &decl.declarations[0];
        let Some(Expression::AwaitExpression(a)) = d.init.as_ref().map(|e| e.without_parentheses()) else { return None };
        let keyword = if decl.kind == js::VariableDeclarationKind::Const { "const" } else { "let" };
        (&a.argument, Sink::Declare(keyword.to_owned(), self.source(d.id.span()).to_owned()))
      }
      Statement::ExpressionStatement(s) => match s.expression.without_parentheses() {
        Expression::AwaitExpression(a) => (&a.argument, Sink::Drop),
        Expression::AssignmentExpression(assign) if assign.operator == js::AssignmentOperator::Assign => {
          let Expression::AwaitExpression(a) = assign.right.without_parentheses() else { return None };
          (&a.argument, Sink::Assign(self.source(assign.left.span()).to_owned()))
        }
        _ => return None,
      },
      Statement::ReturnStatement(r) => match r.argument.as_ref()?.without_parentheses() {
        Expression::AwaitExpression(a) => (&a.argument, Sink::Return),
        other => (other, Sink::Return),
      },
      _ => return None,
    };
    let (base, links) = match self.chain(expr)? {
      Ok(found) => found,
      Err(why) => {
        self.notes.push((self.parsed.line(expr.span()), format!("{why}, so `fsr migrate` leaves this promise chain as written")));
        self.written.push(expr.span());
        return None;
      }
    };
    let indent = {
      let start = self.parsed.range(stmt.span()).start;
      let line_start = self.text[..start].rfind('\n').map_or(0, |i| i + 1);
      self.text[line_start..start].chars().take_while(|c| c.is_whitespace()).collect::<String>()
    };
    let mut lines = Vec::new();
    let value = format!("await {}", self.source(base.span()));
    self.written(value, &links, &sink, &mut lines, &indent);
    let joined = lines.join(&format!("\n{indent}"));
    self.edits.replace(self.parsed.range(stmt.span()), joined);
    self.written.push(expr.span());
    Some(())
  }
}

impl<'a> Visit<'a> for Walker<'_, 'a> {
  fn visit_function(&mut self, f: &js::Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
    self.asyncs.push(f.r#async);
    walk::walk_function(self, f, flags);
    self.asyncs.pop();
  }

  fn visit_arrow_function_expression(&mut self, f: &js::ArrowFunctionExpression<'a>) {
    self.asyncs.push(f.r#async);
    walk::walk_arrow_function_expression(self, f);
    self.asyncs.pop();
  }

  fn visit_statement(&mut self, stmt: &Statement<'a>) {
    if self.floating_statement(stmt).is_some() {
      return;
    }
    if self.asyncs.last() == Some(&true) && self.statement(stmt).is_some() {
      return;
    }
    walk::walk_statement(self, stmt);
  }

  fn visit_jsx_attribute(&mut self, attribute: &js::JSXAttribute<'a>) {
    let handler = matches!(&attribute.name, js::JSXAttributeName::Identifier(name) if name.name.strip_prefix("on").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase())));
    if !(self.browser && handler) {
      walk::walk_jsx_attribute(self, attribute);
    }
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    let callee = match call.callee.without_parentheses() {
      Expression::Identifier(id) => id.name.as_str(),
      Expression::StaticMemberExpression(member) => member.property.name.as_str(),
      _ => "",
    };
    if self.browser && matches!(callee, "useEffect" | "useLayoutEffect" | "useInsertionEffect") {
      return;
    }
    if let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() {
      let method = member.property.name.as_str();
      let promise = matches!(method, "then" | "catch" | "finally") && call.arguments.len() <= 2;
      if promise && !self.written.iter().any(|s| s.start <= call.span.start && call.span.end <= s.end) {
        let why = if self.asyncs.last() == Some(&true) { "a promise chain that is not awaited or returned whole" } else { "a promise chain outside an async function" };
        self.notes.push((self.parsed.line(call.span), format!("{why}: `fsr migrate` leaves `.{method}()` as written; code the server runs takes `await` instead, while the browser runs it as it is")));
        self.written.push(call.span);
      }
    }
    walk::walk_call_expression(self, call);
  }
}
