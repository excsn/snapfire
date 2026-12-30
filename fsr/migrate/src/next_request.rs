//! What a Next.js application reads through `next`, `next/headers`, `next/server` and `next/dynamic`, written as FSR's: the types of its data functions go, `cookies()` and `headers()` are the context's, a route handler takes the context and answers a `Response` and a component loaded by `dynamic` is imported. What is left importing Next gets a note, so nothing stops a build without one.

use std::collections::BTreeSet;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Declaration, Expression, ImportDeclarationSpecifier, ObjectPropertyKind, Statement, TSType, TSTypeName};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};

use snapfire_fsr_core::context::{route_files, HANDLER_METHODS};

use crate::edit::Edits;
use crate::items::{import_text, line_range, local, tidy};
use crate::lift::{props_name, route_id, route_kind, route_pattern};
use crate::syntax::{argument, export_ident, import_specifiers, is_script, key_name, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

const HOST: &str = "@snapfire/fsr/host";

/// The types of a data function, which FSR's build works out from the function.
const DATA_TYPES: &[&str] = &["GetServerSideProps", "GetStaticProps", "GetStaticPaths"];
/// The types of a page's props as its data function answers them.
const PROPS_TYPES: &[&str] = &["InferGetServerSidePropsType", "InferGetStaticPropsType"];

/// The names `parsed` imports from `source`, each as the script calls it with what it is there.
fn imported(parsed: &Parsed, source: &str) -> Vec<(String, String)> {
  let mut out = Vec::new();
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    if lossy(import.source.value) != source {
      continue;
    }
    for specifier in import_specifiers(import) {
      match specifier {
        ImportDeclarationSpecifier::ImportSpecifier(named) => out.extend(export_ident(&named.imported).map(|name| (local(specifier), name.to_owned()))),
        ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => out.push((local(specifier), "default".to_owned())),
        ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => {}
      }
    }
  }
  out
}

fn local_of<'n>(names: &'n [(String, String)], name: &str) -> Option<&'n str> {
  names.iter().find(|(_, imported)| imported == name).map(|(local, _)| local.as_str())
}

/// Takes the names `gone` out of the import of `source`, the whole import when none is left.
fn drop_imports(text: &str, parsed: &Parsed, source: &str, gone: &BTreeSet<String>, edits: &mut Edits) {
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    if lossy(import.source.value) != source || import_specifiers(import).is_empty() {
      continue;
    }
    let kept: Vec<&ImportDeclarationSpecifier> = import_specifiers(import).iter().filter(|specifier| !gone.contains(&local(specifier))).collect();
    if kept.len() == import_specifiers(import).len() {
      continue;
    }
    let line = if kept.is_empty() { String::new() } else { import_text(text, parsed, import, &kept) };
    edits.replace(line_range(text, parsed.range(import.span)), line);
  }
}

/// Every identifier a script reads, a type's included, by name.
struct Named {
  found: Vec<(Span, String)>,
}

impl<'a> Visit<'a> for Named {
  fn visit_identifier_reference(&mut self, id: &js::IdentifierReference<'a>) {
    self.found.push((id.span, id.name.to_string()));
  }
}

fn names_in(parsed: &Parsed) -> Vec<(Span, String)> {
  let mut named = Named { found: Vec::new() };
  named.visit_program(&parsed.program);
  named.found
}

fn type_name<'b>(ty: &'b TSType<'_>) -> Option<&'b str> {
  match ty {
    TSType::TSTypeReference(reference) => match &reference.type_name {
      TSTypeName::IdentifierReference(id) => Some(id.name.as_str()),
      _ => None,
    },
    _ => None,
  }
}

fn bare<'b, 'a>(e: &'b Expression<'a>) -> &'b Expression<'a> {
  match e {
    Expression::ParenthesizedExpression(inner) => bare(&inner.expression),
    Expression::TSSatisfiesExpression(inner) => bare(&inner.expression),
    Expression::TSAsExpression(inner) => bare(&inner.expression),
    Expression::TSNonNullExpression(inner) => bare(&inner.expression),
    other => other,
  }
}

fn scripts(tree: &Tree) -> Vec<String> {
  tree.paths().filter(|path| is_script(path)).map(str::to_owned).collect()
}

/// Before anything reads the application: the types of its data functions, `fetch`'s `next` option and `dynamic`.
pub(crate) struct Kept;

struct Fetches {
  found: Vec<(Span, Option<Span>)>,
}

impl<'a> Visit<'a> for Fetches {
  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let (Expression::Identifier(callee), [_, options]) = (&call.callee, call.arguments.as_slice()) {
      if let (true, Expression::ObjectExpression(object)) = (callee.name == "fetch", bare(argument(options))) {
        let of_next = |property: &ObjectPropertyKind| matches!(property, ObjectPropertyKind::ObjectProperty(p) if key_name(&p.key) == Some("next"));
        if let Some(at) = object.properties.iter().position(of_next) {
          let property = object.properties[at].span();
          let whole = match object.properties.len() {
            1 => Span::new(argument(&call.arguments[0]).span().end, options.span().end),
            _ => match object.properties.get(at + 1) {
              Some(after) => Span::new(property.start, after.span().start),
              None => Span::new(object.properties[at - 1].span().end, property.end),
            },
          };
          self.found.push((whole, None));
        }
      }
    }
    walk::walk_call_expression(self, call);
  }
}

