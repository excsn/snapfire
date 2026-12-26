//! A loader field the loader does not wait for. The part of a page that reads it under `<Suspense>` moves into a module of its own with its fallback beside it and the loader is split in two: the page's half returns without the field and the moved part's half returns it. The build makes the moved part a deferred segment, which the host streams in behind the fallback.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use oxc_ast::ast as js;
use oxc_span::{GetSpan, Span};

use crate::component::{find_function, Found};
use crate::extract::{bound, decl_names, names_of};
use crate::meaning::bare;
use crate::syntax::Walk;
use crate::Parsed;

/// What the slot of a part that arrives late is named, before its number.
pub const SLOT: &str = "late";

/// A page and its loader with every part that waits for a late field moved out.
#[non_exhaustive]
pub struct LateSplit {
  /// The page's source, placing a slot where each moved part stood.
  pub page: String,
  /// The loader's source without the fields only the moved parts read.
  pub loader: String,
  pub regions: Vec<LateRegion>,
  /// Why a part under `<Suspense>` that reads a late field still waits with the page, for the report.
  pub waits: Vec<String>,
}

/// One part of a page that arrives after the rest.
#[non_exhaustive]
pub struct LateRegion {
  /// The slot the page places it under.
  pub slot: String,
  pub file: String,
  pub source: String,
  pub fallback_file: String,
  pub fallback: String,
  pub loader_file: String,
  pub loader: String,
  /// The late fields it reads.
  pub fields: Vec<String>,
}

fn statements<'b, 'a>(found: &'b Found<'a>) -> Option<(&'b js::FormalParameters<'a>, &'b [js::Statement<'a>], Span)> {
  match found {
    Found::Declared(params, stmts, span) => Some((params, stmts, *span)),
    Found::Arrow(arrow) => match &arrow.body {
      js::ArrowFunctionBody::FunctionBody(body) => Some((&arrow.params, &body.statements[..], body.span)),
      _ => None,
    },
  }
}

/// What the loader's `load` returns and which of its fields it does not wait for.
pub(crate) struct Loader<'b, 'a> {
  stmts: &'b [js::Statement<'a>],
  body: Span,
  returned: &'b js::ObjectExpression<'a>,
  /// Each field with the range of its property and of its value.
  fields: Vec<(String, Range<usize>, Range<usize>)>,
  pub(crate) unawaited: Vec<String>,
  /// The one field the fields sit inside, when the loader returns them wrapped: `data` for `return { data: { post, comments } }`.
  wrap: Option<String>,
}

fn key_name(key: &js::PropertyKey) -> Option<String> {
  match key {
    js::PropertyKey::StaticIdentifier(id) => Some(id.name.to_string()),
    js::PropertyKey::StringLiteral(text) => Some(crate::lossy(text.value)),
    _ => None,
  }
}

/// The `const` among `stmts` that binds `name` alone.
fn constant<'b, 'a>(stmts: &'b [js::Statement<'a>], name: &str) -> Option<&'b js::Expression<'a>> {
  stmts.iter().find_map(|stmt| match stmt {
    js::Statement::VariableDeclaration(var) if var.kind == js::VariableDeclarationKind::Const => var.declarations.iter().find_map(|declarator| match (&declarator.id, &declarator.init) {
      (js::BindingPattern::BindingIdentifier(id), Some(init)) if id.name == name => Some(init),
      _ => None,
    }),
    _ => None,
  })
}

/// Whether the module declares `name` as an `async` function or imports it as one, by what `imported_async` answers for the specifier and the export.
fn async_named(parsed: &Parsed, name: &str, imported_async: &dyn Fn(&str, &str) -> bool) -> bool {
  for item in &parsed.module().body {
    match item {
      js::Statement::ImportDeclaration(import) => {
        for specifier in import.specifiers.iter().flatten() {
          let exported = match specifier {
            js::ImportDeclarationSpecifier::ImportSpecifier(named) if named.local.name == name => match &named.imported {
              js::ModuleExportName::IdentifierName(id) => Some(id.name.to_string()),
              js::ModuleExportName::IdentifierReference(id) => Some(id.name.to_string()),
              js::ModuleExportName::StringLiteral(_) => None,
            },
            js::ImportDeclarationSpecifier::ImportDefaultSpecifier(default) if default.local.name == name => Some("default".to_owned()),
            _ => None,
          };
          if let Some(exported) = exported {
            return imported_async(&crate::lossy(import.source.value), &exported);
          }
        }
      }
      other => {
        let declaration = match other {
          js::Statement::ExportDeclaration(export) => Some(&export.declaration),
          other => other.as_declaration(),
        };
        match declaration {
          Some(js::Declaration::FunctionDeclaration(function)) if function.id.as_ref().is_some_and(|id| id.name == name) => return function.r#async,
          Some(js::Declaration::VariableDeclaration(var)) => {
            for declarator in &var.declarations {
              if matches!(&declarator.id, js::BindingPattern::BindingIdentifier(id) if id.name == name) {
                return match declarator.init.as_ref().map(bare) {
                  Some(js::Expression::ArrowFunctionExpression(arrow)) => arrow.r#async,
                  Some(js::Expression::FunctionExpression(function)) => function.r#async,
                  _ => false,
                };
              }
            }
          }
          _ => {}
        }
      }
    }
  }
  false
}

