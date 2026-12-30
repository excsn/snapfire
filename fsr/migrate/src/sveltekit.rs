//! SvelteKit: the file layout, then each `load` as an FSR loader. A route file keeps its language: `+page.svelte` is `page.svelte`. A page keeps reading `data`, since the loader hands what `load` returned over under that name.

use std::collections::BTreeMap;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Declaration, Expression, ImportDeclarationSpecifier, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::LogicalOperator;

use snapfire_fsr_core::context::route_files;

use crate::edit::Edits;
use crate::items::{import_text, line_range, local};
use crate::relocate::{relocate, script_blocks, Aliases};
use crate::sveltekit_exchange::Names;
use crate::syntax::{argument, export_ident, import_specifiers, key_name, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

pub(crate) fn passes() -> Vec<Box<dyn Pass>> {
  vec![Box::new(crate::svelte_i18n::SvelteI18n), Box::new(crate::paraglide::Paraglide), Box::new(Layout), Box::new(crate::sveltekit_types::Types), Box::new(crate::modules::Stylesheets), Box::new(crate::sveltekit_actions::Actions), Box::new(Loads), Box::new(crate::sveltekit_head::Head), Box::new(crate::sveltekit_handlers::Handlers), Box::new(Components)]
}

const ROUTES: &str = "src/routes/";
const KIT: &str = "@sveltejs/kit";
const HOST: &str = "@snapfire/fsr/host";

/// What a route directory's file is called in FSR. `None` leaves the name as it is.
fn route_file(name: &str, server_beside: bool) -> Option<(String, Option<&'static str>)> {
  let (stem, ext) = name.rsplit_once('.')?;
  let script = matches!(ext, "js" | "ts");
  let broke_out = "it breaks out of the layouts above it; in FSR a route file takes every layout on its path, so move it into a route group that sits outside the ones it left";
  Some(match (stem, ext) {
    ("+page", "svelte") => (format!("{}.svelte", route_files::PAGE), None),
    ("+layout", "svelte") => (format!("{}.svelte", route_files::LAYOUT), None),
    ("+error", "svelte") => ("error.svelte".to_owned(), None),
    (stem, "svelte") if stem.starts_with("+page@") => (format!("{}.svelte", route_files::PAGE), Some(broke_out)),
    (stem, "svelte") if stem.starts_with("+layout@") => (format!("{}.svelte", route_files::LAYOUT), Some(broke_out)),
    ("+page.server", _) if script => (route_files::PAGE_LOADER.to_owned(), None),
    ("+layout.server", _) if script => (route_files::LAYOUT_LOADER.to_owned(), None),
    ("+page", _) if script && !server_beside => (route_files::PAGE_LOADER.to_owned(), None),
    ("+layout", _) if script && !server_beside => (route_files::LAYOUT_LOADER.to_owned(), None),
    ("+page" | "+layout", _) if script => return None,
    ("+server", _) if script => (route_files::HANDLER.to_owned(), None),
    _ => return None,
  })
}

/// The route group a page that breaks out of its layouts moves into.
const RESET_GROUP: &str = "(reset)";

/// How many of the directories of `dir` a page there keeps the layouts of, when a `+page@<name>.svelte` in it breaks out of the rest: none for `+page@.svelte`, those up to `<name>` otherwise. None when the directory has no such page or names a directory that is not above it.
fn reset_of(tree: &Tree, dir: &str) -> Option<usize> {
  let prefix = format!("{ROUTES}{}", if dir.is_empty() { String::new() } else { format!("{dir}/") });
  let target = tree.paths().find_map(|path| path.strip_prefix(&prefix)?.strip_prefix("+page@")?.strip_suffix(".svelte").filter(|target| !target.contains('/')).map(str::to_owned))?;
  let segments: Vec<&str> = dir.split('/').filter(|segment| !segment.is_empty()).collect();
  match target.as_str() {
    "" => Some(0),
    named => segments.iter().rposition(|segment| *segment == named).map(|at| at + 1),
  }
}

/// Moves `src/routes/` to `app/routes/`, the rest of `src/` to `app/src/` and `static/` to `app/public/`, renaming each route file. Imports are rewritten to follow. Everything else configures SvelteKit or its tooling and is left out.
struct Layout;

impl Pass for Layout {
  fn name(&self) -> &'static str {
    "sveltekit-layout"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let mut moves = BTreeMap::new();
    for path in tree.paths() {
      if let Some(rest) = path.strip_prefix(ROUTES) {
        let (dir, name) = rest.rsplit_once('/').map_or(("", rest), |(dir, name)| (dir, name));
        let mut segments = Vec::new();
        for segment in dir.split('/').filter(|segment| !segment.is_empty()) {
          match segment.strip_prefix('[').and_then(|inner| inner.strip_suffix(']')) {
            Some(inner) if inner.starts_with('[') => {
              report.note(path, 0, format!("`{segment}` is an optional parameter, which an FSR route has no form for; the route is `[{}]` now, so make a second one without the segment", inner.trim_matches(['[', ']'])));
              segments.push(format!("[{}]", inner.trim_matches(['[', ']'])));
            }
            Some(inner) if inner.contains('=') => {
              let (param, matcher) = inner.split_once('=').expect("checked");
              report.note(path, 0, format!("`{segment}` matches only what `src/params/{matcher}` accepts; the route is `[{param}]` now, so check the parameter in the loader and fail `not_found` when it does not fit"));
              segments.push(format!("[{param}]"));
            }
            _ => segments.push(segment.to_owned()),
          }
        }
        // A page that breaks out of the layouts above it, `+page@.svelte` or `+page@(app).svelte`, moves with its loader into a route group beside the directories whose layouts it left. A group adds nothing to the address.
        let page_family = name.starts_with("+page");
        let reset = page_family.then(|| reset_of(tree, dir)).flatten();
        let moved_out = match &reset {
          Some(kept) if *kept < segments.len() => {
            segments.insert(*kept, RESET_GROUP.to_owned());
            true
          }
          _ => false,
        };
        let beside = |stem: &str| ["js", "ts"].iter().any(|ext| tree.contains(&format!("{}{}{stem}.{ext}", ROUTES, if dir.is_empty() { String::new() } else { format!("{dir}/") })));
        let universal = matches!(name.rsplit_once('.'), Some(("+page" | "+layout", "js" | "ts")));
        let server_beside = universal && beside(&format!("{}.server", name.rsplit_once('.').map_or(name, |(stem, _)| stem)));
        if universal && server_beside {
          report.note(path, 0, "this route has a server `load` beside this one; an FSR route has one loader, so what this file adds to the server's data was left out and belongs in that loader");
          continue;
        }
        let to = match route_file(name, server_beside) {
          Some((renamed, note)) => {
            if let Some(note) = note.filter(|_| !moved_out) {
              report.note(path, 0, note);
            }
            renamed
          }
          None => name.to_owned(),
        };
        segments.push(to);
        moves.insert(path.to_owned(), format!("app/routes/{}", segments.join("/")));
      } else if let Some(rest) = path.strip_prefix("static/") {
        moves.insert(path.to_owned(), format!("app/public/{rest}"));
      } else if path.starts_with("app/locales/") && path.ends_with(".yaml") {
        // A catalog a translation pass wrote where FSR reads it.
        moves.insert(path.to_owned(), path.to_owned());
      } else if path.starts_with("src/hooks.") {
        report.note(path, 0, "a hooks file; what `handle` does to each request belongs in `app/middleware.ts`, which takes the request and answers a `Response` or lets the route run");
      } else if path.starts_with("src/params/") {
        report.note(path, 0, "a parameter matcher; an FSR route takes any value for a parameter, so the check belongs in the loader");
      } else if path == "src/app.html" {
        report.note(path, 0, "the document; FSR writes it from `[document]` in the configuration and the root layout, so what this file adds to `<head>` belongs there");
      } else if path == "src/error.html" {
        report.note(path, 0, "the page SvelteKit shows when nothing else can render; FSR's is `app/routes/error.svelte`");
      } else if path.starts_with("src/service-worker") {
        report.note(path, 0, "a service worker; FSR serves one of its own when the configuration has `[pwa]`");
      } else if path.starts_with("src/instrumentation.server.") {
        report.note(path, 0, "SvelteKit's instrumentation file, which FSR does not run");
      } else if path == "src/app.d.ts" {
        // SvelteKit's own `App` namespace, which nothing in FSR reads.
      } else if path.starts_with("src/") && !path.starts_with("src/lib/") && (path.contains(".test.") || path.contains(".spec.")) {
        report.note(path, 0, "a test, which was left out; `fsr test` runs the tests under `app/tests/`");
      } else if let Some(rest) = path.strip_prefix("src/") {
        moves.insert(path.to_owned(), format!("app/src/{rest}"));
      }
    }
    let aliases = Aliases::read(tree).configured(tree, report).with("$lib/*", "src/lib/*").with("$lib", "src/lib/index").with("#lib/*", "src/lib/*").with("#lib", "src/lib/index");
    *tree = relocate(tree, &moves, &aliases, report);
  }
}