/// The module and the export `() => import("./chart")` or `() => import("./chart").then((m) => m.Chart)` loads.
fn loaded(e: &Expression) -> Option<(String, String)> {
  let Expression::ArrowFunctionExpression(arrow) = bare(e) else { return None };
  let body = arrow.body.as_expression()?;
  if let Expression::ImportExpression(import) = bare(body) {
    let Expression::StringLiteral(source) = &import.source else { return None };
    return Some((lossy(source.value), "default".to_owned()));
  }
  let Expression::CallExpression(call) = bare(body) else { return None };
  let Expression::StaticMemberExpression(then) = &call.callee else { return None };
  let (Expression::ImportExpression(import), "then", [picked]) = (bare(&then.object), then.property.name.as_str(), call.arguments.as_slice()) else { return None };
  let Expression::StringLiteral(source) = &import.source else { return None };
  let Expression::ArrowFunctionExpression(pick) = bare(argument(picked)) else { return None };
  match bare(pick.body.as_expression()?) {
    Expression::StaticMemberExpression(member) => Some((lossy(source.value), member.property.name.to_string())),
    _ => None,
  }
}

impl Pass for Kept {
  fn name(&self) -> &'static str {
    "next-types"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    for path in scripts(tree) {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains("next") {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      let mut edits = Edits::default();
      let types: Vec<(String, String)> = imported(&parsed, "next").into_iter().filter(|(_, name)| DATA_TYPES.contains(&name.as_str())).collect();
      if !types.is_empty() {
        let known = |ty: &TSType| type_name(ty).is_some_and(|name| types.iter().any(|(local, _)| local == name));
        for item in parsed.body() {
          let Some(Declaration::VariableDeclaration(var)) = (match item {
            Statement::ExportDeclaration(export) => Some(&export.declaration),
            _ => None,
          }) else { continue };
          for decl in &var.declarations {
            if let Some(annotation) = decl.type_annotation.as_ref().filter(|a| known(&a.type_annotation)) {
              edits.replace(parsed.range(annotation.span), "");
            }
            if let Some(init) = &decl.init {
              let typed = matches!(init, Expression::TSSatisfiesExpression(e) if known(&e.type_annotation)) || matches!(init, Expression::TSAsExpression(e) if known(&e.type_annotation));
              if typed {
                let inner = bare(init).span();
                edits.replace(parsed.range(Span::new(init.span().start, inner.start)), "");
                edits.replace(parsed.range(Span::new(inner.end, init.span().end)), "");
              }
            }
          }
        }
        drop_imports(&text, &parsed, "next", &types.into_iter().map(|(local, _)| local).collect(), &mut edits);
      }
      let mut fetches = Fetches { found: Vec::new() };
      fetches.visit_program(&parsed.program);
      for (span, _) in fetches.found {
        report.note(&path, parsed.line(span), "`fetch`'s `next` option was dropped; `cached(fn, { ttl, tags })` from `@snapfire/fsr/host` around the function that fetches keeps its answer");
        edits.replace(parsed.range(span), "");
      }
      let dynamic = imported(&parsed, "next/dynamic");
      if let Some(dynamic) = local_of(&dynamic, "default") {
        let mut moved = 0;
        for item in parsed.body() {
          let var = match item {
            Statement::VariableDeclaration(var) => var,
            _ => continue,
          };
          let [decl] = var.declarations.as_slice() else { continue };
          let (BindingPattern::BindingIdentifier(name), Some(Expression::CallExpression(call))) = (&decl.id, &decl.init) else { continue };
          if !matches!(&call.callee, Expression::Identifier(id) if id.name == dynamic) {
            continue;
          }
          let Some((source, export)) = call.arguments.first().and_then(|a| loaded(argument(a))) else { continue };
          let line = match export.as_str() {
            "default" => format!("import {} from \"{source}\";\n", name.name),
            export if export == name.name => format!("import {{ {export} }} from \"{source}\";\n"),
            export => format!("import {{ {export} as {} }} from \"{source}\";\n", name.name),
          };
          edits.replace(line_range(&text, parsed.range(var.span)), line);
          report.note(&path, parsed.line(var.span), format!("`{}` was loaded by `dynamic` and is imported now; place it as `<Island when=\"visible\">` to load its script late", name.name));
          moved += 1;
        }
        let uses = names_in(&parsed).into_iter().filter(|(_, name)| name == dynamic).count();
        if moved == uses {
          drop_imports(&text, &parsed, "next/dynamic", &BTreeSet::from([dynamic.to_owned()]), &mut edits);
        }
      }
      if !edits.is_empty() {
        tree.insert(path, tidy(&edits.apply(&text)));
      }
    }
  }
}

/// `cookies()` and `headers()` in a loader's `load` and in an action, read off the context each takes.
pub(crate) struct Context;

/// What a function does with `cookies()` and `headers()`.
struct Reads<'n> {
  names: &'n [(String, String)],
  /// Each call with what stands for it: `await cookies()` whole.
  calls: Vec<(Span, String)>,
  /// `const jar = await cookies()`: the statement, the name and what it is.
  held: Vec<(Span, String, String)>,
}

impl Reads<'_> {
  fn read(&self, e: &Expression) -> Option<String> {
    let call = match bare(e) {
      Expression::AwaitExpression(awaited) => bare(&awaited.argument),
      other => other,
    };
    let Expression::CallExpression(call) = call else { return None };
    let Expression::Identifier(callee) = &call.callee else { return None };
    self.names.iter().find(|(local, name)| *local == callee.name.as_str() && matches!(name.as_str(), "cookies" | "headers")).map(|(_, name)| name.clone())
  }
}