/// Whether `expr` is a call that answers later and is not waited for: `fetch`, a service's method, an `async` function or a `then` on one of those.
fn answers_later(parsed: &Parsed, expr: &js::Expression, imported_async: &dyn Fn(&str, &str) -> bool) -> bool {
  let js::Expression::CallExpression(call) = bare(expr) else { return false };
  match bare(&call.callee) {
    js::Expression::Identifier(id) => id.name == "fetch" || async_named(parsed, id.name.as_str(), imported_async),
    callee => {
      let Some(member) = callee.as_member_expression() else { return false };
      let chained = matches!(crate::syntax::prop(member), crate::syntax::MemberProp::Ident(prop) if matches!(prop.name.as_str(), "then" | "catch" | "finally"));
      if chained {
        return answers_later(parsed, member.object(), imported_async);
      }
      let mut object = member.object();
      loop {
        match bare(object) {
          js::Expression::Identifier(id) => return id.name == "services",
          inner => match inner.as_member_expression() {
            Some(member) => {
              if matches!(crate::syntax::prop(member), crate::syntax::MemberProp::Ident(prop) if prop.name == "services") {
                return true;
              }
              object = member.object();
            }
            None => return false,
          },
        }
      }
    }
  }
}

pub(crate) fn loader_of<'b, 'a>(parsed: &'b Parsed<'a>, found: &'b Found<'a>, imported_async: &dyn Fn(&str, &str) -> bool) -> Option<Loader<'b, 'a>> {
  loader_of_in(parsed, found, imported_async, None)
}

/// The loader as [`loader_of`] reads it. With `within` its fields are those of the object it returns under that one name.
pub(crate) fn loader_of_in<'b, 'a>(parsed: &'b Parsed<'a>, found: &'b Found<'a>, imported_async: &dyn Fn(&str, &str) -> bool, within: Option<&str>) -> Option<Loader<'b, 'a>> {
  let (_, stmts, body) = statements(found)?;
  let js::Statement::ReturnStatement(last) = stmts.last()? else { return None };
  let js::Expression::ObjectExpression(outer) = bare(last.argument.as_ref()?) else { return None };
  let returned = match within {
    None => outer,
    Some(name) => {
      let [js::ObjectPropertyKind::ObjectProperty(only)] = outer.properties.as_slice() else { return None };
      let js::Expression::ObjectExpression(inner) = bare(&only.value) else { return None };
      if only.key.is_computed() || key_name(&only.key).as_deref() != Some(name) {
        return None;
      }
      inner
    }
  };
  let mut fields = Vec::new();
  let mut unawaited = Vec::new();
  for property in &returned.properties {
    let js::ObjectPropertyKind::ObjectProperty(property) = property else { return None };
    if property.key.is_computed() {
      return None;
    }
    let name = key_name(&property.key)?;
    let value = match bare(&property.value) {
      js::Expression::Identifier(id) => constant(stmts, id.name.as_str()).unwrap_or(&property.value),
      _ => &property.value,
    };
    if answers_later(parsed, value, imported_async) {
      unawaited.push(name.clone());
    }
    fields.push((name, parsed.range(property.span), parsed.range(property.value.span())));
  }
  Some(Loader { stmts, body, returned, fields, unawaited, wrap: within.map(str::to_owned) })
}

impl Loader<'_, '_> {
  /// The name of each field the loader returns.
  pub(crate) fn fields(&self) -> impl Iterator<Item = &str> {
    self.fields.iter().map(|(name, _, _)| name.as_str())
  }
}

