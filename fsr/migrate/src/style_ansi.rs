//! `chalk` written as `styleAnsi` and `ansiStyle` of `@snapfire/fsr/terminal`. A chain called on text, `chalk.bold.red(text)`, is `styleAnsi(text, { bold: true, color: "red" })`. A chain held as a value is the style itself, an object. A name chosen as the page runs, `chalk[name]`, is `ansiStyle(name)`. A member FSR has no style for is left as written with a note. The file then keeps its `chalk` import.

use std::collections::BTreeSet;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, AssignmentTarget, BindingPattern, Expression, ImportDeclarationSpecifier, Statement, TSType, TSTypeQueryExprName};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
use snapfire_fsr_lower::terminal::ansi_style_named;

use crate::edit::Edits;
use crate::syntax::{import_specifiers, is_script, parse, Parsed};
use crate::{Pass, Report, Tree};

const PACKAGE: &str = "chalk";
const STYLE: &str = "styleAnsi";
const NAMED: &str = "ansiStyle";

pub(crate) struct StyleAnsi;

impl Pass for StyleAnsi {
  fn name(&self) -> &'static str {
    "chalk styles"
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
      let Some((local, import)) = imported(&parsed) else { continue };
      let mut held = Held { local: &local, vars: BTreeSet::new(), parsed: &parsed, text: &text };
      let mut finder = Vars { held: &mut held };
      finder.visit_program(&parsed.program);
      let mut uses = Uses { held: &held, edits: Edits::default(), used: BTreeSet::new(), left: false, notes: Vec::new() };
      uses.visit_program(&parsed.program);
      let Uses { mut edits, used, left, notes, .. } = uses;
      for (line, message) in notes {
        report.note(&path, line, message);
      }
      let names: Vec<&str> = used.into_iter().collect();
      let fsr = format!("import {{ {} }} from \"@snapfire/fsr/terminal\";", names.join(", "));
      let import = parsed.range(import);
      match (left, names.is_empty()) {
        (true, true) => continue,
        (true, false) => edits.replace(import.end..import.end, format!("\n{fsr}")),
        (false, true) => edits.replace(import, ""),
        (false, false) => edits.replace(import, fsr),
      }
      tree.insert(path, edits.apply(&text));
    }
  }
}

/// The name `chalk` is imported under by default and the import that does it.
fn imported(parsed: &Parsed) -> Option<(String, Span)> {
  parsed.body().iter().find_map(|item| {
    let Statement::ImportDeclaration(import) = item else { return None };
    if import.source.value != PACKAGE {
      return None;
    }
    let [ImportDeclarationSpecifier::ImportDefaultSpecifier(d)] = import_specifiers(import) else { return None };
    Some((d.local.name.to_string(), import.span))
  })
}