impl<'a> Visit<'a> for Reads<'_> {
  fn visit_statement(&mut self, stmt: &Statement<'a>) {
    if let Statement::VariableDeclaration(var) = stmt {
      if let [decl] = var.declarations.as_slice() {
        if let (BindingPattern::BindingIdentifier(name), Some(what)) = (&decl.id, decl.init.as_ref().and_then(|init| self.read(init))) {
          return self.held.push((var.span, name.name.to_string(), what));
        }
      }
    }
    walk::walk_statement(self, stmt);
  }

  fn visit_expression(&mut self, e: &Expression<'a>) {
    if let Some(what) = self.read(e) {
      return self.calls.push((e.span(), what));
    }
    walk::walk_expression(self, e);
  }
}

/// `names` added to the context `params` take apart, typed `ty` when they take none.
fn take(params: &js::FormalParameters, names: &BTreeSet<String>, ty: &str, parsed: &Parsed, text: &str, edits: &mut Edits) -> bool {
  match params.items.as_slice() {
    [] => {
      let at = parsed.range(params.span);
      let open = at.start + text[at].find('(').map_or(0, |i| i + 1);
      edits.replace(open..open, format!("{{ {} }}: {ty}", names.iter().cloned().collect::<Vec<_>>().join(", ")));
      true
    }
    [first] => {
      let BindingPattern::ObjectPattern(object) = &first.pattern else { return false };
      let held: BTreeSet<String> = object.properties.iter().filter_map(|p| key_name(&p.key).map(str::to_owned)).collect();
      let missing: Vec<String> = names.iter().filter(|name| !held.contains(*name)).cloned().collect();
      if !missing.is_empty() {
        let open = parsed.range(object.span).start + 1;
        edits.replace(open..open, format!(" {},", missing.join(", ")));
      }
      true
    }
    _ => false,
  }
}

struct Functions<'p, 'a> {
  /// The parameters, the body and whether the function is an action's.
  found: Vec<(&'p js::FormalParameters<'a>, &'p js::FunctionBody<'a>, bool)>,
}

/// The `load` a loader exports or the function each `action(...)` of an actions module takes.
fn bodies<'p, 'a>(parsed: &'p Parsed<'a>) -> Functions<'p, 'a> {
  let mut found = Vec::new();
  let mut of = |e: &'p Expression<'a>, action: bool| match bare(e) {
    Expression::ArrowFunctionExpression(arrow) => {
      if let js::ArrowFunctionBody::FunctionBody(body) = &arrow.body {
        found.push((&*arrow.params, &**body, action));
      }
    }
    Expression::FunctionExpression(function) => {
      if let Some(body) = &function.body {
        found.push((&*function.params, &**body, action));
      }
    }
    _ => {}
  };
  let mut functions = Vec::new();
  for item in parsed.body() {
    let Statement::ExportDeclaration(export) = item else { continue };
    match &export.declaration {
      Declaration::FunctionDeclaration(function) if function.id.as_ref().is_some_and(|id| id.name == "load") => {
        if let Some(body) = &function.body {
          functions.push((&*function.params, &**body, false));
        }
      }
      Declaration::VariableDeclaration(var) => {
        for decl in &var.declarations {
          let (BindingPattern::BindingIdentifier(name), Some(init)) = (&decl.id, &decl.init) else { continue };
          match bare(init) {
            Expression::CallExpression(call) if matches!(&call.callee, Expression::Identifier(id) if id.name == "action") => {
              if let Some(first) = call.arguments.first() {
                of(argument(first), true);
              }
            }
            other if name.name == "load" => of(other, false),
            _ => {}
          }
        }
      }
      _ => {}
    }
  }
  functions.extend(found);
  Functions { found: functions }
}

impl Pass for Context {
  fn name(&self) -> &'static str {
    "next-request"
  }

  fn run(&self, tree: &mut Tree, _: &mut Report) {
    for path in scripts(tree) {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains("next/headers") {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      let names = imported(&parsed, "next/headers");
      let mut edits = Edits::default();
      let mut typed: BTreeSet<&'static str> = BTreeSet::new();
      let mut handled: Vec<Span> = Vec::new();
      for (params, body, action) in bodies(&parsed).found {
        let mut reads = Reads { names: &names, calls: Vec::new(), held: Vec::new() };
        for stmt in &body.statements {
          reads.visit_statement(stmt);
        }
        let read: BTreeSet<String> = reads.calls.iter().map(|(_, what)| what.clone()).chain(reads.held.iter().map(|(_, _, what)| what.clone())).collect();
        if read.is_empty() {
          continue;
        }
        let ty = if action { "ActionCtx".to_owned() } else { crate::lift::ctx_type(&path) };
        if !take(params, &read, &ty, &parsed, &text, &mut edits) {
          continue;
        }
        if params.items.is_empty() {
          typed.insert(if action { "ActionCtx" } else { "Ctx" });
        }
        for (span, what) in &reads.calls {
          edits.replace(parsed.range(*span), what.clone());
          handled.push(*span);
        }
        let inside = parsed.range(body.span);
        for (span, name, what) in &reads.held {
          edits.replace(line_range(&text, parsed.range(*span)), "");
          handled.push(*span);
          for (at, read) in names_in(&parsed) {
            let at = parsed.range(at);
            if read == *name && inside.contains(&at.start) && !parsed.range(*span).contains(&at.start) {
              edits.replace(at, what.clone());
            }
          }
        }
      }
      if handled.is_empty() {
        continue;
      }
      let gone: BTreeSet<String> = names
        .iter()
        .map(|(local, _)| local.clone())
        .filter(|name| !names_in(&parsed).iter().any(|(at, read)| read == name && !handled.iter().any(|span| span.start <= at.start && at.end <= span.end)))
        .collect();
      drop_imports(&text, &parsed, "next/headers", &gone, &mut edits);
      let mut out = with_options(&path, tidy(&edits.apply(&text)));
      let missing: Vec<&str> = typed.into_iter().filter(|name| !text.contains(&format!("import type {{ {name} }}"))).collect();
      if !missing.is_empty() {
        out.insert_str(0, &format!("import type {{ {} }} from \"{HOST}\";\n", missing.join(", ")));
      }
      tree.insert(path, out);
    }
  }
}