/// A `<Suspense>` in the page's markup that no function inside the markup encloses.
struct Boundary {
  whole: Range<usize>,
  /// Between the opening and the closing tag.
  children: Range<usize>,
  fallback: Option<Range<usize>>,
  /// Whether it stands among JSX children, where a slot is written in braces.
  child: bool,
}

struct Boundaries<'p, 'a> {
  parsed: &'p Parsed<'a>,
  /// The names the module knows React's `Suspense` by and the namespace it reads `React.Suspense` through.
  suspense: &'p [String],
  namespace: Option<&'p str>,
  depth: usize,
  found: Vec<Boundary>,
}

impl Boundaries<'_, '_> {
  fn boundary(&mut self, element: &js::JSXElement, child: bool) -> bool {
    let named = match &element.opening_element.name {
      js::JSXElementName::IdentifierReference(id) => self.suspense.iter().any(|name| id.name == name.as_str()),
      js::JSXElementName::MemberExpression(member) => member.property.name == "Suspense" && matches!(&member.object, js::JSXMemberExpressionObject::IdentifierReference(object) if self.namespace == Some(object.name.as_str())),
      _ => false,
    };
    let (true, 0, Some(closing)) = (named, self.depth, &element.closing_element) else { return false };
    let fallback = element.opening_element.attributes.iter().find_map(|attribute| match attribute {
      js::JSXAttributeItem::Attribute(attribute) if matches!(&attribute.name, js::JSXAttributeName::Identifier(name) if name.name == "fallback") => match &attribute.value {
        Some(js::JSXAttributeValue::ExpressionContainer(container)) => container.expression.as_expression().map(|expr| self.parsed.range(expr.span())),
        Some(js::JSXAttributeValue::Element(element)) => Some(self.parsed.range(element.span)),
        Some(js::JSXAttributeValue::Fragment(fragment)) => Some(self.parsed.range(fragment.span)),
        Some(js::JSXAttributeValue::StringLiteral(text)) => Some(self.parsed.range(text.span)),
        None => None,
      },
      _ => None,
    });
    let whole = self.parsed.range(element.span);
    let children = self.parsed.range(element.opening_element.span).end..self.parsed.range(closing.span).start;
    self.found.push(Boundary { whole, children, fallback, child });
    true
  }
}

impl<'a> oxc_ast_visit::Visit<'a> for Boundaries<'_, 'a> {
  fn visit_function(&mut self, function: &js::Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
    self.depth += 1;
    oxc_ast_visit::walk::walk_function(self, function, flags);
    self.depth -= 1;
  }

  fn visit_arrow_function_expression(&mut self, arrow: &js::ArrowFunctionExpression<'a>) {
    self.depth += 1;
    oxc_ast_visit::walk::walk_arrow_function_expression(self, arrow);
    self.depth -= 1;
  }

  fn visit_jsx_child(&mut self, child: &js::JSXChild<'a>) {
    if let js::JSXChild::Element(element) = child {
      if self.boundary(element, true) {
        return;
      }
    }
    oxc_ast_visit::walk::walk_jsx_child(self, child);
  }

  fn visit_jsx_element(&mut self, element: &js::JSXElement<'a>) {
    if !self.boundary(element, false) {
      oxc_ast_visit::walk::walk_jsx_element(self, element);
    }
  }
}

/// Every name read inside each range of `within` and every name read outside all of them.
struct Reads<'p, 'a> {
  parsed: &'p Parsed<'a>,
  within: Vec<(Range<usize>, BTreeSet<String>)>,
  outside: BTreeSet<String>,
}

impl<'a> oxc_ast_visit::Visit<'a> for Reads<'_, 'a> {
  fn visit_identifier_reference(&mut self, ident: &js::IdentifierReference<'a>) {
    let at = self.parsed.range(ident.span);
    let mut inside = false;
    for (range, names) in &mut self.within {
      if range.start <= at.start && at.end <= range.end {
        names.insert(ident.name.to_string());
        inside = true;
      }
    }
    if !inside {
      self.outside.insert(ident.name.to_string());
    }
  }
}

