//! SvelteKit's `+server.js` handlers as FSR route handlers. `export async function POST({ request, cookies }) { const body = await request.json(); ... }` in `route.ts` reads its body as `input`, its query as `query` and its headers as `headers`. What it answers with `json`, `text`, `error` and `redirect` from `@sveltejs/kit` is written as a `Response`, a `fail` or FSR's `redirect`.

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Declaration, Expression, ImportDeclarationSpecifier, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::LogicalOperator;

use snapfire_fsr_core::context::{route_files, HANDLER_METHODS};

use crate::edit::Edits;
use crate::items::{import_text, line_range, local};
use crate::sveltekit::{bare_span, query_read};
use crate::sveltekit_exchange::Names;
use crate::syntax::{argument, export_ident, import_specifiers, key_name, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

const KIT: &str = "@sveltejs/kit";
const HOST: &str = "@snapfire/fsr/host";

pub(crate) struct Handlers;

/// A handler's parameters and its body.
struct Handler<'p, 'a> {
  name: &'p str,
  params: &'p js::FormalParameters<'a>,
  block: Option<&'p js::FunctionBody<'a>>,
  expression: Option<&'p Expression<'a>>,
}

/// What a handler's body does with its request, its address and SvelteKit's functions.
struct Body<'n> {
  request: Option<&'n str>,
  url: Option<&'n str>,
  kit: &'n [(String, String)],
  /// Each `await request.json()`.
  inputs: Vec<Span>,
  /// Each awaited read of the body any other way, with the method.
  bodies: Vec<(Span, String)>,
  /// Each `url.searchParams.get("key")` with its key.
  queries: Vec<(Span, String)>,
  /// A call of a kit function: the call, its callee, the function's own name and each argument.
  calls: Vec<(Span, Span, String, Vec<Span>)>,
  /// Each call that is a statement of its own.
  statements: Vec<Span>,
  request_other: Option<Span>,
  url_other: Option<Span>,
  /// The left side of each `??` and `||`.
  defaulted: Vec<Span>,
}

impl<'a> Visit<'a> for Body<'_> {
  fn visit_logical_expression(&mut self, logical: &js::LogicalExpression<'a>) {
    if matches!(logical.operator, LogicalOperator::Coalesce | LogicalOperator::Or) {
      self.defaulted.push(bare_span(&logical.left));
    }
    walk::walk_logical_expression(self, logical);
  }

  fn visit_expression_statement(&mut self, statement: &js::ExpressionStatement<'a>) {
    if let Expression::CallExpression(call) = &statement.expression {
      self.statements.push(call.span);
    }
    walk::walk_expression_statement(self, statement);
  }

  fn visit_await_expression(&mut self, awaited: &js::AwaitExpression<'a>) {
    if let Expression::CallExpression(call) = &awaited.argument {
      if let (Expression::StaticMemberExpression(callee), true) = (&call.callee, call.arguments.is_empty()) {
        if matches!(&callee.object, Expression::Identifier(object) if self.request == Some(object.name.as_str())) {
          match callee.property.name.as_str() {
            "json" => self.inputs.push(awaited.span),
            method => self.bodies.push((awaited.span, method.to_owned())),
          }
          return;
        }
      }
    }
    walk::walk_await_expression(self, awaited);
  }

  fn visit_static_member_expression(&mut self, member: &js::StaticMemberExpression<'a>) {
    if member.property.name == "headers" && matches!(&member.object, Expression::Identifier(object) if self.request == Some(object.name.as_str())) {
      return;
    }
    walk::walk_static_member_expression(self, member);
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
        self.calls.push((call.span, callee.span, imported.clone(), call.arguments.iter().map(|arg| argument(arg).span()).collect()));
      }
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    let name = Some(identifier.name.as_str());
    if name == self.request {
      self.request_other.get_or_insert(identifier.span);
    }
    if name == self.url {
      self.url_other.get_or_insert(identifier.span);
    }
  }
}