/// Each `cookies.set(name, value, options)` of `text` as the one object FSR's takes.
fn with_options(path: &str, text: String) -> String {
  struct Sets(Vec<(Span, Span, Span, Span, bool)>);
  impl<'a> Visit<'a> for Sets {
    fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
      if let (Expression::StaticMemberExpression(method), [name, value, options]) = (&call.callee, call.arguments.as_slice()) {
        if method.property.name == "set" && matches!(&method.object, Expression::Identifier(id) if id.name == "cookies") {
          self.0.push((call.span, argument(name).span(), argument(value).span(), argument(options).span(), matches!(argument(options), Expression::ObjectExpression(_))));
        }
      }
      walk::walk_call_expression(self, call);
    }
  }
  let allocator = Allocator::default();
  let Ok(parsed) = parse(&allocator, path, &text) else { return text };
  let mut sets = Sets(Vec::new());
  sets.visit_program(&parsed.program);
  let mut edits = Edits::default();
  for (call, name, value, options, written) in sets.0 {
    let [call, name, value, options] = [call, name, value, options].map(|span| parsed.range(span));
    let rest = if written { text[options.clone()].trim_start_matches('{').trim_end_matches('}').trim().trim_end_matches(',').to_owned() } else { format!("...{}", &text[options]) };
    let rest = if rest.is_empty() { String::new() } else { format!(", {rest}") };
    edits.replace(call, format!("cookies.set({{ name: {}, value: {}{rest} }})", &text[name], &text[value]));
  }
  edits.apply(&text)
}

/// `export async function GET(request, { params })` in a `route.ts` as FSR's handler, which takes the context.
pub(crate) struct Handlers;

/// What a handler reads off its request.
struct Asked<'n> {
  request: Option<&'n str>,
  params: Option<&'n str>,
  /// Each read this pass writes with what stands for it and the context field it needs.
  writes: Vec<(Span, String, Option<&'static str>)>,
  /// `const { searchParams } = new URL(request.url)` or `request.nextUrl`: the names the query is held under.
  queries: Vec<(Span, String)>,
  other: Option<Span>,
}

impl Asked<'_> {
  fn is_request(&self, e: &Expression) -> bool {
    matches!(bare(e), Expression::Identifier(id) if self.request == Some(id.name.as_str()))
  }

  /// `request.nextUrl` or `new URL(request.url)`.
  fn is_url(&self, e: &Expression) -> bool {
    match bare(e) {
      Expression::StaticMemberExpression(member) => member.property.name == "nextUrl" && self.is_request(&member.object),
      Expression::NewExpression(made) => matches!(&made.callee, Expression::Identifier(id) if id.name == "URL") && matches!(made.arguments.as_slice(), [url] if matches!(bare(argument(url)), Expression::StaticMemberExpression(member) if member.property.name == "url" && self.is_request(&member.object))),
      _ => false,
    }
  }

  fn is_query(&self, e: &Expression) -> bool {
    match bare(e) {
      Expression::StaticMemberExpression(member) => member.property.name == "searchParams" && self.is_url(&member.object),
      Expression::Identifier(id) => self.queries.iter().any(|(_, name)| *name == id.name.as_str()),
      _ => false,
    }
  }

  fn is_params(&self, e: &Expression) -> bool {
    matches!(bare(e), Expression::Identifier(id) if self.params == Some(id.name.as_str()))
  }
}

impl<'a> Visit<'a> for Asked<'_> {
  fn visit_variable_declaration(&mut self, var: &js::VariableDeclaration<'a>) {
    if let [decl] = var.declarations.as_slice() {
      match (&decl.id, &decl.init) {
        (BindingPattern::ObjectPattern(object), Some(init)) if self.is_url(init) => {
          if let [only] = object.properties.as_slice() {
            if let (Some("searchParams"), BindingPattern::BindingIdentifier(name)) = (key_name(&only.key), &only.value) {
              return self.queries.push((var.span, name.name.to_string()));
            }
          }
        }
        (BindingPattern::BindingIdentifier(name), Some(init)) if self.is_query(init) => return self.queries.push((var.span, name.name.to_string())),
        _ => {}
      }
    }
    walk::walk_variable_declaration(self, var);
  }

  fn visit_expression(&mut self, e: &Expression<'a>) {
    match e {
      Expression::AwaitExpression(awaited) => {
        if self.is_params(&awaited.argument) {
          return self.writes.push((awaited.span, "params".to_owned(), Some("params")));
        }
        if let Expression::CallExpression(call) = bare(&awaited.argument) {
          if let (Expression::StaticMemberExpression(method), true) = (&call.callee, call.arguments.is_empty()) {
            if method.property.name == "json" && self.is_request(&method.object) {
              return self.writes.push((awaited.span, "input".to_owned(), Some("input")));
            }
          }
        }
      }
      Expression::CallExpression(call) => {
        if let (Expression::StaticMemberExpression(method), [key]) = (&call.callee, call.arguments.as_slice()) {
          if let (true, Expression::StringLiteral(key)) = (self.is_query(&method.object), bare(argument(key))) {
            let key = lossy(key.value);
            let field = if key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !key.starts_with(|c: char| c.is_ascii_digit()) { format!("query.{key}") } else { format!("query[{key:?}]") };
            match method.property.name.as_str() {
              "get" => return self.writes.push((call.span, field, Some("query"))),
              "has" => return self.writes.push((call.span, format!("({field} !== undefined)"), Some("query"))),
              _ => {}
            }
          }
        }
      }
      Expression::StaticMemberExpression(member) if self.is_request(&member.object) => match member.property.name.as_str() {
        "headers" => return self.writes.push((member.span, "headers".to_owned(), Some("headers"))),
        "cookies" => return self.writes.push((member.span, "cookies".to_owned(), Some("cookies"))),
        _ => {}
      },
      Expression::Identifier(id) => {
        if self.is_params(e) {
          return self.writes.push((id.span, "params".to_owned(), Some("params")));
        }
        if self.is_request(e) || self.is_query(e) {
          self.other.get_or_insert(id.span);
        }
      }
      _ => {}
    }
    walk::walk_expression(self, e);
  }
}