/// The module's imports, then each module-level declaration `reads` reaches, the default export aside.
fn module_head(parsed: &Parsed, file: &str, reads: &BTreeSet<String>) -> String {
  let source = parsed.text();
  let mut imports: Vec<Range<usize>> = Vec::new();
  let mut items: Vec<(Range<usize>, Vec<String>)> = Vec::new();
  for item in &parsed.module().body {
    match item {
      js::Statement::ImportDeclaration(import) => imports.push(parsed.range(import.span)),
      js::Statement::ExportDefaultDeclaration(_) => {}
      js::Statement::ExportDeclaration(export) => items.push((parsed.range(export.span), decl_names(&export.declaration))),
      other => {
        if let Some(declaration) = other.as_declaration() {
          items.push((parsed.range(declaration.span()), decl_names(declaration)));
        }
      }
    }
  }
  let mut wanted = reads.clone();
  let mut taken = vec![false; items.len()];
  loop {
    let mut grew = false;
    for (at, (range, names)) in items.iter().enumerate() {
      if !taken[at] && names.iter().any(|name| wanted.contains(name)) {
        taken[at] = true;
        grew = true;
        let arena = oxc_allocator::Allocator::default();
        if let Ok(parsed) = crate::parse_with(&arena, file, &source[range.clone()], true) {
          wanted.extend(names_of(parsed.module()));
        }
      }
    }
    if !grew {
      break;
    }
  }
  let mut head = String::new();
  for range in &imports {
    head.push_str(&source[range.clone()]);
    head.push('\n');
  }
  for (at, (range, _)) in items.iter().enumerate() {
    if taken[at] {
      head.push('\n');
      head.push_str(&source[range.clone()]);
      head.push('\n');
    }
  }
  head
}

/// `range` widened to the whole lines it stands on when nothing else shares them.
fn lines_of(text: &str, range: Range<usize>) -> Range<usize> {
  let start = text[..range.start].rfind('\n').map(|at| at + 1).unwrap_or(0);
  let end = text[range.end..].find('\n').map(|at| range.end + at + 1).unwrap_or(text.len());
  if text[start..range.start].trim().is_empty() && text[range.end..end].trim().is_empty() {
    start..end
  } else {
    range
  }
}

fn replaced(source: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
  edits.sort_by(|a, b| b.0.start.cmp(&a.0.start));
  let mut out = source.to_owned();
  for (range, text) in edits {
    out.replace_range(range, &text);
  }
  out
}

/// The loader's source with `load` returning only `kept` and holding only the `const`s those fields reach.
pub(crate) fn loader_slice(parsed: &Parsed, loader: &Loader, kept: &[String]) -> Option<String> {
  let source = parsed.text();
  let mut needed = value_reads(parsed, loader, |name| kept.contains(&name.to_owned()));
  let entries: Vec<&str> = loader.fields.iter().filter(|(name, _, _)| kept.contains(name)).map(|(_, property, _)| &source[property.clone()]).collect();
  let before = &loader.stmts[..loader.stmts.len() - 1];
  let mut held = vec![false; before.len()];
  for (at, stmt) in before.iter().enumerate().rev() {
    let mut names = Vec::new();
    match stmt {
      js::Statement::VariableDeclaration(var) => var.declarations.iter().for_each(|declarator| bound(&declarator.id, &mut names)),
      js::Statement::FunctionDeclaration(function) => names.extend(function.id.iter().map(|id| id.name.to_string())),
      _ => continue,
    }
    if !names.iter().any(|name| needed.contains(name)) {
      continue;
    }
    // A name a `let` or a `var` binds may be written by a statement the slice leaves behind.
    if matches!(stmt, js::Statement::VariableDeclaration(var) if var.kind != js::VariableDeclarationKind::Const) {
      return None;
    }
    held[at] = true;
    needed.extend(names_of(stmt));
  }
  let mut body = String::from("{\n");
  for (at, stmt) in before.iter().enumerate() {
    if held[at] {
      body.push_str("  ");
      body.push_str(&source[parsed.range(stmt.span())]);
      body.push('\n');
    }
  }
  match &loader.wrap {
    Some(name) => body.push_str(&format!("  return {{ {name}: {{ {} }} }};\n}}", entries.join(", "))),
    None => body.push_str(&format!("  return {{ {} }};\n}}", entries.join(", "))),
  }
  Some(replaced(source, vec![(parsed.range(loader.body), body)]))
}

/// The names the value of each field in `fields` reads.
fn value_reads(parsed: &Parsed, loader: &Loader, fields: impl Fn(&str) -> bool) -> BTreeSet<String> {
  let mut read = BTreeSet::new();
  for (name, _, value) in &loader.fields {
    if fields(name) {
      let arena = oxc_allocator::Allocator::default();
      if let Ok(parsed) = crate::parse_with(&arena, "field.ts", &format!("({});", &parsed.text()[value.clone()]), false) {
        read.extend(names_of(parsed.module()));
      }
    }
  }
  read
}