/// The handlers a route file exports, with each other export FSR does not run as one.
fn handlers_of<'p, 'a>(parsed: &'p Parsed<'a>) -> (Vec<Handler<'p, 'a>>, Vec<(Span, String)>) {
  let mut handlers = Vec::new();
  let mut others = Vec::new();
  let mut take = |name: &'p str, span: Span, handler: Option<Handler<'p, 'a>>| match handler {
    Some(handler) if HANDLER_METHODS.contains(&name) => handlers.push(handler),
    _ if matches!(name, "OPTIONS" | "HEAD" | "fallback") => others.push((span, name.to_owned())),
    _ => {}
  };
  for item in parsed.body() {
    let Statement::ExportDeclaration(export) = item else { continue };
    match &export.declaration {
      Declaration::FunctionDeclaration(function) => {
        let Some(id) = &function.id else { continue };
        let name = id.name.as_str();
        take(name, export.span, function.body.as_deref().map(|body| Handler { name, params: &function.params, block: Some(body), expression: None }));
      }
      Declaration::VariableDeclaration(var) => {
        for declarator in &var.declarations {
          let BindingPattern::BindingIdentifier(id) = &declarator.id else { continue };
          let name = id.name.as_str();
          let handler = match &declarator.init {
            Some(Expression::ArrowFunctionExpression(arrow)) => Some(match &arrow.body {
              js::ArrowFunctionBody::FunctionBody(body) => Handler { name, params: &arrow.params, block: Some(body), expression: None },
              body => Handler { name, params: &arrow.params, block: None, expression: body.as_expression() },
            }),
            Some(Expression::FunctionExpression(function)) => function.body.as_deref().map(|body| Handler { name, params: &function.params, block: Some(body), expression: None }),
            _ => None,
          };
          take(name, export.span, handler);
        }
      }
      _ => {}
    }
  }
  (handlers, others)
}

/// What an FSR handler's context has no field for, with where the same thing is read.
fn context_note(name: &str) -> Option<&'static str> {
  Some(match name {
    "locals" => "what a hook left for the request is read from `session` or `identity`",
    "getClientAddress" => "the address a request came from is a header the server in front sets, read with `headers.get(name)`",
    "platform" | "route" | "isDataRequest" | "fetch" => "the handler takes `params`, `query`, `input`, `headers`, `cookies`, `session`, `identity` and `services`",
    _ => return None,
  })
}

/// The type of a handler's context: `HandlerCtx<any, "/item/{id}">` for one at `path` that reads its body and its route's parameters.
fn handler_ctx(path: &str, input: bool, params: bool) -> String {
  let body = if input { "any" } else { "void" };
  match params.then(|| crate::lift::route_pattern(path)).flatten() {
    Some(pattern) => format!(": HandlerCtx<{body}, {pattern:?}>"),
    None if input => ": HandlerCtx<any>".to_owned(),
    None => ": HandlerCtx".to_owned(),
  }
}