/// Every `NextResponse.json(...)`, `NextResponse.redirect(...)` and `new NextResponse(...)`, whose names a `Response` has too.
struct Answers<'n> {
  name: &'n str,
  names: Vec<Span>,
  /// A redirect's `new URL("/x", request.url)` with the path alone.
  addresses: Vec<(Span, Span)>,
}

impl<'a> Visit<'a> for Answers<'_> {
  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let Expression::StaticMemberExpression(method) = &call.callee {
      if matches!(&method.object, Expression::Identifier(id) if id.name == self.name) && method.property.name == "redirect" {
        if let Some(Expression::NewExpression(url)) = call.arguments.first().map(|a| bare(argument(a))) {
          if let (true, [to, _]) = (matches!(&url.callee, Expression::Identifier(id) if id.name == "URL"), url.arguments.as_slice()) {
            self.addresses.push((url.span, argument(to).span()));
          }
        }
      }
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_identifier_reference(&mut self, id: &js::IdentifierReference<'a>) {
    if id.name == self.name {
      self.names.push(id.span);
    }
  }
}

impl Pass for Handlers {
  fn name(&self) -> &'static str {
    "next-handlers"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let routes: Vec<String> = scripts(tree).into_iter().filter(|path| path.starts_with("app/routes/") && path.rsplit('/').next().is_some_and(|file| file.starts_with("route."))).collect();
    for path in routes {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      let ts = path.ends_with(".ts") || path.ends_with(".tsx");
      let server = imported(&parsed, "next/server");
      let mut edits = Edits::default();
      let mut typed = false;
      let mut changed = false;
      for item in parsed.body() {
        let Statement::ExportDeclaration(export) = item else { continue };
        let Declaration::FunctionDeclaration(function) = &export.declaration else { continue };
        let (Some(id), Some(body)) = (&function.id, &function.body) else { continue };
        if !HANDLER_METHODS.contains(&id.name.as_str()) || function.params.items.is_empty() {
          continue;
        }
        let request = match &function.params.items[0].pattern {
          BindingPattern::BindingIdentifier(name) => Some(name.name.as_str()),
          _ => None,
        };
        let params = match function.params.items.get(1).map(|p| &p.pattern) {
          Some(BindingPattern::ObjectPattern(object)) => object.properties.iter().find_map(|p| match (key_name(&p.key), &p.value) {
            (Some("params"), BindingPattern::BindingIdentifier(name)) => Some(name.name.as_str()),
            _ => None,
          }),
          _ => None,
        };
        let mut asked = Asked { request, params, writes: Vec::new(), queries: Vec::new(), other: None };
        for stmt in &body.statements {
          asked.visit_statement(stmt);
        }
        if let Some(span) = asked.other.or_else(|| (request.is_none() || (function.params.items.len() > 1 && params.is_none())).then_some(function.params.span)) {
          report.note(&path, parsed.line(span), format!("`{}` reads its request in a way this pass does not write; an FSR handler takes the context: `input` the body, `query`, `params`, `headers` and `cookies`", id.name));
          continue;
        }
        let fields: BTreeSet<&str> = asked.writes.iter().filter_map(|(_, _, field)| *field).collect();
        let ty = match (ts, route_pattern(&path)) {
          (true, Some(pattern)) => format!(": HandlerCtx<{}, {pattern:?}>", if fields.contains("input") { "any" } else { "void" }),
          (true, None) => format!(": HandlerCtx<{}>", if fields.contains("input") { "any" } else { "void" }),
          (false, _) => String::new(),
        };
        let at = parsed.range(function.params.span);
        let taken = if fields.is_empty() { "()".to_owned() } else { format!("({{ {} }}{ty})", fields.into_iter().collect::<Vec<_>>().join(", ")) };
        typed |= taken.contains("HandlerCtx");
        edits.replace(at, taken);
        for (span, _) in &asked.queries {
          edits.replace(line_range(&text, parsed.range(*span)), "");
        }
        for (span, with, _) in asked.writes {
          edits.replace(parsed.range(span), with);
        }
        changed = true;
      }
      if let Some(name) = local_of(&server, "NextResponse") {
        let mut answers = Answers { name, names: Vec::new(), addresses: Vec::new() };
        answers.visit_program(&parsed.program);
        for (whole, to) in answers.addresses {
          edits.replace(parsed.range(whole), &text[parsed.range(to)]);
        }
        for span in answers.names {
          edits.replace(parsed.range(span), "Response");
        }
        changed = true;
      }
      if !changed {
        continue;
      }
      let out = edits.apply(&text);
      let allocator = Allocator::default();
      let Ok(after) = parse(&allocator, &path, &out) else { continue };
      let used: BTreeSet<String> = names_in(&after).into_iter().map(|(_, name)| name).collect();
      let gone: BTreeSet<String> = server.iter().map(|(local, _)| local.clone()).filter(|name| !used.contains(name)).collect();
      let mut imports = Edits::default();
      drop_imports(&out, &after, "next/server", &gone, &mut imports);
      let mut out = tidy(&imports.apply(&out));
      if typed {
        out.insert_str(0, &format!("import type {{ HandlerCtx }} from \"{HOST}\";\n"));
      }
      tree.insert(path, out);
    }
  }
}