/// The loader's source without the fields `gone` and without each `const` only they read.
pub(crate) fn loader_without(parsed: &Parsed, loader: &Loader, gone: &[String]) -> String {
  let source = parsed.text();
  let kept: Vec<&str> = loader.fields.iter().filter(|(name, _, _)| !gone.contains(name)).map(|(_, property, _)| &source[property.clone()]).collect();
  let mut edits = vec![(parsed.range(loader.returned.span), if kept.is_empty() { "{}".to_owned() } else { format!("{{ {} }}", kept.join(", ")) })];
  let before = &loader.stmts[..loader.stmts.len() - 1];
  let returned = value_reads(parsed, loader, |name| !gone.contains(&name.to_owned()));
  // The names the fields that left read, joined by what each `const` dropped for them reads.
  let mut left = value_reads(parsed, loader, |name| gone.contains(&name.to_owned()));
  let mut dropped = vec![false; before.len()];
  loop {
    let mut grew = false;
    for (at, stmt) in before.iter().enumerate() {
      let js::Statement::VariableDeclaration(var) = stmt else { continue };
      if dropped[at] || var.kind != js::VariableDeclarationKind::Const {
        continue;
      }
      let mut names = Vec::new();
      var.declarations.iter().for_each(|declarator| bound(&declarator.id, &mut names));
      if !names.iter().any(|name| left.contains(name)) {
        continue;
      }
      let read_elsewhere = |name: &String| returned.contains(name) || before.iter().enumerate().any(|(other, stmt)| other != at && !dropped[other] && names_of(stmt).contains(name));
      if !names.iter().any(read_elsewhere) {
        dropped[at] = true;
        grew = true;
        left.extend(names_of(stmt));
      }
    }
    if !grew {
      break;
    }
  }
  for (at, stmt) in before.iter().enumerate() {
    if dropped[at] {
      edits.push((lines_of(source, parsed.range(stmt.span())), String::new()));
    }
  }
  replaced(source, edits)
}