impl Pass for Handlers {
  fn name(&self) -> &'static str {
    "sveltekit-handlers"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let routes: Vec<String> = tree.paths().filter(|path| path.starts_with("app/routes/") && path.ends_with(&format!("/{}", route_files::HANDLER))).map(str::to_owned).collect();
    for path in routes {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      let allocator = Allocator::default();
      let parsed = match parse(&allocator, &path, &text) {
        Ok(parsed) => parsed,
        Err(why) => {
          report.note(&path, 0, format!("does not parse, so its handlers were left as SvelteKit's: {why}"));
          continue;
        }
      };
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
      let (handlers, others) = handlers_of(&parsed);
      for (span, name) in others {
        let why = match name.as_str() {
          "HEAD" => "a `GET` handler answers `HEAD` too",
          _ => "FSR runs the handlers named `GET`, `POST`, `PUT`, `PATCH` and `DELETE`",
        };
        report.note(&path, parsed.line(span), format!("the handler `{name}` is not run; {why}"));
      }
      let mut edits = Edits::default();
      let mut host: Vec<&'static str> = Vec::new();
      let mut written: Vec<String> = Vec::new();
      let mut contexts = false;
      for handler in &handlers {
        let name = handler.name;
        let pattern = match handler.params.items.as_slice() {
          [] => None,
          [param] => match &param.pattern {
            BindingPattern::ObjectPattern(pattern) => Some(pattern),
            _ => {
              report.note(&path, parsed.line(param.span), format!("the handler `{name}` takes its event whole; an FSR handler names what it reads, `{{ params, query, input, headers, cookies }}`, so name them here"));
              continue;
            }
          },
          _ => continue,
        };
        let bound_as = |wanted: &str| {
          pattern.and_then(|pattern| {
            pattern.properties.iter().find_map(|property| match (key_name(&property.key), &property.value) {
              (Some(key), BindingPattern::BindingIdentifier(bound)) if key == wanted => Some(bound.name.to_string()),
              _ => None,
            })
          })
        };
        let (cookies, request, set_headers, url) = (bound_as("cookies"), bound_as("request"), bound_as("setHeaders"), bound_as("url"));
        let names = Names { cookies: cookies.as_deref(), request: request.as_deref(), set_headers: set_headers.as_deref() };
        let mut body = Body { request: request.as_deref(), url: url.as_deref(), kit: &kit, inputs: Vec::new(), bodies: Vec::new(), queries: Vec::new(), calls: Vec::new(), statements: Vec::new(), request_other: None, url_other: None, defaulted: Vec::new() };
        let exchange = match (handler.block, handler.expression) {
          (Some(block), _) => {
            body.visit_function_body(block);
            crate::sveltekit_exchange::scan(block, names)
          }
          (None, Some(expression)) => {
            body.visit_expression(expression);
            crate::sveltekit_exchange::scan_expression(expression, names)
          }
          (None, None) => continue,
        };
        for (call, note) in exchange.apply(&text, cookies.as_deref().unwrap_or("cookies"), &|span| parsed.range(span), &mut edits) {
          report.note(&path, parsed.line(call), note);
        }
        if exchange.cookies() && !report.notes.iter().any(|note| note.file == path && note.message == crate::sveltekit_exchange::ENCODING) {
          report.note(&path, 0, crate::sveltekit_exchange::ENCODING);
        }
        for input in &body.inputs {
          edits.replace(parsed.range(*input), "input");
        }
        for (read, method) in &body.bodies {
          report.note(&path, parsed.line(*read), format!("the handler `{name}` reads its body with `{method}()`; an FSR handler takes the body already read as `input`, a JSON body as its value and a form as its fields"));
        }
        for (call, key) in &body.queries {
          edits.replace(parsed.range(*call), query_read(key, body.defaulted.contains(call)));
        }
        if body.url_other.is_some() {
          report.note(&path, 0, format!("the handler `{name}` reads `url` other than by `url.searchParams.get(\"key\")`; an FSR handler reads the query string as `query`, the path's parameters as `params` and the path as `path`"));
        }
        for (call, callee, function, args) in &body.calls {
          let arg = |at: usize| args.get(at).map(|span| &text[parsed.range(*span)]);
          match (function.as_str(), args.len()) {
            ("json", _) => edits.replace(parsed.range(*callee), "Response.json"),
            ("text", _) => edits.replace(parsed.range(*callee), "new Response"),
            ("error", 1 | 2) => match arg(0).and_then(|status| status.trim().parse::<u16>().ok()).filter(|status| (400..600).contains(status)) {
              Some(status) => {
                let kind = snapfire_fsr_core::ext::FailureKind::from_status(status).as_str();
                let message = arg(1).map(str::to_owned).unwrap_or_else(|| format!("{:?}", kind.replace('_', " ")));
                edits.replace(parsed.range(*call), format!("fail({kind:?}, {message})"));
                if !host.contains(&"fail") {
                  host.push("fail");
                }
              }
              None => report.note(&path, parsed.line(*call), format!("`error({})`; an FSR handler fails with a kind, `fail(\"not_found\", message)`, so name the kind this status stands for", arg(0).unwrap_or_default())),
            },
            ("redirect", 2) if arg(0).map(str::trim) == Some("303") => {
              edits.replace(parsed.range(*call), format!("redirect({})", arg(1).unwrap_or_default()));
              if !host.contains(&"redirect") {
                host.push("redirect");
              }
            }
            ("redirect", 2) if body.statements.contains(call) => edits.replace(parsed.range(*call), format!("return Response.redirect({}, {})", arg(1).unwrap_or_default(), arg(0).unwrap_or_default())),
            (other, _) => {
              report.note(&path, parsed.line(*call), format!("`{other}` from `{KIT}` as the handler `{name}` calls it has no counterpart the pass writes; a handler answers a value, a `Response` or a `fail`"));
              continue;
            }
          }
          if !written.contains(function) {
            written.push(function.clone());
          }
        }
        let Some(pattern) = pattern else { continue };
        let mut kept: Vec<String> = Vec::new();
        for property in &pattern.properties {
          let (Some(key), BindingPattern::BindingIdentifier(bound)) = (key_name(&property.key), &property.value) else {
            kept.push(text[parsed.range(property.span)].to_owned());
            continue;
          };
          let as_written = || text[parsed.range(property.span)].to_owned();
          match key {
            "fetch" if bound.name == "fetch" => {}
            "url" => {
              if !body.queries.is_empty() {
                kept.push("query".to_owned());
              }
              if body.url_other.is_some() {
                kept.push(as_written());
              }
            }
            "request" => {
              if !body.inputs.is_empty() {
                kept.push("input".to_owned());
              }
              if !exchange.headers.is_empty() {
                kept.push("headers".to_owned());
              }
              if body.request_other.is_some() || !body.bodies.is_empty() {
                if body.request_other.is_some() {
                  report.note(&path, parsed.line(property.span), format!("the handler `{name}` reads `request` for more than its JSON body and its headers, which an FSR handler's context has no field for"));
                }
                kept.push(as_written());
              }
            }
            "setHeaders" if exchange.sets_headers() => kept.push("response".to_owned()),
            other => {
              if let Some(instead) = context_note(other) {
                report.note(&path, parsed.line(property.span), format!("the handler `{name}` takes `{other}`, which an FSR handler's context has no field for; {instead}"));
              }
              kept.push(as_written());
            }
          }
        }
        if let Some(rest) = &pattern.rest {
          kept.push(text[parsed.range(rest.span)].to_owned());
        }
        // The file is TypeScript now, where a context read without its type is an error. A JSON body has no declared shape in SvelteKit either, where it is `any`.
        let typed = !kept.is_empty() && handler.params.items.iter().all(|param| param.type_annotation.is_none());
        let ctx = match typed {
          true => {
            contexts = true;
            let params = pattern.properties.iter().any(|property| key_name(&property.key) == Some("params"));
            handler_ctx(&path, !body.inputs.is_empty(), params)
          }
          false => String::new(),
        };
        edits.replace(parsed.range(pattern.span), if kept.is_empty() { "{}".to_owned() } else { format!("{{ {} }}{ctx}", kept.join(", ")) });
      }
      if edits.is_empty() {
        continue;
      }
      let mut imported = false;
      for item in parsed.body() {
        let Statement::ImportDeclaration(import) = item else { continue };
        if lossy(import.source.value) != KIT {
          continue;
        }
        let kept: Vec<&ImportDeclarationSpecifier> = import_specifiers(import).iter().filter(|specifier| !matches!(specifier, ImportDeclarationSpecifier::ImportSpecifier(named) if export_ident(&named.imported).is_some_and(|name| written.iter().any(|done| done == name)))).collect();
        let mut line = if kept.is_empty() { String::new() } else { import_text(&text, &parsed, import, &kept) };
        if !host.is_empty() && !imported {
          line.push_str(&format!("import {{ {} }} from \"{HOST}\";\n", host.join(", ")));
          imported = true;
        }
        edits.replace(line_range(&text, parsed.range(import.span)), line);
      }
      let out = edits.apply(&text);
      let import = match contexts {
        true => format!("import type {{ HandlerCtx }} from \"{HOST}\";\n{}", if out.starts_with("import") || out.starts_with('\n') { "" } else { "\n" }),
        false => String::new(),
      };
      tree.insert(path, format!("{import}{out}"));
    }
  }
}