/// A chalk value as the style it is. It is an object of the keys it sets, spread over another style when it starts from one. A name chosen as the page runs makes it an expression that answers a style.
enum Form {
  Object { over: Option<String>, entries: Vec<(&'static str, String)> },
  Answered(String),
}

impl Form {
  fn with(self, key: &'static str, value: String) -> Form {
    let (over, mut entries) = match self {
      Form::Object { over, entries } => (over, entries),
      Form::Answered(expr) => (Some(expr), Vec::new()),
    };
    match entries.iter_mut().find(|(held, _)| *held == key) {
      Some((_, held)) => *held = value,
      None => entries.push((key, value)),
    }
    Form::Object { over, entries }
  }

  fn written(&self) -> String {
    match self {
      Form::Answered(expr) => expr.clone(),
      Form::Object { over: Some(over), entries } if entries.is_empty() => over.clone(),
      Form::Object { over, entries } => {
        let fields: Vec<String> = over.iter().map(|over| format!("...{over}")).chain(entries.iter().map(|(key, value)| format!("{key}: {value}"))).collect();
        if fields.is_empty() { "{}".to_owned() } else { format!("{{ {} }}", fields.join(", ")) }
      }
    }
  }
}

/// What a file holds of chalk: the name it is imported under and the variables that hold a chalk value.
struct Held<'s, 'a> {
  local: &'s str,
  vars: BTreeSet<String>,
  parsed: &'s Parsed<'a>,
  text: &'s str,
}

/// `e` without the parentheses and type assertions around it.
fn bare<'b, 'a>(e: &'b Expression<'a>) -> &'b Expression<'a> {
  match e {
    Expression::ParenthesizedExpression(p) => bare(&p.expression),
    Expression::TSAsExpression(t) => bare(&t.expression),
    Expression::TSSatisfiesExpression(t) => bare(&t.expression),
    Expression::TSNonNullExpression(t) => bare(&t.expression),
    Expression::TSTypeAssertion(t) => bare(&t.expression),
    other => other,
  }
}

impl<'a> Held<'_, 'a> {
  fn source(&self, span: Span) -> &str {
    &self.text[self.parsed.range(span)]
  }

  /// `e` as a style when it is a chalk value: `None` for anything else, the member FSR has no style for when it holds one.
  fn form(&self, e: &Expression<'a>) -> Option<Result<Form, (Span, String)>> {
    let refused = |span: Span, name: &str| Some(Err((span, name.to_owned())));
    match bare(e) {
      Expression::Identifier(id) if id.name == self.local => Some(Ok(Form::Object { over: None, entries: Vec::new() })),
      Expression::Identifier(id) if self.vars.contains(id.name.as_str()) => Some(Ok(Form::Object { over: Some(id.name.to_string()), entries: Vec::new() })),
      Expression::StaticMemberExpression(m) => {
        let base = match self.form(&m.object)? {
          Ok(base) => base,
          Err(why) => return Some(Err(why)),
        };
        match ansi_style_named(m.property.name.as_str()) {
          Some((key, color)) => Some(Ok(base.with(key, color.map_or("true".to_owned(), |color| format!("\"{color}\""))))),
          None => refused(m.property.span, m.property.name.as_str()),
        }
      }
      Expression::ComputedMemberExpression(m) => {
        let base = match self.form(&m.object)? {
          Ok(base) => base.written(),
          Err(why) => return Some(Err(why)),
        };
        let name = self.source(m.expression.span());
        Some(Ok(Form::Answered(if base == "{}" { format!("{NAMED}({name})") } else { format!("{NAMED}({name}, {base})") })))
      }
      Expression::CallExpression(call) => {
        let Expression::StaticMemberExpression(m) = bare(&call.callee) else { return None };
        let key = match m.property.name.as_str() {
          "hex" | "rgb" => "color",
          "bgHex" | "bgRgb" => "backgroundColor",
          _ => return None,
        };
        let base = match self.form(&m.object)? {
          Ok(base) => base,
          Err(why) => return Some(Err(why)),
        };
        let args: Option<Vec<&str>> = call.arguments.iter().map(|arg| arg.as_expression().map(|e| self.source(e.span()))).collect();
        match (m.property.name.ends_with("ex"), args.as_deref()) {
          (true, Some([hex])) => Some(Ok(base.with(key, (*hex).to_owned()))),
          (false, Some([r, g, b])) => Some(Ok(base.with(key, format!("`rgb(${{{r}}}, ${{{g}}}, ${{{b}}})`")))),
          _ => refused(m.property.span, m.property.name.as_str()),
        }
      }
      _ => None,
    }
  }

  /// Whether `ty` is `typeof chalk`.
  fn is_typeof(&self, ty: &TSType<'a>) -> bool {
    matches!(ty, TSType::TSTypeQuery(query) if matches!(&query.expr_name, TSTypeQueryExprName::IdentifierReference(id) if id.name == self.local))
  }
}

/// Finds the variables and parameters that hold a chalk value: one typed `typeof chalk` or declared as a chalk value.
struct Vars<'h, 's, 'a> {
  held: &'h mut Held<'s, 'a>,
}

impl<'a> Visit<'a> for Vars<'_, '_, 'a> {
  fn visit_variable_declarator(&mut self, decl: &js::VariableDeclarator<'a>) {
    if let BindingPattern::BindingIdentifier(id) = &decl.id {
      let typed = decl.type_annotation.as_ref().is_some_and(|ty| self.held.is_typeof(&ty.type_annotation));
      if typed || decl.init.as_ref().is_some_and(|init| matches!(self.held.form(init), Some(Ok(_)))) {
        self.held.vars.insert(id.name.to_string());
      }
    }
    walk::walk_variable_declarator(self, decl);
  }

  fn visit_formal_parameter(&mut self, param: &js::FormalParameter<'a>) {
    if let BindingPattern::BindingIdentifier(id) = &param.pattern {
      if param.type_annotation.as_ref().is_some_and(|ty| self.held.is_typeof(&ty.type_annotation)) {
        self.held.vars.insert(id.name.to_string());
      }
    }
    walk::walk_formal_parameter(self, param);
  }
}