/// Splits `page` and its `loader` around each `<Suspense>` that reads a field the loader does not wait for. `None` when the loader waits for everything or no `<Suspense>` reads such a field. `imported_async` says whether a specifier's export is an `async` function.
pub(crate) fn split(page: &Parsed, page_file: &str, loader: &Parsed, loader_file: &str, imported_async: &dyn Fn(&str, &str) -> bool) -> Option<LateSplit> {
  let found_loader = find_function(loader, "load")?;
  let loaded = loader_of(loader, &found_loader, imported_async)?;
  if loaded.unawaited.is_empty() {
    return None;
  }
  let found_page = find_function(page, "default")?;
  let (params, stmts, _) = statements(&found_page)?;
  let ret = stmts.iter().rev().find_map(|stmt| match stmt {
    js::Statement::ReturnStatement(ret) => ret.argument.as_ref(),
    _ => None,
  })?;

  let mut suspense = Vec::new();
  let mut namespace = None;
  for item in &page.module().body {
    let js::Statement::ImportDeclaration(import) = item else { continue };
    if import.source.value != "react" {
      continue;
    }
    for specifier in import.specifiers.iter().flatten() {
      match specifier {
        js::ImportDeclarationSpecifier::ImportSpecifier(named) if matches!(&named.imported, js::ModuleExportName::IdentifierName(id) if id.name == "Suspense") => suspense.push(named.local.name.to_string()),
        js::ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => namespace = Some(default.local.name.to_string()),
        js::ImportDeclarationSpecifier::ImportNamespaceSpecifier(all) => namespace = Some(all.local.name.to_string()),
        _ => {}
      }
    }
  }
  let mut boundaries = Boundaries { parsed: page, suspense: &suspense, namespace: namespace.as_deref(), depth: 0, found: Vec::new() };
  ret.walk(&mut boundaries);
  let boundaries = boundaries.found;
  if boundaries.is_empty() {
    return None;
  }

  // The page's props by the name the component reads each under.
  let [param] = params.items.as_slice() else { return None };
  let js::BindingPattern::ObjectPattern(pattern) = &param.pattern else { return None };
  if pattern.rest.is_some() {
    return None;
  }
  let mut props: BTreeMap<String, String> = BTreeMap::new();
  for property in &pattern.properties {
    let (Some(field), js::BindingPattern::BindingIdentifier(local)) = (key_name(&property.key), &property.value) else { return None };
    props.insert(local.name.to_string(), field);
  }
  let mut locals = Vec::new();
  for stmt in stmts {
    match stmt {
      js::Statement::VariableDeclaration(var) => var.declarations.iter().for_each(|declarator| bound(&declarator.id, &mut locals)),
      js::Statement::FunctionDeclaration(function) => locals.extend(function.id.iter().map(|id| id.name.to_string())),
      _ => {}
    }
  }

  let source = page.text();
  let mut reads = Reads { parsed: page, within: Vec::new(), outside: BTreeSet::new() };
  for boundary in &boundaries {
    reads.within.push((boundary.children.clone(), BTreeSet::new()));
    if let Some(fallback) = &boundary.fallback {
      reads.within.push((fallback.clone(), BTreeSet::new()));
    }
  }
  for stmt in stmts {
    stmt.walk(&mut reads);
  }
  let read_in = |range: &Range<usize>| reads.within.iter().find(|(held, _)| held == range).map(|(_, names)| names.clone()).unwrap_or_default();
  let late_of = |names: &BTreeSet<String>| -> Vec<String> { names.iter().filter_map(|name| props.get(name)).filter(|field| loaded.unawaited.contains(*field)).cloned().collect() };

  let stem = page_file.rsplit_once('/').map(|(_, name)| name).unwrap_or(page_file);
  let stem = stem.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(stem);
  let dir = page_file.rsplit_once('/').map(|(dir, _)| format!("{dir}/")).unwrap_or_default();
  let own = match &found_page {
    Found::Declared(..) => page.module().body.iter().find_map(|item| match item {
      js::Statement::ExportDefaultDeclaration(default) => match &default.declaration {
        js::ExportDefaultDeclarationKind::FunctionDeclaration(function) => function.id.as_ref().map(|id| id.name.to_string()),
        _ => None,
      },
      _ => None,
    }),
    Found::Arrow(_) => None,
  }
  .unwrap_or_else(|| "Page".to_owned());

  let mut regions: Vec<LateRegion> = Vec::new();
  let mut waits = Vec::new();
  let mut edits: Vec<(Range<usize>, String)> = Vec::new();
  for boundary in &boundaries {
    let fallback_reads = boundary.fallback.as_ref().map(&read_in).unwrap_or_default();
    let inside = read_in(&boundary.children);
    let late = late_of(&inside);
    if late.is_empty() {
      continue;
    }
    let named = late.iter().map(|field| format!("`{field}`")).collect::<Vec<_>>().join(", ");
    if let Some(shared) = late.iter().find(|field| props.iter().any(|(local, held)| held == *field && reads.outside.contains(local))) {
      waits.push(format!("{page_file}: `{shared}` is read outside `<Suspense>` as well, so the page waits for it"));
      continue;
    }
    if let Some(local) = inside.iter().find(|name| locals.contains(*name)) {
      waits.push(format!("{page_file}: the part under `<Suspense>` that reads {named} also reads `{local}`, which the component works out itself, so the page waits for {named}; pass it what it needs from the loader"));
      continue;
    }
    if let Some(name) = fallback_reads.iter().find(|name| locals.contains(*name) || props.contains_key(*name)) {
      waits.push(format!("{page_file}: the fallback of the `<Suspense>` that reads {named} reads `{name}`, which a fallback shown before its segment has not got, so the page waits for {named}"));
      continue;
    }
    let passed: Vec<(&String, &String)> = props.iter().filter(|(local, _)| inside.contains(*local)).collect();
    let fields: Vec<String> = passed.iter().map(|(_, field)| (*field).clone()).collect();
    let Some(late_loader) = loader_slice(loader, &loaded, &fields) else {
      waits.push(format!("{loader_file}: {named} is worked out from a `let` or a `var`, so the page waits for it; hold what it needs in a `const`"));
      continue;
    };
    let at = regions.len();
    let slot = format!("{SLOT}{at}");
    let destructured: Vec<String> = passed.iter().map(|(local, field)| if local == field { (*local).clone() } else { format!("{field}: {local}") }).collect();
    let mut module = module_head(page, page_file, &inside);
    module.push_str(&format!("\nexport default function {own}Late{at}({{ {} }}: any) {{\n  return (\n    <>{}</>\n  );\n}}\n", destructured.join(", "), &source[boundary.children.clone()]));
    let mut fallback = module_head(page, page_file, &fallback_reads);
    match &boundary.fallback {
      Some(range) => fallback.push_str(&format!("\nexport default function {own}Late{at}Fallback() {{\n  return (\n    <>{{{}}}</>\n  );\n}}\n", &source[range.clone()])),
      None => fallback.push_str(&format!("\nexport default function {own}Late{at}Fallback() {{\n  return null;\n}}\n")),
    }
    edits.push((boundary.whole.clone(), if boundary.child { format!("{{{slot}}}") } else { slot.clone() }));
    regions.push(LateRegion {
      slot,
      file: format!("{dir}{stem}.late{at}.tsx"),
      source: module,
      fallback_file: format!("{dir}{stem}.late{at}.fallback.tsx"),
      fallback,
      loader_file: format!("{dir}{stem}.late{at}.loader.ts"),
      loader: late_loader,
      fields: late,
    });
  }
  if regions.is_empty() {
    return (!waits.is_empty()).then(|| LateSplit { page: source.to_owned(), loader: loader.text().to_owned(), regions, waits });
  }

  let pattern_range = page.range(pattern.span);
  let inner = source[pattern_range.start + 1..pattern_range.end - 1].trim().trim_end_matches(',').to_owned();
  let slots: Vec<&str> = regions.iter().map(|region| region.slot.as_str()).collect();
  edits.push((pattern_range, if inner.is_empty() { format!("{{ {} }}", slots.join(", ")) } else { format!("{{ {inner}, {} }}", slots.join(", ")) }));
  let gone: Vec<String> = regions.iter().flat_map(|region| region.fields.iter().cloned()).collect();
  Some(LateSplit { page: replaced(source, edits), loader: loader_without(loader, &loaded, &gone), regions, waits })
}