#[cfg(test)]
mod tests {
  fn migrated(files: &[(&str, &str)]) -> (crate::Tree, crate::Report) {
    let mut tree = crate::Tree::new();
    tree.insert("package.json", "{ \"devDependencies\": { \"@sveltejs/kit\": \"^2.0.0\", \"svelte\": \"^5.0.0\" } }");
    for (path, text) in files {
      tree.insert(*path, *text);
    }
    crate::migrate(&tree)
  }

  #[test]
  fn a_handler_reads_its_body_its_query_its_headers_and_its_cookies_as_fsrs() {
    let server = "import { json, error } from '@sveltejs/kit';\nimport * as database from '$lib/server/database.js';\n\nexport async function POST({ request, cookies, url, fetch }) {\n\tconst { description } = await request.json();\n\tif (!request.headers.get('x-token')) error(401, 'no token');\n\tconst userid = cookies.get('userid');\n\tconst { id } = await database.createTodo({ userid, description, list: url.searchParams.get('list') });\n\treturn json({ id }, { status: 201 });\n}\n\nexport async function DELETE({ params, cookies }) {\n\tawait database.deleteTodo({ userid: cookies.get('userid'), id: params.id });\n\treturn new Response(null, { status: 204 });\n}\n";
    let (tree, report) = migrated(&[("src/routes/todo/+server.js", server), ("src/lib/server/database.js", "export function createTodo() {}\nexport function deleteTodo() {}\n")]);
    assert_eq!(
      tree.text("app/routes/todo/route.ts").unwrap(),
      "import type { HandlerCtx } from \"@snapfire/fsr/host\";\nimport { fail } from \"@snapfire/fsr/host\";\nimport * as database from '@src/lib/server/database.js';\n\nexport async function POST({ input, headers, cookies, query }: HandlerCtx<any>) {\n\tconst { description } = input;\n\tif (!headers.get('x-token')) fail(\"unauthorized\", 'no token');\n\tconst userid = cookies.get('userid')?.value;\n\tconst { id } = await database.createTodo({ userid, description, list: (query.list ?? null) });\n\treturn Response.json({ id }, { status: 201 });\n}\n\nexport async function DELETE({ params, cookies }: HandlerCtx<void, \"/todo\">) {\n\tawait database.deleteTodo({ userid: cookies.get('userid')?.value, id: params.id });\n\treturn new Response(null, { status: 204 });\n}\n"
    );
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert_eq!(notes.iter().filter(|note| note.contains("SvelteKit wrote a cookie's value")).count(), 1, "{notes:#?}");
    assert_eq!(notes.len(), 1, "{notes:#?}");
  }