/// Takes the packages that run only inside Next.js out of what `fsr add` is told to vendor, each with a note.
pub(crate) fn leave_out_nexts(report: &mut Report) {
  let names: Vec<String> = report.packages.keys().filter(|name| name.starts_with("@next/") || name.as_str() == "next-plausible").cloned().collect();
  for name in names {
    report.packages.remove(&name);
    report.note("package.json", 0, format!("`{name}` runs inside Next.js, so it is not among the packages to add; take its imports out. A script it loaded is a `scriptTag` row in the route's `meta` head"));
  }
}

/// Before the promises and the types: what React 19's types and the build take in another form. `JSX.Element` is `React.JSX.Element`, `useRef<T>()` is given its `undefined`, an import of `server-only` or `client-only` goes and a relative import loses its `.ts`.
pub(crate) struct React19;

impl Pass for React19 {
  fn name(&self) -> &'static str {
    "next-react-19"
  }

  fn run(&self, tree: &mut Tree, _report: &mut Report) {
    struct Found<'p, 'a> {
      parsed: &'p crate::syntax::Parsed<'a>,
      typed: bool,
      bound: bool,
      edits: Edits,
    }
    impl<'a> Visit<'a> for Found<'_, 'a> {
      fn visit_ts_type_name(&mut self, name: &js::TSTypeName<'a>) {
        if let js::TSTypeName::QualifiedName(qualified) = name {
          if let js::TSTypeName::IdentifierReference(root) = &qualified.left {
            if root.name == "JSX" && !self.bound {
              let at = self.parsed.range(root.span).start;
              self.edits.replace(at..at, "React.");
            }
          }
        }
        walk::walk_ts_type_name(self, name);
      }

      fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
        let named = matches!(&call.callee, Expression::Identifier(id) if id.name == "useRef") || matches!(&call.callee, Expression::StaticMemberExpression(member) if member.property.name == "useRef" && matches!(&member.object, Expression::Identifier(id) if id.name == "React"));
        if self.typed && named && call.arguments.is_empty() {
          let end = self.parsed.range(call.span).end - 1;
          self.edits.replace(end..end, "undefined");
          if let Some([ty]) = call.type_arguments.as_ref().map(|types| types.params.as_slice()) {
            let end = self.parsed.range(ty.span()).end;
            self.edits.replace(end..end, " | undefined");
          }
        }
        walk::walk_call_expression(self, call);
      }
    }
    for path in scripts(tree) {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      let bound = parsed.body().iter().any(|item| matches!(item, Statement::ImportDeclaration(import) if crate::syntax::import_specifiers(import).iter().any(|specifier| specifier.local().name == "JSX")));
      let mut found = Found { parsed: &parsed, typed: path.ends_with(".ts") || path.ends_with(".tsx"), bound, edits: Edits::default() };
      found.visit_program(&parsed.program);
      for item in parsed.body() {
        let Statement::ImportDeclaration(import) = item else { continue };
        let source = lossy(import.source.value);
        if source == "server-only" || source == "client-only" {
          found.edits.replace(line_range(&text, parsed.range(import.span)), "");
        } else if source.starts_with('.') && !source.ends_with(".d.ts") {
          if let Some(stem) = source.strip_suffix(".tsx").or_else(|| source.strip_suffix(".ts")) {
            found.edits.replace(parsed.range(import.source.span), format!("{stem:?}"));
          }
        }
      }
      if !found.edits.is_empty() {
        let out = found.edits.apply(&text);
        tree.insert(path, out);
      }
    }
  }
}

/// Last: a page's props named for its route, a layout's `children` typed, a parameter of `meta` or `store` typed and a note on whatever still imports Next.
pub(crate) struct Leftovers;

fn instead(source: &str) -> &'static str {
  match source {
    "next/headers" => "`cookies` and `headers` are fields of the context a loader, an action, a route handler and the middleware take",
    "next/server" => "a route handler and the middleware take the context and answer a `Response`",
    "next/dynamic" => "import the component and place it as `<Island when=\"visible\">` to load its script late",
    source if source.starts_with("next/legacy") => "`Picture` from `@snapfire/fsr/components` is the image",
    "next/cache" => "`invalidate` from `@snapfire/fsr/host` drops what `cached` kept",
    _ => "FSR has no counterpart this pass writes",
  }
}