#[cfg(test)]
mod tests {
  use super::*;

  const PAGE: &str = "import { Suspense, use } from \"react\";\nimport Spinner from \"@src/Spinner\";\n\ninterface Policy {\n  text: string;\n}\n\nfunction PolicyLine({ policy }: { policy: Promise<Policy> }) {\n  return <p>{use(policy).text}</p>;\n}\n\nexport default function Shop({ name, policy }: { name: string; policy: Promise<Policy> }) {\n  return (\n    <main>\n      <h1>{name}</h1>\n      <Suspense fallback={<Spinner />}>\n        <PolicyLine policy={policy} />\n      </Suspense>\n    </main>\n  );\n}\n";

  const LOADER: &str = "import { read } from \"@src/api\";\n\nexport async function load({ params }) {\n  const shop = await read(`/shops/${params.id}`);\n  const rules = `/policy/${params.id}`;\n  const policy = read(rules);\n  return { name: shop.name, policy };\n}\n";

  fn split_of(page: &str, loader: &str) -> Option<LateSplit> {
    let (page_arena, loader_arena) = (oxc_allocator::Allocator::default(), oxc_allocator::Allocator::default());
    let page = crate::parse_with(&page_arena, "routes/shop/page.tsx", page, true).unwrap();
    let loader = crate::parse_with(&loader_arena, "routes/shop/page.loader.ts", loader, false).unwrap();
    split(&page, "routes/shop/page.tsx", &loader, "routes/shop/page.loader.ts", &|specifier, export| specifier == "@src/api" && export == "read")
  }