struct Uses<'h, 's, 'a> {
  held: &'h Held<'s, 'a>,
  edits: Edits,
  /// The members of the terminal module the rewritten file calls.
  used: BTreeSet<&'static str>,
  /// Whether a use of chalk is left as written.
  left: bool,
  notes: Vec<(usize, String)>,
}

impl<'a> Uses<'_, '_, 'a> {
  fn refuse(&mut self, (span, name): (Span, String)) {
    self.left = true;
    self.notes.push((self.held.parsed.line(span), format!("chalk's `{name}` has no style in FSR's `{STYLE}`, so `fsr migrate` leaves it as written")));
  }

  fn answered(&mut self, written: &str) {
    if written.contains(&format!("{NAMED}(")) {
      self.used.insert(NAMED);
    }
  }

  /// A chalk value called on text: `styleAnsi` of the text and the style.
  fn call(&mut self, call: &js::CallExpression<'a>, style: Form) {
    let style = style.written();
    self.answered(&style);
    self.used.insert(STYLE);
    let range = |span: Span| self.held.parsed.range(span);
    let args: Option<Vec<Span>> = call.arguments.iter().map(|arg| arg.as_expression().map(|e| e.span())).collect();
    match args.as_deref() {
      None => {
        self.left = true;
        self.notes.push((self.held.parsed.line(call.span), "chalk called with a spread argument, which `fsr migrate` leaves as written".to_owned()));
        return;
      }
      Some([]) => {
        self.edits.replace(range(call.span), format!("{STYLE}(\"\", {style})"));
        return;
      }
      Some([only]) => {
        let end = range(*only).end;
        self.edits.replace(end..end, format!(", {style}"));
      }
      Some(several) => {
        let (first, last) = (range(several[0]), range(several[several.len() - 1]));
        self.edits.replace(first.start..first.start, "`${");
        for pair in several.windows(2) {
          self.edits.replace(range(pair[0]).end..range(pair[1]).start, "} ${");
        }
        self.edits.replace(last.end..last.end, format!("}}`, {style}"));
      }
    }
    self.edits.replace(range(call.callee.span()), STYLE);
    for arg in &call.arguments {
      self.visit_argument(arg);
    }
  }
}

impl<'a> Visit<'a> for Uses<'_, '_, 'a> {
  fn visit_expression(&mut self, e: &Expression<'a>) {
    match self.held.form(e) {
      Some(Ok(style)) => {
        let written = style.written();
        self.answered(&written);
        if written != self.held.source(e.span()) {
          self.edits.replace(self.held.parsed.range(e.span()), written);
        }
        return;
      }
      Some(Err(why)) => return self.refuse(why),
      None => {}
    }
    if let Expression::CallExpression(call) = e {
      match self.held.form(&call.callee) {
        Some(Ok(style)) => return self.call(call, style),
        Some(Err(why)) => {
          self.refuse(why);
          call.arguments.iter().for_each(|arg| self.visit_argument(arg));
          return;
        }
        None => {}
      }
    }
    walk::walk_expression(self, e);
  }

  fn visit_assignment_expression(&mut self, assign: &js::AssignmentExpression<'a>) {
    if let AssignmentTarget::StaticMemberExpression(m) = &assign.left {
      if self.held.form(&m.object).is_some() {
        self.refuse((m.property.span, m.property.name.to_string()));
        return self.visit_expression(&assign.right);
      }
    }
    walk::walk_assignment_expression(self, assign);
  }

  fn visit_ts_type(&mut self, ty: &TSType<'a>) {
    if self.held.is_typeof(ty) {
      self.used.insert(STYLE);
      self.edits.replace(self.held.parsed.range(ty.span()), format!("Parameters<typeof {STYLE}>[1]"));
      return;
    }
    walk::walk_ts_type(self, ty);
  }

  fn visit_identifier_reference(&mut self, id: &js::IdentifierReference<'a>) {
    if id.name == self.held.local && !self.left {
      self.left = true;
      self.notes.push((self.held.parsed.line(id.span), "chalk used in a way `fsr migrate` cannot follow, left as written".to_owned()));
    }
  }
}