/// Each untyped destructured first parameter of an exported function.
fn untyped<'p, 'a>(function: &'p js::FormalParameters<'a>) -> Option<(&'p js::ObjectPattern<'a>, Vec<String>)> {
  let [only] = function.items.as_slice() else { return None };
  let (BindingPattern::ObjectPattern(object), None) = (&only.pattern, &only.type_annotation) else { return None };
  Some((object, object.properties.iter().filter_map(|p| key_name(&p.key).map(str::to_owned)).collect()))
}

/// The one parameter of a function when it has no type, destructured or named.
fn open_parameter(function: &js::FormalParameters) -> Option<Span> {
  let [only] = function.items.as_slice() else { return None };
  (only.type_annotation.is_none() && only.initializer.is_none() && matches!(only.pattern, BindingPattern::ObjectPattern(_) | BindingPattern::BindingIdentifier(_))).then(|| only.pattern.span())
}

/// Notes that the application was not checked strictly, which FSR's check always is.
fn strictness(tree: &Tree, report: &mut Report) {
  let typed = tree.text("tsconfig.json").map(|text| crate::config::lenient_json(text).and_then(|json| json.get("compilerOptions").and_then(|options| options.get("strict")).and_then(serde_json::Value::as_bool)).unwrap_or(false));
  match typed {
    Some(true) => {}
    None if !tree.paths().any(|path| path.ends_with(".js") || path.ends_with(".jsx")) || tree.paths().any(|path| path.ends_with(".tsx")) => {}
    Some(false) => report.note("tsconfig.json", 0, "the application was not checked with `strict` and `fsr check` always is: a parameter it names needs a type written and a value that may be null needs a check"),
    None => report.note("package.json", 0, "the application was JavaScript. Its loaders, actions and route handlers are TypeScript now and `fsr check` is strict, so a parameter it names in one needs a type written"),
  }
}

/// First, while the application's own files are where they were.
pub(crate) struct Strictness;

impl Pass for Strictness {
  fn name(&self) -> &'static str {
    "next-strictness"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    strictness(tree, report);
  }
}