  #[test]
  fn the_part_under_suspense_that_reads_an_unawaited_field_moves_out_with_its_half_of_the_loader() {
    let split = split_of(PAGE, LOADER).unwrap();
    assert!(split.waits.is_empty(), "{:?}", split.waits);
    let [region] = split.regions.as_slice() else { panic!("one part moves") };
    assert_eq!((region.slot.as_str(), region.file.as_str(), region.fallback_file.as_str(), region.loader_file.as_str()), ("late0", "routes/shop/page.late0.tsx", "routes/shop/page.late0.fallback.tsx", "routes/shop/page.late0.loader.ts"));
    assert_eq!(region.fields, ["policy"]);

    assert!(split.page.contains("export default function Shop({ name, policy, late0 }: { name: string; policy: Promise<Policy> }) {"), "{}", split.page);
    assert!(split.page.contains("<h1>{name}</h1>\n      {late0}\n    </main>"), "{}", split.page);
    assert!(!split.page.contains("<Suspense"), "{}", split.page);

    assert!(region.source.contains("function PolicyLine({ policy }: { policy: Promise<Policy> }) {"), "what the part reads at module level comes along: {}", region.source);
    assert!(region.source.contains("export default function ShopLate0({ policy }: any) {\n  return (\n    <>\n        <PolicyLine policy={policy} />\n      </>\n  );\n}\n"), "{}", region.source);
    assert!(region.fallback.contains("import Spinner from \"@src/Spinner\";"), "{}", region.fallback);
    assert!(region.fallback.contains("export default function ShopLate0Fallback() {\n  return (\n    <>{<Spinner />}</>\n  );\n}\n"), "{}", region.fallback);

    assert_eq!(split.loader, "import { read } from \"@src/api\";\n\nexport async function load({ params }) {\n  const shop = await read(`/shops/${params.id}`);\n  return { name: shop.name };\n}\n", "the page's half leaves out the field and what only it read");
    assert_eq!(region.loader, "import { read } from \"@src/api\";\n\nexport async function load({ params }) {\n  const rules = `/policy/${params.id}`;\n  const policy = read(rules);\n  return { policy };\n}\n", "the part's half keeps what the field reads");
  }

  #[test]
  fn a_loader_that_waits_for_every_field_and_a_page_with_no_boundary_are_left_alone() {
    assert!(split_of(PAGE, &LOADER.replace("const policy = read(rules);", "const policy = await read(rules);")).is_none());
    assert!(split_of(&PAGE.replace("<Suspense fallback={<Spinner />}>", "<section>").replace("</Suspense>", "</section>"), LOADER).is_none());
    assert!(split_of(PAGE, &LOADER.replace("const policy = read(rules);", "const policy = rules.toUpperCase();")).is_none(), "a call that answers at once is no late field");
  }

  #[test]
  fn a_part_that_cannot_move_waits_with_the_page_and_says_why() {
    let outside = split_of(&PAGE.replace("<h1>{name}</h1>", "<h1>{name}</h1>\n      <PolicyLine policy={policy} />"), LOADER).unwrap();
    assert!(outside.regions.is_empty());
    assert!(outside.waits[0].contains("`policy` is read outside `<Suspense>` as well"), "{:?}", outside.waits);
    assert_eq!(outside.page, PAGE.replace("<h1>{name}</h1>", "<h1>{name}</h1>\n      <PolicyLine policy={policy} />"), "the page is as it was");

    let local = split_of(&PAGE.replace("  return (\n    <main>", "  const tone = name.length;\n  return (\n    <main>").replace("<PolicyLine policy={policy} />", "<PolicyLine policy={policy} />{tone}"), LOADER).unwrap();
    assert!(local.regions.is_empty());
    assert!(local.waits[0].contains("also reads `tone`"), "{:?}", local.waits);

    let fallback = split_of(&PAGE.replace("fallback={<Spinner />}", "fallback={<p>{name}</p>}"), LOADER).unwrap();
    assert!(fallback.waits[0].contains("the fallback") && fallback.waits[0].contains("`name`"), "{:?}", fallback.waits);

    let written = split_of(PAGE, &LOADER.replace("const rules = `/policy/${params.id}`;", "let rules = `/policy/${params.id}`;")).unwrap();
    assert!(written.waits[0].contains("a `let` or a `var`"), "{:?}", written.waits);
  }

  #[test]
  fn a_boundary_that_is_the_whole_markup_and_a_field_from_a_service_split_too() {
    let page = "import { Suspense } from \"react\";\nimport Stock from \"@src/Stock\";\n\nexport default function Page({ stock: levels }) {\n  return <Suspense><Stock levels={levels} /></Suspense>;\n}\n";
    let loader = "export async function load({ services }) {\n  return { stock: services.inventory.levels() };\n}\n";
    let split = split_of(page, loader).unwrap();
    assert!(split.page.contains("export default function Page({ stock: levels, late0 }) {\n  return late0;\n}"), "{}", split.page);
    assert!(split.regions[0].source.contains("export default function PageLate0({ stock: levels }: any) {"), "{}", split.regions[0].source);
    assert!(split.regions[0].fallback.contains("return null;"), "{}", split.regions[0].fallback);
    assert!(split.loader.contains("return {};"), "{}", split.loader);
    assert!(split.regions[0].loader.contains("return { stock: services.inventory.levels() };"), "{}", split.regions[0].loader);
  }
}