/// The `load` a loader module exports: where `async` goes when it is missing, its parameters and its body.
struct Load<'p, 'a> {
  asynchronous: bool,
  /// Where `async ` is written: before `function` or before an arrow's parameters.
  head: u32,
  params: &'p js::FormalParameters<'a>,
  body: LoadBody<'p, 'a>,
}

enum LoadBody<'p, 'a> {
  Block(&'p js::FunctionBody<'a>),
  /// An arrow whose body is one expression.
  Expression(&'p Expression<'a>),
}

fn load_of<'p, 'a>(parsed: &'p Parsed<'a>) -> Option<Load<'p, 'a>> {
  for item in parsed.body() {
    let Statement::ExportDeclaration(export) = item else { continue };
    match &export.declaration {
      Declaration::FunctionDeclaration(function) if function.id.as_ref().is_some_and(|id| id.name == "load") => {
        let body = function.body.as_ref()?;
        return Some(Load { asynchronous: function.r#async, head: function.span.start, params: &function.params, body: LoadBody::Block(body) });
      }
      Declaration::VariableDeclaration(var) => {
        for declarator in &var.declarations {
          if !matches!(&declarator.id, BindingPattern::BindingIdentifier(id) if id.name == "load") {
            continue;
          }
          return match declarator.init.as_ref()? {
            Expression::ArrowFunctionExpression(arrow) => {
              let body = match &arrow.body {
                js::ArrowFunctionBody::FunctionBody(body) => LoadBody::Block(body),
                body => LoadBody::Expression(body.as_expression()?),
              };
              Some(Load { asynchronous: arrow.r#async, head: arrow.span.start, params: &arrow.params, body })
            }
            Expression::FunctionExpression(function) => Some(Load { asynchronous: function.r#async, head: function.span.start, params: &function.params, body: LoadBody::Block(function.body.as_ref()?) }),
            _ => None,
          };
        }
      }
      _ => {}
    }
  }
  None
}

/// What `load` does that the pass rewrites or notes: each `return` of its own, each read of `url.searchParams.get("key")` and each call of a function `@sveltejs/kit` exports.
struct Body<'n> {
  url: Option<&'n str>,
  kit: &'n [(String, String)],
  depth: usize,
  returns: Vec<(Span, Option<Span>)>,
  /// A query read: the whole call and its key.
  queries: Vec<(Span, String)>,
  /// The left side of each `??` and `||`, whose right side stands in for a value that is not there.
  defaulted: Vec<Span>,
  /// Whether `url` is read any other way.
  url_other: bool,
  /// A call of a kit function: the call, the function's own name and each argument.
  calls: Vec<(Span, String, Vec<Span>)>,
  /// A `throw` of a call of a kit function: the statement and the call. FSR's `fail` is a statement.
  thrown: Vec<(Span, Span)>,
}

/// Where `expression` is written, without the parentheses around it.
pub(crate) fn bare_span(expression: &Expression) -> Span {
  match expression {
    Expression::ParenthesizedExpression(inner) => bare_span(&inner.expression),
    other => other.span(),
  }
}

/// The read of the query parameter `key`: `query.page`, with the `null` SvelteKit answers for one that is not there unless a default follows.
pub(crate) fn query_read(key: &str, defaulted: bool) -> String {
  let plain = key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !key.starts_with(|c: char| c.is_ascii_digit());
  let read = if plain { format!("query.{key}") } else { format!("query[{key:?}]") };
  if defaulted { read } else { format!("({read} ?? null)") }
}

impl<'a> Visit<'a> for Body<'_> {
  fn visit_logical_expression(&mut self, logical: &js::LogicalExpression<'a>) {
    if matches!(logical.operator, LogicalOperator::Coalesce | LogicalOperator::Or) {
      self.defaulted.push(bare_span(&logical.left));
    }
    walk::walk_logical_expression(self, logical);
  }

  fn visit_function(&mut self, function: &js::Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
    self.depth += 1;
    walk::walk_function(self, function, flags);
    self.depth -= 1;
  }

  fn visit_arrow_function_expression(&mut self, arrow: &js::ArrowFunctionExpression<'a>) {
    self.depth += 1;
    walk::walk_arrow_function_expression(self, arrow);
    self.depth -= 1;
  }

  fn visit_return_statement(&mut self, statement: &js::ReturnStatement<'a>) {
    if self.depth == 0 {
      self.returns.push((statement.span, statement.argument.as_ref().map(GetSpan::span)));
    }
    walk::walk_return_statement(self, statement);
  }

  fn visit_throw_statement(&mut self, statement: &js::ThrowStatement<'a>) {
    if let Expression::CallExpression(call) = &statement.argument {
      if matches!(&call.callee, Expression::Identifier(callee) if self.kit.iter().any(|(local, _)| *local == callee.name.as_str())) {
        self.thrown.push((statement.span, call.span));
      }
    }
    walk::walk_throw_statement(self, statement);
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let (Some(url), Expression::StaticMemberExpression(get), [key]) = (self.url, &call.callee, call.arguments.as_slice()) {
      if let (Expression::StaticMemberExpression(params), "get", Expression::StringLiteral(key)) = (&get.object, get.property.name.as_str(), argument(key)) {
        if params.property.name == "searchParams" && matches!(&params.object, Expression::Identifier(id) if id.name == url) {
          self.queries.push((call.span, lossy(key.value)));
          return;
        }
      }
    }
    if let Expression::Identifier(callee) = &call.callee {
      if let Some((_, imported)) = self.kit.iter().find(|(local, _)| *local == callee.name.as_str()) {
        self.calls.push((call.span, imported.clone(), call.arguments.iter().map(|arg| argument(arg).span()).collect()));
      }
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    self.url_other |= self.url == Some(identifier.name.as_str());
  }
}

/// Whether every bracket `text` closes is one it opened, so parentheses taken off around it wrapped the whole of it.
fn balanced(text: &str) -> bool {
  let mut depth = 0i32;
  for c in text.chars() {
    match c {
      '(' | '[' | '{' => depth += 1,
      ')' | ']' | '}' => depth -= 1,
      _ => {}
    }
    if depth < 0 {
      return false;
    }
  }
  depth == 0
}

/// The failure kind FSR answers the HTTP status `status` with, when it is written as a number.
fn failure_kind(status: &str) -> Option<&'static str> {
  status.trim().parse::<u16>().ok().filter(|status| (400..600).contains(status)).map(|status| snapfire_fsr_core::ext::FailureKind::from_status(status).as_str())
}

/// What an FSR loader's context has no field for, with where the same thing is read.
fn context_note(name: &str) -> Option<&'static str> {
  Some(match name {
    "locals" => "what a hook left for the request is read from `session` or `identity`",
    "parent" => "a page does not read its layout's data: load what both need in each loader or share it through the store",
    "depends" | "untrack" => "a loader runs again on every navigation and after every action, with nothing to register",
    "setHeaders" => "a loader sets a header with `response.headers.set(name, value)`, one at a time",
    "request" | "route" | "platform" | "isDataRequest" => "the loader takes `params`, `query`, `headers`, `cookies`, `session`, `identity` and `services`",
    _ => return None,
  })
}

/// Where a route's server file is kept when nothing in it is a loader: a name no route file has.
fn kept_name(path: &str) -> String {
  let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
  format!("{dir}/sveltekit.{}", file.replace(".loader.ts", ".ts"))
}

/// Whether `parsed` exports something named `load`, whatever it is.
fn exports_load(parsed: &Parsed) -> bool {
  parsed.body().iter().any(|item| match item {
    Statement::ExportDeclaration(export) => match &export.declaration {
      Declaration::VariableDeclaration(var) => var.declarations.iter().any(|declarator| matches!(&declarator.id, BindingPattern::BindingIdentifier(id) if id.name == "load")),
      _ => false,
    },
    Statement::ExportNamedDeclaration(export) => export.specifiers.iter().any(|specifier| export_ident(&specifier.exported) == Some("load")),
    _ => false,
  })
}

/// Makes each migrated `load` an FSR loader: `async`, answering `{ data }` so a page reads `data` as it did, with `fetch` the global one, `url.searchParams.get("key")` read from `query` and `error(status)` a `fail` of that kind.
struct Loads;

impl Pass for Loads {
  fn name(&self) -> &'static str {
    "sveltekit-load"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let loaders: Vec<String> = tree.paths().filter(|path| path.starts_with("app/routes/") && (path.ends_with(route_files::PAGE_LOADER) || path.ends_with(route_files::LAYOUT_LOADER))).map(str::to_owned).collect();
    for path in loaders {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      let allocator = Allocator::default();
      let parsed = match parse(&allocator, &path, &text) {
        Ok(parsed) => parsed,
        Err(why) => {
          report.note(&path, 0, format!("does not parse, so its `load` was left as SvelteKit's: {why}"));
          continue;
        }
      };
      for item in parsed.body() {
        let Statement::ExportDeclaration(export) = item else { continue };
        let Declaration::VariableDeclaration(var) = &export.declaration else { continue };
        for declarator in &var.declarations {
          match &declarator.id {
            BindingPattern::BindingIdentifier(id) if id.name == "actions" => report.note(&path, parsed.line(export.span), "form actions; each becomes an export of `actions.ts` beside the page, `export const name = action(async ({ input }) => ...)`, taking the form's fields as its input"),
            BindingPattern::BindingIdentifier(id) if matches!(id.name.as_str(), "ssr" | "csr" | "prerender" | "trailingSlash") => report.note(&path, parsed.line(export.span), format!("the page option `{}`; FSR renders every page on the server and sends a page with nothing for the browser no script, with no option to set", id.name)),
            _ => {}
          }
        }
      }
      let Some(load) = load_of(&parsed) else {
        // What is left decides the file: page options alone say nothing FSR reads, anything else is kept under a name the build does not read.
        let only_options = parsed.body().iter().all(|item| match item {
          Statement::ExportDeclaration(export) => matches!(&export.declaration, Declaration::VariableDeclaration(var) if var.declarations.iter().all(|declarator| matches!(&declarator.id, BindingPattern::BindingIdentifier(id) if matches!(id.name.as_str(), "ssr" | "csr" | "prerender" | "trailingSlash")))),
          _ => false,
        });
        tree.remove(&path);
        if !only_options {
          let kept = kept_name(&path);
          let why = match exports_load(&parsed) {
            true => "exports a `load` that is not a function written in place, which the pass does not read",
            false => "exports no `load`",
          };
          report.note(&path, 0, format!("{why}, so the route has no loader; the file is kept as `{kept}`, which the build does not read"));
          tree.insert(kept, text);
        }
        continue;
      };
      let mut edits = Edits::default();
      if !load.asynchronous {
        edits.replace(load.head as usize..load.head as usize, "async ");
      }

      let mut url = None;
      let bound_as = |wanted: &str| match load.params.items.as_slice() {
        [param] => match &param.pattern {
          BindingPattern::ObjectPattern(pattern) => pattern.properties.iter().find_map(|property| match (key_name(&property.key), &property.value) {
            (Some(key), BindingPattern::BindingIdentifier(bound)) if key == wanted => Some(bound.name.to_string()),
            _ => None,
          }),
          _ => None,
        },
        _ => None,
      };
      let mut typed = false;
      let (cookies, request, set_headers) = (bound_as("cookies"), bound_as("request"), bound_as("setHeaders"));
      let names = Names { cookies: cookies.as_deref(), request: request.as_deref(), set_headers: set_headers.as_deref() };
      let exchange = match load.body {
        LoadBody::Block(block) => crate::sveltekit_exchange::scan(block, names),
        LoadBody::Expression(expression) => crate::sveltekit_exchange::scan_expression(expression, names),
      };
      if exchange.cookies() && !report.notes.iter().any(|note| note.file == path && note.message == crate::sveltekit_exchange::ENCODING) {
        report.note(&path, 0, crate::sveltekit_exchange::ENCODING);
      }
      if let [param] = load.params.items.as_slice() {
        match &param.pattern {
          BindingPattern::ObjectPattern(pattern) => {
            let mut kept = Vec::new();
            for property in &pattern.properties {
              let (Some(key), BindingPattern::BindingIdentifier(bound)) = (key_name(&property.key), &property.value) else {
                kept.push(text[parsed.range(property.span)].to_owned());
                continue;
              };
              match key {
                "fetch" if bound.name == "fetch" => {}
                "url" => {
                  url = Some(bound.name.to_string());
                  kept.push("query".to_owned());
                }
                "cookies" => kept.push(text[parsed.range(property.span)].to_owned()),
                "setHeaders" if exchange.sets_headers() => kept.push("response".to_owned()),
                "request" if !exchange.headers.is_empty() => {
                  kept.push("headers".to_owned());
                  if exchange.request_other.is_some() {
                    report.note(&path, parsed.line(property.span), "`load` reads `request` for more than its headers, which an FSR loader's context has no field for; the loader takes `params`, `query`, `headers`, `cookies`, `session`, `identity` and `services`");
                    kept.push(text[parsed.range(property.span)].to_owned());
                  }
                }
                other => {
                  if let Some(instead) = context_note(other) {
                    report.note(&path, parsed.line(property.span), format!("`load` takes `{other}`, which an FSR loader's context has no field for; {instead}"));
                  }
                  kept.push(text[parsed.range(property.span)].to_owned());
                }
              }
            }
            if let Some(rest) = &pattern.rest {
              kept.push(text[parsed.range(rest.span)].to_owned());
            }
            // The file is TypeScript now, where a context read without its type is an error.
            typed = param.type_annotation.is_none() && !kept.is_empty();
            let ctx = if typed { format!(": {}", crate::lift::ctx_type(&path)) } else { String::new() };
            edits.replace(parsed.range(pattern.span), if kept.is_empty() { "{}".to_owned() } else { format!("{{ {} }}{ctx}", kept.join(", ")) });
          }
          _ => report.note(&path, parsed.line(param.span), "`load` takes its event whole; an FSR loader names what it reads, `{ params, query, session, services }`, so name them here"),
        }
      }

      let kit: Vec<(String, String)> = parsed
        .body()
        .iter()
        .filter_map(|item| match item {
          Statement::ImportDeclaration(import) if lossy(import.source.value) == KIT => Some(import),
          _ => None,
        })
        .flat_map(|import| import_specifiers(import).iter())
        .filter_map(|specifier| match specifier {
          ImportDeclarationSpecifier::ImportSpecifier(named) => export_ident(&named.imported).map(|imported| (local(specifier), imported.to_owned())),
          _ => None,
        })
        .collect();
      let mut body = Body { url: url.as_deref(), kit: &kit, depth: 0, returns: Vec::new(), queries: Vec::new(), defaulted: Vec::new(), url_other: false, calls: Vec::new(), thrown: Vec::new() };
      match load.body {
        LoadBody::Block(block) => body.visit_function_body(block),
        LoadBody::Expression(expression) => body.visit_expression(expression),
      }
      let rewritten_within = |range: &std::ops::Range<usize>| {
        let within = |span: Span| range.start <= span.start as usize && span.end as usize <= range.end;
        body.queries.iter().any(|(call, _)| within(*call)) || exchange.gets.iter().chain(&exchange.headers).any(|span| within(*span)) || exchange.writes.iter().any(|write| within(write.call))
      };
      if let LoadBody::Expression(expression) = load.body {
        let range = parsed.range(expression.span());
        if rewritten_within(&range) {
          edits.replace(range.start..range.start, "({ data: ");
          edits.replace(range.end..range.end, " })");
        } else {
          let value = text[range.clone()].trim();
          let value = value.strip_prefix('(').and_then(|inner| inner.strip_suffix(')')).filter(|inner| balanced(inner)).unwrap_or(value);
          edits.replace(range, format!("({{ data: {value} }})"));
        }
      }
      for (statement, value) in &body.returns {
        match value {
          Some(value) => {
            let range = parsed.range(*value);
            edits.replace(range.start..range.start, "{ data: ");
            edits.replace(range.end..range.end, " }");
          }
          None => edits.replace(parsed.range(*statement), "return { data: {} };"),
        }
      }
      for (call, note) in exchange.apply(&text, cookies.as_deref().unwrap_or("cookies"), &|span| parsed.range(span), &mut edits) {
        report.note(&path, parsed.line(call), note);
      }
      for (call, key) in &body.queries {
        edits.replace(parsed.range(*call), query_read(key, body.defaulted.contains(call)));
      }
      if body.url_other {
        report.note(&path, 0, "`load` reads `url` other than by `url.searchParams.get(\"key\")`; an FSR loader reads the query string as `query` and the path's parameters as `params`");
      }

      let mut fails = false;
      for (call, function, args) in &body.calls {
        let line = parsed.line(*call);
        match (function.as_str(), args.as_slice()) {
          ("error", [status, rest @ ..]) => match failure_kind(&text[parsed.range(*status)]) {
            Some(kind) => {
              let message = rest.first().map(|message| text[parsed.range(*message)].to_owned()).unwrap_or_else(|| format!("{:?}", kind.replace('_', " ")));
              edits.replace(parsed.range(*call), format!("fail({kind:?}, {message})"));
              if let Some((statement, _)) = body.thrown.iter().find(|(_, thrown)| thrown == call) {
                edits.replace(parsed.range(*statement).start..parsed.range(*call).start, "");
              }
              fails = true;
            }
            None => report.note(&path, line, format!("`error({})`; an FSR loader fails with a kind, `fail(\"not_found\", message)`, so name the kind this status stands for", &text[parsed.range(*status)])),
          },
          ("redirect", _) => report.note(&path, line, "a `redirect()` in the loader belongs in `middleware.ts`, which answers `Response.redirect(to, 307)` before the route runs"),
          (other, _) => report.note(&path, line, format!("`{other}` from `{KIT}` has no counterpart in a loader")),
        }
      }
      for item in parsed.body() {
        let Statement::ImportDeclaration(import) = item else { continue };
        if lossy(import.source.value) != KIT {
          continue;
        }
        let kept: Vec<&ImportDeclarationSpecifier> = import_specifiers(import).iter().filter(|specifier| !matches!(specifier, ImportDeclarationSpecifier::ImportSpecifier(named) if export_ident(&named.imported) == Some("error"))).collect();
        let mut line = if kept.is_empty() { String::new() } else { import_text(&text, &parsed, import, &kept) };
        if fails {
          line.push_str(&format!("import {{ fail }} from \"{HOST}\";\n"));
        }
        edits.replace(line_range(&text, parsed.range(import.span)), line);
      }
      let written = edits.apply(&text);
      let ctx_import = match typed && !written.contains("import type { Ctx }") {
        true => format!("import type {{ Ctx }} from \"{HOST}\";\n{}", if written.starts_with("import") { "" } else { "\n" }),
        false => String::new(),
      };
      tree.insert(path, format!("{ctx_import}{written}"));
    }
  }
}

/// What a module of `$app/` or `$env/` is in FSR, for the note a component importing it gets.
fn kit_module_note(specifier: &str) -> Option<&'static str> {
  Some(match specifier {
    "$app/state" | "$app/stores" => "the address is read with `usePath()`, `useQuery()` and `useParams()` from `@snapfire/fsr/client/svelte`",
    "$app/navigation" => "a link is `link({ href })` from `@snapfire/fsr/client/svelte` and a loader runs again after every action, so `goto`, `invalidate` and the navigation callbacks have no counterpart to call",
    "$app/forms" => "a form posted to an action is answered without a reload already, so `enhance` is not needed; a callback it was given has no counterpart",
    "$app/environment" => "a component rendered on the server and in the browser reads no `browser` flag; what only the browser does belongs in `$effect` or `onMount`",
    "$app/paths" => "a path is written from the root, `/about`",
    "$env/static/private" | "$env/dynamic/private" => "a server value is read with `env(\"NAME\")` from `@snapfire/fsr/host` in a loader",
    "$env/static/public" | "$env/dynamic/public" => "a public value is a key of `[public]` in the configuration, which a loader hands the page",
    _ => return None,
  })
}

const SVELTE_ADAPTER: &str = "@snapfire/fsr/client/svelte";

/// A component's reads of the address through `page` from `$app/state`, as FSR's address stores: `page.url.pathname` is `$path` and `page.params.name` is `$params.name`. The import of `page` goes when nothing else reads it. `None` when the component reads neither or already has a `path` or a `params` of its own.
fn address_stores(text: &str) -> Option<String> {
  let block = script_blocks(text).into_iter().find(|block| text[block.clone()].contains("$app/state"))?;
  let script = &text[block.clone()];
  let import = script.lines().find(|line| line.contains("$app/state") && line.trim_start().starts_with("import") && crate::zod::mentions(line, "page"))?;
  let reads: Vec<(&str, &str, &str, &str)> = [("page.url.pathname", "$path", "path", "usePath"), ("page.params.", "$params.", "params", "useParams")].into_iter().filter(|(read, ..)| text.contains(read)).collect();
  // A name the component already holds would be bound twice. The reads themselves spell `params`, so they are set aside first.
  let apart = reads.iter().fold(script.to_owned(), |script, (read, ..)| script.replace(read, ""));
  if reads.is_empty() || reads.iter().any(|(_, _, name, _)| crate::zod::mentions(&apart, name)) {
    return None;
  }
  let mut rewritten = text.to_owned();
  for (read, store, ..) in &reads {
    rewritten = rewritten.replace(read, store);
  }
  let hooks: Vec<&str> = reads.iter().map(|(.., hook)| *hook).collect();
  let indent: String = import.chars().take_while(|c| c.is_whitespace()).collect();
  let mut lines = format!("{indent}import {{ {} }} from \"{SVELTE_ADAPTER}\";", hooks.join(", "));
  // Whether `page` is still read once the address reads are stores.
  let left = rewritten.replace(import, "");
  if crate::zod::mentions(&left, "page") {
    lines = format!("{import}\n{lines}");
  } else {
    let others: Vec<&str> = import.split_once('{').and_then(|(_, rest)| rest.split_once('}')).map(|(names, _)| names.split(',').map(str::trim).filter(|name| !name.is_empty() && *name != "page").collect()).unwrap_or_default();
    if !others.is_empty() {
      lines = format!("{indent}import {{ {} }} from '$app/state';\n{lines}", others.join(", "));
    }
  }
  for (_, _, name, hook) in &reads {
    lines.push_str(&format!("\n{indent}const {name} = {hook}();"));
  }
  Some(rewritten.replacen(import, &lines, 1))
}

/// Rewrites a component's reads of the address as FSR's stores and notes what it still asks SvelteKit for: a module of `$app/` or `$env/` and the `form` prop.
struct Components;

impl Pass for Components {
  fn name(&self) -> &'static str {
    "sveltekit-components"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let paths: Vec<String> = tree.paths().filter(|path| path.starts_with("app/") && (path.ends_with(".svelte") || crate::syntax::is_script(path))).map(str::to_owned).collect();
    for path in paths {
      if let Some(rewritten) = tree.text(&path).filter(|_| path.ends_with(".svelte")).and_then(address_stores) {
        tree.insert(path.clone(), rewritten);
      }
      let Some(text) = tree.text(&path) else { continue };
      let blocks = if path.ends_with(".svelte") { script_blocks(text) } else { vec![0..text.len()] };
      for block in blocks {
        let before = text[..block.start].matches('\n').count();
        let allocator = Allocator::default();
        let Ok(parsed) = parse(&allocator, if path.ends_with(".svelte") { "component.ts" } else { &path }, &text[block]) else { continue };
        for item in parsed.body() {
          let Statement::ImportDeclaration(import) = item else { continue };
          if let Some(instead) = kit_module_note(&lossy(import.source.value)) {
            report.note(&path, before + parsed.line(import.span), format!("imports `{}`, which SvelteKit provides; {instead}", lossy(import.source.value)));
          }
        }
        if path.ends_with("/page.svelte") {
          for item in parsed.body() {
            let Statement::VariableDeclaration(var) = item else { continue };
            for declarator in &var.declarations {
              let BindingPattern::ObjectPattern(pattern) = &declarator.id else { continue };
              let props = matches!(declarator.init.as_ref(), Some(Expression::CallExpression(call)) if matches!(&call.callee, Expression::Identifier(callee) if callee.name == "$props"));
              if props && pattern.properties.iter().any(|property| key_name(&property.key) == Some("form")) {
                report.note(&path, before + parsed.line(var.span), "reads `form`, what the page's action answered; in FSR that is `action_failure` and `action_notice` among the page's props");
              }
            }
          }
        }
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn migrated(files: &[(&str, &str)]) -> (Tree, Report) {
    let mut tree = Tree::new();
    tree.insert("package.json", "{ \"devDependencies\": { \"@sveltejs/kit\": \"^2.0.0\", \"svelte\": \"^5.0.0\" } }");
    for (path, text) in files {
      tree.insert(*path, *text);
    }
    crate::migrate(&tree)
  }

  #[test]
  fn route_files_keep_their_language_under_the_names_fsr_reads() {
    let (tree, report) = migrated(&[
      ("src/routes/+layout.svelte", "<script>\n\tlet { children } = $props();\n</script>\n\n{@render children()}\n"),
      ("src/routes/+page.svelte", "<h1>home</h1>\n"),
      ("src/routes/+error.svelte", "<p>failed</p>\n"),
      ("src/routes/blog/+page.svelte", "<script>\n\timport Card from '$lib/Card.svelte';\n\timport { posts } from './data.js';\n\tlet { data } = $props();\n</script>\n\n<Card />\n"),
      ("src/routes/blog/data.js", "export const posts = [];\n"),
      ("src/routes/blog/[slug]/+page.svelte", "<p>post</p>\n"),
      ("src/routes/api/+server.js", "export function GET() {\n\treturn new Response('ok');\n}\n"),
      ("src/lib/Card.svelte", "<p>card</p>\n"),
      ("static/shared.css", "body {}\n"),
      ("src/app.html", "<html></html>\n"),
      ("vite.config.js", "export default {};\n"),
    ]);
    assert_eq!(report.source, Some(crate::Source::SvelteKit));
    let mut paths: Vec<&str> = tree.paths().collect();
    paths.sort();
    assert_eq!(paths, ["app/public/shared.css", "app/routes/api/route.ts", "app/routes/blog/[slug]/page.svelte", "app/routes/blog/data.js", "app/routes/blog/page.svelte", "app/routes/error.svelte", "app/routes/layout.svelte", "app/routes/page.svelte", "app/src/lib/Card.svelte"]);
    let page = tree.text("app/routes/blog/page.svelte").unwrap();
    assert!(page.contains("import Card from '@src/lib/Card.svelte';") && page.contains("import { posts } from './data.js';"), "{page}");
    assert!(report.notes.iter().any(|note| note.file == "src/app.html"), "{:?}", report.notes);
  }

  #[test]
  fn a_load_becomes_a_loader_that_hands_the_page_its_data() {
    let server = "import { error } from '@sveltejs/kit';\nimport { posts } from '../data.js';\n\nexport function load({ params, fetch, url }) {\n\tconst post = posts.find((post) => post.slug === params.slug);\n\tconst page = url.searchParams.get('page');\n\n\tif (!post) error(404);\n\n\treturn {\n\t\tpost,\n\t\tpage\n\t};\n}\n";
    let (tree, report) = migrated(&[("src/routes/blog/data.js", "export const posts = [];\n"), ("src/routes/blog/[slug]/+page.server.js", server), ("src/routes/blog/[slug]/+page.svelte", "<script>\n\tlet { data } = $props();\n</script>\n\n<h1>{data.post.title}</h1>\n")]);
    assert_eq!(
      tree.text("app/routes/blog/[slug]/page.loader.ts").unwrap(),
      "import type { Ctx } from \"@snapfire/fsr/host\";\nimport { fail } from \"@snapfire/fsr/host\";\nimport { posts } from '../data.js';\n\nexport async function load({ params, query }: Ctx<\"/blog/{slug}\">) {\n\tconst post = posts.find((post) => post.slug === params.slug);\n\tconst page = (query.page ?? null);\n\n\tif (!post) fail(\"not_found\", \"not found\");\n\n\treturn { data: {\n\t\tpost,\n\t\tpage\n\t} };\n}\n"
    );
    assert!(report.notes.is_empty(), "{:?}", report.notes);
    assert!(tree.text("app/routes/blog/[slug]/page.svelte").unwrap().contains("let { data } = $props();"));
  }

  #[test]
  fn an_arrow_load_and_a_universal_load_are_loaders_too() {
    let (tree, _) = migrated(&[("src/routes/+page.js", "export const load = ({ params }) => ({ id: params.id });\n"), ("src/routes/+page.svelte", "<p>x</p>\n"), ("src/routes/+layout.server.ts", "export const load = async () => {\n\treturn { user: null };\n};\n"), ("src/routes/+layout.svelte", "<p>y</p>\n")]);
    assert_eq!(tree.text("app/routes/page.loader.ts").unwrap(), "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport const load = async ({ params }: Ctx<\"/\">) => ({ data: { id: params.id } });\n");
    assert_eq!(tree.text("app/routes/layout.loader.ts").unwrap(), "export const load = async () => {\n\treturn { data: { user: null } };\n};\n");
  }

  #[test]
  fn a_read_of_the_address_through_page_is_an_address_store() {
    let layout = "<script>\n\timport { page, navigating } from '$app/state';\n\tlet { children } = $props();\n</script>\n\n<a href=\"/\" aria-current={page.url.pathname === '/'}>home</a>\n<p>{page.params.slug}</p>\n{@render children()}\n";
    let (tree, report) = migrated(&[("src/routes/+layout.svelte", layout), ("src/routes/+page.svelte", "<p>x</p>\n")]);
    assert_eq!(
      tree.text("app/routes/layout.svelte").unwrap(),
      "<script>\n\timport { navigating } from '$app/state';\n\timport { usePath, useParams } from \"@snapfire/fsr/client/svelte\";\n\tconst path = usePath();\n\tconst params = useParams();\n\tlet { children } = $props();\n</script>\n\n<a href=\"/\" aria-current={$path === '/'}>home</a>\n<p>{$params.slug}</p>\n{@render children()}\n"
    );
    assert_eq!(report.notes.len(), 1, "what is left of the import keeps its note: {:?}", report.notes);
  }

  #[test]
  fn a_server_file_with_no_load_is_no_loader() {
    let (tree, report) = migrated(&[("src/routes/+page.svelte", "<p>x</p>\n"), ("src/routes/+page.server.js", "export const ssr = false;\n"), ("src/routes/form/+page.svelte", "<p>y</p>\n"), ("src/routes/form/+page.server.js", "export const actions = {\n\tdefault: async (event) => {}\n};\n")]);
    assert!(!tree.contains("app/routes/page.loader.ts") && !tree.contains("app/routes/form/page.loader.ts"));
    assert_eq!(tree.text("app/routes/form/sveltekit.page.ts").unwrap(), "export const actions = {\n\tdefault: async (event) => {}\n};\n");
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert!(notes.iter().any(|note| note.starts_with("app/routes/page.loader.ts:1: the page option `ssr`")) && notes.iter().any(|note| note.starts_with("app/routes/form/page.loader.ts: exports no `load`")), "{notes:#?}");
  }

  #[test]
  fn a_load_that_is_no_function_in_place_is_said_to_be_there() {
    let server = "import { guarded } from '$lib/guard.js';\n\nexport const load = guarded(() => ({}));\n";
    let (tree, report) = migrated(&[("src/lib/guard.js", "export const guarded = (f) => f;\n"), ("src/routes/+page.server.js", server), ("src/routes/+page.svelte", "<p>x</p>\n")]);
    assert!(tree.contains("app/routes/sveltekit.page.ts") && !tree.contains("app/routes/page.loader.ts"));
    assert!(report.notes.iter().any(|note| note.message.starts_with("exports a `load` that is not a function written in place")), "{:?}", report.notes);
  }

  #[test]
  fn a_query_read_with_a_default_after_it_is_the_parameter_alone() {
    let server = "export function load({ url }) {\n\treturn { a: url.searchParams.get('a') ?? 'x', b: (url.searchParams.get('b')) || 'y', c: url.searchParams.get('c'), d: 1 ?? url.searchParams.get('d') };\n}\n";
    let (tree, _) = migrated(&[("src/routes/+page.server.js", server), ("src/routes/+page.svelte", "<p>x</p>\n")]);
    assert!(tree.text("app/routes/page.loader.ts").unwrap().contains("a: query.a ?? 'x', b: (query.b) || 'y', c: (query.c ?? null), d: 1 ?? (query.d ?? null)"), "{}", tree.text("app/routes/page.loader.ts").unwrap());
  }

  #[test]
  fn every_other_file_under_src_moves_and_a_stylesheet_keeps_its_import() {
    let (tree, report) = migrated(&[
      ("src/app.css", "h1 { color: red }\n"),
      ("src/stores/cart.ts", "export const cart = [];\n"),
      ("src/app.d.ts", "declare global { namespace App {} }\nexport {};\n"),
      ("src/service-worker.js", "self;\n"),
      ("src/demo.spec.ts", "import { it } from 'vitest';\n"),
      ("src/routes/+layout.svelte", "<script>\n\timport '../app.css';\n\tlet { children } = $props();\n</script>\n\n{@render children()}\n"),
      ("src/routes/+page.svelte", "<p>x</p>\n"),
    ]);
    let mut paths: Vec<&str> = tree.paths().collect();
    paths.sort();
    assert_eq!(paths, ["app/routes/layout.svelte", "app/routes/page.svelte", "app/src/app.css", "app/src/stores/cart.ts"]);
    assert!(tree.text("app/routes/layout.svelte").unwrap().contains("import '../src/app.css';"));
    let files: Vec<&str> = report.notes.iter().map(|note| note.file.as_str()).collect();
    assert_eq!(files, ["src/demo.spec.ts", "src/service-worker.js"], "{:?}", report.notes);
  }

  #[test]
  fn a_tailwind_stylesheet_a_layout_imports_moves_where_fsr_compiles_tailwind() {
    let (tree, _) = migrated(&[
      ("src/app.css", "@import 'tailwindcss';\n"),
      ("src/routes/+layout.svelte", "<script>\n\timport '../app.css';\n\tlet { children } = $props();\n</script>\n\n{@render children()}\n"),
      ("src/routes/+page.svelte", "<p>x</p>\n"),
    ]);
    assert_eq!(tree.text("app/styles/app.css").unwrap(), "@import 'tailwindcss';\n");
    assert_eq!(tree.text("app/routes/layout.svelte").unwrap(), "<script>\n\tlet { children } = $props();\n</script>\n\n{@render children()}\n");
  }

  #[test]
  fn an_import_through_an_alias_of_the_svelte_or_vite_configuration_follows_its_file() {
    let (tree, report) = migrated(&[
      ("svelte.config.js", "export default { kit: { alias: { $things: 'src/things', '$one/*': './src/one/*', $made: dir() } } };\n"),
      ("vite.config.ts", "import path from 'node:path';\nexport default { resolve: { alias: { '@src': path.resolve(__dirname, './src/lib') } } };\n"),
      ("src/things/who.ts", "export const who = 1;\n"),
      ("src/one/two.ts", "export const two = 2;\n"),
      ("src/lib/three.ts", "export const three = 3;\n"),
      ("src/routes/+page.server.ts", "import { who } from '$things/who';\nimport { two } from '$one/two';\nimport { three } from '@src/three';\n\nexport const load = () => ({ who, two, three });\n"),
      ("src/routes/+page.svelte", "<p>x</p>\n"),
    ]);
    assert!(tree.text("app/routes/page.loader.ts").unwrap().starts_with("import { who } from '@src/things/who';\nimport { two } from '@src/one/two';\nimport { three } from '@src/lib/three';\n"), "{}", tree.text("app/routes/page.loader.ts").unwrap());
    assert_eq!(report.notes.iter().map(ToString::to_string).collect::<Vec<_>>(), ["svelte.config.js:1: the alias `$made` names a directory worked out as the program runs, so an import through it was not rewritten"]);
  }

  #[test]
  fn cookies_the_requests_headers_and_set_headers_are_written_as_fsrs() {
    let server = "export function load({ cookies, request, setHeaders }) {\n\tconst visited = cookies.get('visited');\n\tsetHeaders({\n\t\t'Cache-Control': 'max-age=60',\n\t\tage: String(1)\n\t});\n\treturn {\n\t\tvisited,\n\t\tagent: request.headers.get('user-agent')\n\t};\n}\n";
    let (tree, report) = migrated(&[("src/routes/+page.server.js", server), ("src/routes/+page.svelte", "<p>x</p>\n")]);
    assert_eq!(
      tree.text("app/routes/page.loader.ts").unwrap(),
      "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ cookies, headers, response }: Ctx<\"/\">) {\n\tconst visited = cookies.get('visited')?.value;\n\tresponse.headers.set(\"cache-control\", 'max-age=60');\n\tresponse.headers.set(\"age\", String(1));\n\treturn { data: {\n\t\tvisited,\n\t\tagent: headers.get('user-agent')\n\t} };\n}\n"
    );
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(notes[0].starts_with("app/routes/page.loader.ts: SvelteKit wrote a cookie's value through `encodeURIComponent`"), "{notes:#?}");
  }

  #[test]
  fn a_cookie_a_load_writes_takes_fsrs_form() {
    let server = "export function load({ cookies }) {\n\tlet id = cookies.get('userid');\n\tif (!id) {\n\t\tid = crypto.randomUUID();\n\t\tcookies.set('userid', id, { path: '/', encode: (v) => v });\n\t\tcookies.set('seen', 'yes');\n\t\tcookies.delete('old', {});\n\t}\n\treturn cookies.get('userid');\n}\n";
    let (tree, report) = migrated(&[("src/routes/+page.server.js", server), ("src/routes/+page.svelte", "<p>x</p>\n")]);
    assert_eq!(
      tree.text("app/routes/page.loader.ts").unwrap(),
      "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ cookies }: Ctx<\"/\">) {\n\tlet id = cookies.get('userid')?.value;\n\tif (!id) {\n\t\tid = crypto.randomUUID();\n\t\tcookies.set({ name: 'userid', value: id, path: '/', encode: (v) => v });\n\t\tcookies.set('seen', 'yes');\n\t\tcookies.delete({ name: 'old' });\n\t}\n\treturn { data: cookies.get('userid')?.value };\n}\n"
    );
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    for expected in ["app/routes/page.loader.ts:5: `cookies.set` is given `encode`", "app/routes/page.loader.ts: SvelteKit wrote a cookie's value"] {
      assert!(notes.iter().any(|note| note.starts_with(expected)), "no note starting `{expected}` among {notes:#?}");
    }
    assert_eq!(notes.len(), 2, "{notes:#?}");
  }

  #[test]
  fn what_has_no_counterpart_is_left_with_a_note() {
    let server = "import { redirect } from '@sveltejs/kit';\n\nexport function load({ cookies, parent }) {\n\tif (!cookies.get('user')) redirect(307, '/login');\n\treturn {};\n}\n\nexport const actions = {\n\tdefault: async (event) => {}\n};\n";
    let page = "<script>\n\timport { page } from '$app/state';\n\timport { enhance } from '$app/forms';\n\tlet { data, form } = $props();\n</script>\n\n<p>{page.status}</p>\n";
    let (tree, report) = migrated(&[
      ("src/routes/+page.server.js", server),
      ("src/routes/+page.js", "export function load() {}\n"),
      ("src/routes/+page.svelte", page),
      ("src/routes/[[lang]]/+page.svelte", "<p>x</p>\n"),
      ("src/routes/[page=integer]/+page.svelte", "<p>x</p>\n"),
      ("src/routes/out/+layout@.svelte", "<p>x</p>\n"),
      ("src/hooks.server.js", "export function handle() {}\n"),
      ("src/params/integer.js", "export function match() {}\n"),
    ]);
    assert!(tree.contains("app/routes/[page]/page.svelte"), "a matcher leaves the parameter");
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    for expected in [
      "src/routes/+page.js: this route has a server `load` beside this one",
      "app/routes/page.loader.ts:3: `load` takes `parent`",
      "app/routes/page.loader.ts:4: a `redirect()` in the loader belongs in `middleware.ts`",
      "app/routes/page.loader.ts:8: form actions",
      "app/routes/page.svelte:2: imports `$app/state`",
      "app/routes/page.svelte:3: imports `$app/forms`",
      "app/routes/page.svelte:4: reads `form`",
      "src/routes/[[lang]]/+page.svelte: `[[lang]]` is an optional parameter",
      "src/routes/[page=integer]/+page.svelte: `[page=integer]` matches only what `src/params/integer` accepts",
      "src/routes/out/+layout@.svelte: it breaks out of the layouts above it",
      "src/hooks.server.js: a hooks file",
      "src/params/integer.js: a parameter matcher",
    ] {
      assert!(notes.iter().any(|note| note.starts_with(expected)), "no note starting `{expected}` among {notes:#?}");
    }
  }
  /// REQUESTS 11.144.
  #[test]
  fn a_page_that_breaks_out_of_its_layouts_moves_into_a_group_beside_them() {
    let (tree, report) = migrated(&[
      ("src/routes/+layout.svelte", "<script>\n\tlet { children } = $props();\n</script>\n\n{@render children()}\n"),
      ("src/routes/(app)/+layout.svelte", "<script>\n\tlet { children } = $props();\n</script>\n\n<nav>app</nav>{@render children()}\n"),
      ("src/routes/(app)/item/+layout.svelte", "<script>\n\tlet { children } = $props();\n</script>\n\n<aside>item</aside>{@render children()}\n"),
      ("src/routes/(app)/item/[id]/+page.svelte", "<p>item</p>\n"),
      ("src/routes/(app)/item/[id]/embed/+page@(app).svelte", "<script>\n\timport { label } from '../../label.js';\n\tlet { data } = $props();\n</script>\n\n<p>{label} {data.id}</p>\n"),
      ("src/routes/(app)/item/[id]/embed/+page.server.js", "export function load({ params }) {\n\treturn { id: params.id };\n}\n"),
      ("src/routes/(app)/item/label.js", "export const label = 'embed';\n"),
      ("src/routes/(app)/print/+page@.svelte", "<p>print</p>\n"),
    ]);
    let mut paths: Vec<&str> = tree.paths().filter(|path| path.contains("embed") || path.contains("print")).collect();
    paths.sort();
    assert_eq!(paths, ["app/routes/(app)/(reset)/item/[id]/embed/page.loader.ts", "app/routes/(app)/(reset)/item/[id]/embed/page.svelte", "app/routes/(reset)/(app)/print/page.svelte"]);
    assert!(tree.text("app/routes/(app)/(reset)/item/[id]/embed/page.svelte").unwrap().contains("import { label } from '../../../../item/label.js';"), "{}", tree.text("app/routes/(app)/(reset)/item/[id]/embed/page.svelte").unwrap());
    assert!(tree.contains("app/routes/(app)/item/[id]/page.svelte") && tree.contains("app/routes/(app)/item/layout.svelte"));
    assert!(!report.notes.iter().any(|note| note.message.contains("breaks out")), "{:?}", report.notes);
  }

}