  #[test]
  fn what_a_handler_does_that_fsr_has_no_form_for_is_left_with_a_note() {
    let server = "import { redirect } from '@sveltejs/kit';\n\nexport async function POST({ request, locals }) {\n\tconst text = await request.text();\n\tif (!locals.user) redirect(307, '/login');\n\treturn new Response(text);\n}\n\nexport function OPTIONS() {\n\treturn new Response(null);\n}\n\nexport const GET = (event) => new Response('x');\n";
    let (tree, report) = migrated(&[("src/routes/echo/+server.js", server)]);
    assert_eq!(
      tree.text("app/routes/echo/route.ts").unwrap(),
      "import type { HandlerCtx } from \"@snapfire/fsr/host\";\n\nexport async function POST({ request, locals }: HandlerCtx) {\n\tconst text = await request.text();\n\tif (!locals.user) return Response.redirect('/login', 307);\n\treturn new Response(text);\n}\n\nexport function OPTIONS() {\n\treturn new Response(null);\n}\n\nexport const GET = (event) => new Response('x');\n"
    );
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    for expected in [
      "app/routes/echo/route.ts:4: the handler `POST` reads its body with `text()`",
      "app/routes/echo/route.ts:3: the handler `POST` takes `locals`",
      "app/routes/echo/route.ts:9: the handler `OPTIONS` is not run",
      "app/routes/echo/route.ts:13: the handler `GET` takes its event whole",
    ] {
      assert!(notes.iter().any(|note| note.starts_with(expected)), "no note starting `{expected}` among {notes:#?}");
    }
  }
}