impl Pass for Leftovers {
  fn name(&self) -> &'static str {
    "next-leftovers"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    for path in scripts(tree).into_iter().filter(|path| path.starts_with("app/")) {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      let mut edits = Edits::default();
      let mut head = String::new();
      let of_next = imported(&parsed, "next");
      if let (Some("page"), true) = (route_kind(&path), of_next.iter().any(|(_, name)| PROPS_TYPES.contains(&name.as_str()))) {
        struct Inferred<'n>(&'n [(String, String)], Vec<Span>);
        impl<'a> Visit<'a> for Inferred<'_> {
          fn visit_ts_type(&mut self, ty: &TSType<'a>) {
            if type_name(ty).is_some_and(|name| self.0.iter().any(|(local, imported)| local == name && PROPS_TYPES.contains(&imported.as_str()))) {
              return self.1.push(ty.span());
            }
            walk::walk_ts_type(self, ty);
          }
        }
        let mut inferred = Inferred(&of_next, Vec::new());
        inferred.visit_program(&parsed.program);
        let props = props_name(&route_id(&path));
        for span in inferred.1 {
          edits.replace(parsed.range(span), props.clone());
        }
        drop_imports(&text, &parsed, "next", &of_next.iter().filter(|(_, name)| PROPS_TYPES.contains(&name.as_str())).map(|(local, _)| local.clone()).collect(), &mut edits);
        head.push_str(&format!("import type {{ {props} }} from \"@generated/client\";\n"));
      }
      if path.ends_with(".tsx") && route_kind(&path) == Some("layout") {
        let default = parsed.body().iter().find_map(|item| match item {
          Statement::ExportDefaultDeclaration(e) => match &e.declaration {
            js::ExportDefaultDeclarationKind::FunctionDeclaration(f) => Some(&*f.params),
            _ => None,
          },
          _ => None,
        });
        if let Some((object, names)) = default.and_then(untyped) {
          let end = parsed.range(object.span).end;
          let fields: Vec<String> = names.iter().map(|name| if name == "children" { "children: React.ReactNode".to_owned() } else { format!("{name}: any") }).collect();
          edits.replace(end..end, format!(": {{ {} }}", fields.join("; ")));
        }
      }
      if path.ends_with(route_files::LOADER_ENDING) && path.ends_with(".ts") {
        let mut loads = false;
        let mut takes_ctx = false;
        let mut open: Vec<(usize, Vec<String>)> = Vec::new();
        for item in parsed.body() {
          let Statement::ExportDeclaration(export) = item else { continue };
          match &export.declaration {
            Declaration::FunctionDeclaration(f) if f.id.as_ref().is_some_and(|id| id.name == "load") => {
              loads = true;
              if let Some(end) = open_parameter(&f.params) {
                let end = parsed.range(end).end;
                edits.replace(end..end, format!(": {}", crate::lift::ctx_type(&path)));
                takes_ctx = !text.contains("import type { Ctx }");
              }
            }
            Declaration::VariableDeclaration(var) => {
              for decl in &var.declarations {
                let (BindingPattern::BindingIdentifier(name), Some(Expression::ArrowFunctionExpression(arrow))) = (&decl.id, &decl.init) else { continue };
                loads |= name.name == "load";
                if name.name == "load" {
                  if let Some(end) = open_parameter(&arrow.params) {
                    let end = parsed.range(end).end;
                    edits.replace(end..end, format!(": {}", crate::lift::ctx_type(&path)));
                    takes_ctx = !text.contains("import type { Ctx }");
                  }
                }
                if matches!(name.name.as_str(), "meta" | "store") {
                  open.extend(untyped(&arrow.params).map(|(object, names)| (parsed.range(object.span).end, names)));
                }
              }
            }
            _ => {}
          }
        }
        if takes_ctx {
          head.push_str(&format!("import type {{ Ctx }} from \"{HOST}\";\n"));
        }
        if !open.is_empty() {
          let data = if loads { "DataOf<typeof load>" } else { "{}" };
          for (end, names) in open {
            let route = match (names.iter().any(|name| name == "params"), route_pattern(&path)) {
              (true, Some(pattern)) if path.rsplit('/').next().is_some_and(|file| file.starts_with("page.")) => format!(", {pattern:?}"),
              _ => String::new(),
            };
            edits.replace(end..end, format!(": MetaCtx<{data}{route}>"));
          }
          head.push_str(&format!("import type {{ {}MetaCtx }} from \"{HOST}\";\n", if loads { "DataOf, " } else { "" }));
        }
      }
      let out = match edits.is_empty() {
        true => text,
        false => {
          let out = format!("{head}{}", tidy(&edits.apply(&text)));
          tree.insert(path.clone(), out.clone());
          out
        }
      };
      let allocator = Allocator::default();
      let Ok(after) = parse(&allocator, &path, &out) else { continue };
      let route = path.starts_with("app/routes/") && path.rsplit('/').next().is_some_and(|file| file.starts_with("route."));
      if let Some(default) = after.body().iter().find(|item| route && matches!(item, Statement::ExportDefaultDeclaration(_))) {
        report.note(&path, after.line(default.span()), "the handler still takes `(req, res)`; an FSR `route.ts` exports `GET`, `POST` and the rest, each taking the context, `{ input, query, params, headers, cookies }`. Each returns a `Response`");
      }
      for item in after.body() {
        let Statement::ImportDeclaration(import) = item else { continue };
        let source = lossy(import.source.value);
        let node = ["fs", "path", "crypto", "url", "os", "http", "https", "child_process", "stream", "util", "zlib", "net", "worker_threads", "events", "buffer"];
        if source.starts_with("node:") || source.split('/').next().is_some_and(|name| node.contains(&name)) {
          report.note(&path, after.line(import.span), format!("imports Node's `{source}`: FSR runs no Node, so what it does goes behind a service method the loader, the action or the handler calls"));
        }
        if (source == "next" || source.starts_with("next/")) && !report.notes.iter().any(|note| note.file == path) {
          report.note(&path, after.line(import.span), format!("still imports `{source}`; {}", instead(&source)));
        }
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use crate::{migrate, Tree};

  fn tree(files: &[(&str, &str)]) -> Tree {
    let mut t = Tree::new();
    for (path, text) in files {
      t.insert(*path, *text);
    }
    t
  }

  const PACKAGE: (&str, &str) = ("package.json", r#"{ "dependencies": { "next": "latest", "msw": "^2 || ^3", "@next/third-parties": "latest" } }"#);

  #[test]
  fn what_react_19s_types_and_the_build_refuse_is_written_the_way_they_take_it() {
    let page = "\"use client\";\nimport \"client-only\";\nimport { useRef } from \"react\";\nimport { size } from \"./size.ts\";\n\nexport default function Page(): JSX.Element {\n  const box = useRef<HTMLDivElement>();\n  return <div ref={box as never}>{size}</div>;\n}\n";
    let (out, _) = migrate(&tree(&[PACKAGE, ("app/page.tsx", page), ("app/size.ts", "export const size = 1;\n")]));
    let text = out.text("app/routes/page.tsx").unwrap();
    assert!(text.contains("Page(): React.JSX.Element"), "{text}");
    assert!(text.contains("useRef<HTMLDivElement | undefined>(undefined)"), "{text}");
    assert!(!text.contains("client-only") && text.contains("from \"./size\""), "{text}");
  }

  #[test]
  fn a_package_is_added_by_each_module_the_project_imports_and_one_of_nexts_is_not() {
    let (_, report) = migrate(&tree(&[PACKAGE, ("app/page.tsx", "import { http } from \"msw\";\nimport { setupServer } from \"msw/node\";\nimport { GoogleAnalytics } from \"@next/third-parties/google\";\n\nexport default function Page() {\n  return <p>{String(http)}{String(setupServer)}<GoogleAnalytics gaId=\"a\" /></p>;\n}\n")]));
    assert_eq!(report.specs(), ["'msw@^2 || ^3'", "'msw@^2 || ^3/node'"]);
    assert!(report.notes.iter().any(|note| note.message.contains("`@next/third-parties` runs inside Next.js")), "{:?}", report.notes);
  }

  #[test]
  fn an_application_that_was_not_checked_strictly_is_told_that_fsr_is_strict() {
    let page = ("app/page.tsx", "export default function Page() {\n  return <p>a</p>;\n}\n");
    let said = |tsconfig: &str| migrate(&tree(&[PACKAGE, page, ("tsconfig.json", tsconfig)])).1.notes.iter().any(|note| note.file == "tsconfig.json" && note.message.contains("`strict`"));
    assert!(said("{ \"compilerOptions\": { \"strict\": false } }") && said("{}"));
    assert!(!said("{ \"compilerOptions\": { \"strict\": true } }"));
    let (_, report) = migrate(&tree(&[PACKAGE, ("pages/index.js", "export default function Page() {\n  return <p>a</p>;\n}\n")]));
    assert!(report.notes.iter().any(|note| note.message.starts_with("the application was JavaScript")), "{:?}", report.notes);
  }
}
