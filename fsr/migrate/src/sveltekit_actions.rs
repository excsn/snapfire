//! SvelteKit form actions as FSR actions. `export const actions = { create: async ({ request }) => ... }` in a page's server file becomes `export const create = action(async ({ input }) => ...)` in `actions.ts` beside the page, with the form's fields read from `input`. Each form of the page posts to its action by name.

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Declaration, Expression, ImportDeclarationSpecifier, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};

use snapfire_fsr_core::context::route_files;

use crate::edit::Edits;
use crate::items::{import_text, line_range, local};
use crate::lift::{props_name, route_id};
use crate::relocate::dirname;
use crate::syntax::{argument, export_ident, import_specifiers, key_name, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

const KIT: &str = "@sveltejs/kit";
const HOST: &str = "@snapfire/fsr/host";
const ACTION_CTX: &str = "ActionCtx";

/// The name FSR's action takes for SvelteKit's `default`, which no export can be called.
const DEFAULT: &str = "submit";

/// The words JavaScript keeps, none of which an export can be named.
const RESERVED: &[&str] = &["break", "case", "catch", "class", "const", "continue", "debugger", "default", "delete", "do", "else", "enum", "export", "extends", "false", "finally", "for", "function", "if", "import", "in", "instanceof", "new", "null", "return", "super", "switch", "this", "throw", "true", "try", "typeof", "var", "void", "while", "with", "yield", "let", "static", "await"];

/// The export an action written under `key` is: `default` is `submit` and another reserved word takes `Action` after it, `delete` as `deleteAction`.
fn export_name(key: &str) -> String {
  match key {
    "default" => DEFAULT.to_owned(),
    key if RESERVED.contains(&key) => format!("{key}Action"),
    key => key.to_owned(),
  }
}

pub(crate) struct Actions;

/// Where the schema of an input type is written.
fn schema_file(input: &str) -> String {
  format!("app/schemas/{}.ts", input.to_lowercase())
}

/// What an action's body does with its request and with SvelteKit's functions.
struct Body<'n> {
  request: Option<&'n str>,
  kit: &'n [(String, String)],
  /// Each `const data = await request.formData()`: the statement and the name.
  forms: Vec<(Span, String)>,
  /// Each `data.get("key")`: the call and the key.
  fields: Vec<(Span, String)>,
  /// A call of a kit function: the call, the function's own name and each argument.
  calls: Vec<(Span, String, Vec<Span>)>,
  /// A `return` or a `throw` whose value is a call of a kit function: the statement and the call. FSR's `fail` and `redirect` are statements.
  answered: Vec<(Span, Span)>,
  /// Where the request or its form is read any other way.
  other: Option<Span>,
}

impl Body<'_> {
  fn form_data(&self, expr: &Expression) -> bool {
    let Expression::AwaitExpression(awaited) = expr else { return false };
    let Expression::CallExpression(call) = &awaited.argument else { return false };
    let Expression::StaticMemberExpression(callee) = &call.callee else { return false };
    callee.property.name == "formData" && call.arguments.is_empty() && matches!(&callee.object, Expression::Identifier(object) if self.request == Some(object.name.as_str()))
  }

  fn answer(&mut self, statement: Span, value: &Expression) {
    let Expression::CallExpression(call) = value else { return };
    if matches!(&call.callee, Expression::Identifier(callee) if self.kit.iter().any(|(local, _)| *local == callee.name.as_str())) {
      self.answered.push((statement, call.span));
    }
  }
}

impl<'a> Visit<'a> for Body<'_> {
  fn visit_variable_declaration(&mut self, declaration: &js::VariableDeclaration<'a>) {
    if let [declarator] = declaration.declarations.as_slice() {
      if let (BindingPattern::BindingIdentifier(name), Some(init)) = (&declarator.id, &declarator.init) {
        if self.form_data(init) {
          self.forms.push((declaration.span, name.name.to_string()));
          return;
        }
      }
    }
    walk::walk_variable_declaration(self, declaration);
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let (Expression::StaticMemberExpression(callee), [key]) = (&call.callee, call.arguments.as_slice()) {
      if let (Expression::Identifier(object), "get", Expression::StringLiteral(key)) = (&callee.object, callee.property.name.as_str(), argument(key)) {
        if self.forms.iter().any(|(_, name)| name == object.name.as_str()) {
          self.fields.push((call.span, lossy(key.value)));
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

  fn visit_return_statement(&mut self, statement: &js::ReturnStatement<'a>) {
    if let Some(value) = &statement.argument {
      self.answer(statement.span, value);
    }
    walk::walk_return_statement(self, statement);
  }

  fn visit_throw_statement(&mut self, statement: &js::ThrowStatement<'a>) {
    self.answer(statement.span, &statement.argument);
    walk::walk_throw_statement(self, statement);
  }

  fn visit_static_member_expression(&mut self, member: &js::StaticMemberExpression<'a>) {
    if member.property.name == "headers" && matches!(&member.object, Expression::Identifier(object) if self.request == Some(object.name.as_str())) {
      return;
    }
    walk::walk_static_member_expression(self, member);
  }

  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    let name = identifier.name.as_str();
    if self.request == Some(name) || self.forms.iter().any(|(_, held)| held == name) {
      self.other.get_or_insert(identifier.span);
    }
  }
}

/// The names of the file inputs in `markup`.
fn file_inputs(markup: &str) -> Vec<String> {
  let quoted = |tag: &str, attribute: &str| {
    ['"', '\''].into_iter().find_map(|quote| {
      let (_, rest) = tag.split_once(&format!("{attribute}={quote}"))?;
      rest.split_once(quote).map(|(value, _)| value.to_owned())
    })
  };
  let tags = markup.split("<input").skip(1).map(|rest| rest.split_once("/>").or_else(|| rest.split_once('>')).map_or(rest, |(tag, _)| tag));
  tags.filter(|tag| quoted(tag, " type").as_deref() == Some("file")).filter_map(|tag| quoted(tag, " name")).collect()
}

/// The schema of a form's fields. Each may be missing, since SvelteKit answers `null` for one that is and leaves the check to the action.
fn input_schema(name: &str, fields: &[String], files: &[String]) -> String {
  let mut out = format!("export interface {name} {{\n");
  for field in fields {
    out.push_str(&format!("  {field}?: {};\n", if files.contains(field) { "Upload" } else { "string" }));
  }
  out + "}\n"
}

fn upper_first(name: &str) -> String {
  let mut chars = name.chars();
  chars.next().map(|first| first.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

/// One action written again.
struct Written {
  /// The export, with `ActionCtx` alone for its context's type.
  text: String,
  /// What it takes from `@snapfire/fsr/host`.
  host: Vec<&'static str>,
  /// The fields of the form it reads, each once.
  fields: Vec<String>,
}

/// One action written again. `Err` says why it could not be.
fn converted(name: &str, value: &Expression, text: &str, parsed: &Parsed, kit: &[(String, String)], path: &str, report: &mut Report) -> Result<Written, String> {
  let (params, body) = match value {
    Expression::ArrowFunctionExpression(arrow) => match &arrow.body {
      js::ArrowFunctionBody::FunctionBody(body) => (&arrow.params, body),
      _ => return Err("its body is one expression".to_owned()),
    },
    Expression::FunctionExpression(function) => match &function.body {
      Some(body) => (&function.params, body),
      None => return Err("it has no body".to_owned()),
    },
    _ => return Err("it is not a function written in place".to_owned()),
  };
  let mut request = None;
  let mut cookies = None;
  let mut kept: Vec<String> = Vec::new();
  match params.items.as_slice() {
    [] => {}
    [param] => {
      let BindingPattern::ObjectPattern(pattern) = &param.pattern else { return Err("it takes its event whole".to_owned()) };
      for property in &pattern.properties {
        let (Some(key), BindingPattern::BindingIdentifier(bound)) = (key_name(&property.key), &property.value) else { return Err("its parameter is destructured further".to_owned()) };
        match key {
          "request" => request = Some(bound.name.to_string()),
          "cookies" => {
            cookies = Some(bound.name.to_string());
            kept.push(text[parsed.range(property.span)].to_owned());
          }
          "fetch" if bound.name == "fetch" => {}
          other => {
            report.note(path, parsed.line(property.span), format!("the action `{name}` takes `{other}`, which an FSR action's context has no field for; it takes `input`, `headers`, `cookies`, `session`, `identity` and `services`"));
            kept.push(text[parsed.range(property.span)].to_owned());
          }
        }
      }
    }
    _ => return Err("it takes more than its event".to_owned()),
  }
  let mut scan = Body { request: request.as_deref(), kit, forms: Vec::new(), fields: Vec::new(), calls: Vec::new(), answered: Vec::new(), other: None };
  scan.visit_function_body(body);
  if let Some(other) = scan.other {
    return Err(format!("line {} reads the request other than by `formData()` and `get(\"key\")`", parsed.line(other)));
  }
  let block = parsed.range(body.span);
  let rel = |span: Span| {
    let range = parsed.range(span);
    range.start - block.start..range.end - block.start
  };
  let source = &text[block.clone()];
  let mut edits = Edits::default();
  let exchange = crate::sveltekit_exchange::scan(body, crate::sveltekit_exchange::Names { cookies: cookies.as_deref(), request: request.as_deref(), set_headers: None });
  for (call, note) in exchange.apply(source, cookies.as_deref().unwrap_or("cookies"), &rel, &mut edits) {
    report.note(path, parsed.line(call), note);
  }
  if exchange.cookies() && !report.notes.iter().any(|note| note.file == path && note.message == crate::sveltekit_exchange::ENCODING) {
    report.note(path, 0, crate::sveltekit_exchange::ENCODING);
  }
  if !exchange.headers.is_empty() {
    kept.push("headers".to_owned());
  }
  for (statement, _) in &scan.forms {
    edits.replace(line_range(source, rel(*statement)), "");
  }
  for (call, key) in &scan.fields {
    let plain = key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !key.starts_with(|c: char| c.is_ascii_digit());
    let read = if plain { format!("input.{key}") } else { format!("input[{key:?}]") };
    // A cookie's value is a string in FSR and a field may be missing.
    let cookie = exchange.writes.iter().any(|write| write.value() == Some(*call));
    edits.replace(rel(*call), if cookie { format!("{read} ?? \"\"") } else { read });
  }
  let mut host = vec!["action"];
  for (call, function, args) in &scan.calls {
    let arg = |at: usize| args.get(at).map(|span| &text[parsed.range(*span)]);
    match function.as_str() {
      "fail" | "error" => {
        let kind = arg(0).and_then(|status| status.trim().parse::<u16>().ok()).map_or("invalid", |status| snapfire_fsr_core::ext::FailureKind::from_status(status).as_str());
        let message = arg(1).filter(|message| message.starts_with(['"', '\'', '`'])).map(str::to_owned).unwrap_or_else(|| format!("{:?}", kind.replace('_', " ")));
        if function == "fail" && arg(1).is_some_and(|data| data.starts_with('{')) {
          report.note(path, parsed.line(*call), format!("the action `{name}` answered `fail` with data for its form; an FSR action fails with a kind and a message and the page reads what was typed from `action_failure.fields`"));
        }
        edits.replace(rel(*call), format!("fail({kind:?}, {message})"));
        if !host.contains(&"fail") {
          host.push("fail");
        }
      }
      "redirect" => match args.as_slice() {
        [_, to] => {
          edits.replace(rel(*call), format!("redirect({})", &text[parsed.range(*to)]));
          if !host.contains(&"redirect") {
            host.push("redirect");
          }
        }
        _ => return Err(format!("line {} calls `redirect` without a status and a path", parsed.line(*call))),
      },
      other => return Err(format!("line {} calls `{other}` from `{KIT}`", parsed.line(*call))),
    }
    if let Some((statement, _)) = scan.answered.iter().find(|(_, answered)| answered == call) {
      edits.replace(rel(*statement).start..rel(*call).start, "");
    }
  }
  let context = std::iter::once("input".to_owned()).chain(kept).collect::<Vec<_>>().join(", ");
  let mut fields: Vec<String> = Vec::new();
  for (_, key) in &scan.fields {
    if !fields.contains(key) {
      fields.push(key.clone());
    }
  }
  Ok(Written { text: format!("export const {name} = action(async ({{ {context} }}: {ACTION_CTX}) => {});\n", edits.apply(source)), host, fields })
}

/// The page's forms, each posting to its action: `action="?/key"` names one and a form with `method="POST"` and no `action` posts to the default. `names` holds each action's key with its export.
fn forms(text: &str, id: &str, names: &[(String, String)]) -> String {
  let mut out = text.to_owned();
  for (key, export) in names.iter().filter(|(key, _)| key != "default") {
    for quote in ['"', '\''] {
      out = out.replace(&format!("action={quote}?/{key}{quote}"), &format!("action=\"/_sf/action/{id}.{export}\""));
    }
  }
  if !names.iter().any(|(key, _)| key == "default") {
    return out;
  }
  let mut rewritten = String::with_capacity(out.len());
  let mut rest = out.as_str();
  while let Some(at) = rest.find("<form") {
    let after = at + "<form".len();
    let end = rest[after..].find('>').map_or(rest.len(), |end| after + end);
    let attributes = rest[after..end].to_ascii_lowercase();
    let element = attributes.is_empty() || attributes.starts_with(char::is_whitespace);
    let posts = attributes.contains("method=\"post\"") || attributes.contains("method='post'");
    rewritten.push_str(&rest[..after]);
    if element && posts && !attributes.contains("action=") {
      rewritten.push_str(&format!(" action=\"/_sf/action/{id}.{DEFAULT}\""));
    }
    rest = &rest[after..];
  }
  rewritten.push_str(rest);
  rewritten
}

impl Pass for Actions {
  fn name(&self) -> &'static str {
    "sveltekit-actions"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let loaders: Vec<String> = tree.paths().filter(|path| path.starts_with("app/routes/") && path.ends_with(route_files::PAGE_LOADER)).map(str::to_owned).collect();
    for path in loaders {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains("actions") {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      let Some((export, object)) = parsed.body().iter().find_map(|item| {
        let Statement::ExportDeclaration(export) = item else { return None };
        let Declaration::VariableDeclaration(var) = &export.declaration else { return None };
        let [declarator] = var.declarations.as_slice() else { return None };
        match (&declarator.id, &declarator.init) {
          (BindingPattern::BindingIdentifier(id), Some(Expression::ObjectExpression(object))) if id.name == "actions" => Some((export.span, object)),
          _ => None,
        }
      }) else {
        continue;
      };
      let dir = dirname(&path).to_owned();
      let page = format!("{dir}/{}.svelte", route_files::PAGE);
      if !tree.contains(&page) {
        report.note(&path, parsed.line(export), "form actions of a route with no page; an FSR action belongs to the page whose form posts to it, so move each into the `actions.ts` beside that page");
        continue;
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

      let mut written = String::new();
      let files = tree.text(&page).map(file_inputs).unwrap_or_default();
      let mut schemas: Vec<(String, String)> = Vec::new();
      let mut names: Vec<(String, String)> = Vec::new();
      let mut host: Vec<&'static str> = Vec::new();
      let mut refused = None;
      for property in &object.properties {
        let js::ObjectPropertyKind::ObjectProperty(property) = property else {
          refused = Some("it spreads another object in".to_owned());
          break;
        };
        let Some(key) = key_name(&property.key) else {
          refused = Some("one of its names is worked out as the program runs".to_owned());
          break;
        };
        let name = export_name(key);
        if name != key && key != "default" {
          report.note(&path, parsed.line(property.span), format!("the action `{key}` is exported as `{name}`, since `{key}` is a word no export can be named"));
        }
        match converted(&name, &property.value, &text, &parsed, &kit, &path, report) {
          Ok(Written { text: action, host: uses, fields }) => {
            if !written.is_empty() {
              written.push('\n');
            }
            let plain = |field: &String| field.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !field.starts_with(|c: char| c.is_ascii_digit());
            if fields.is_empty() {
              written.push_str(&action);
            } else if !fields.iter().all(plain) {
              // A schema's field is an identifier, so a form with a field such as `first-name` has no schema.
              written.push_str(&action.replacen(&format!(": {ACTION_CTX})"), &format!(": {ACTION_CTX}<any>)"), 1));
            } else {
              let mut input = format!("{}Input", upper_first(&name));
              if tree.contains(&schema_file(&input)) {
                input = format!("{}{input}", props_name(&route_id(&path)).trim_end_matches("Props"));
              }
              written.push_str(&action.replacen(&format!(": {ACTION_CTX})"), &format!(": {ACTION_CTX}<{input}>)"), 1));
              schemas.push((input.clone(), input_schema(&input, &fields, &files)));
            }
            names.push((key.to_owned(), name));
            for used in uses {
              if !host.contains(&used) {
                host.push(used);
              }
            }
          }
          Err(why) => {
            refused = Some(format!("of `{key}`: {why}"));
            break;
          }
        }
      }
      if let Some(why) = refused {
        report.note(&path, parsed.line(export), format!("form actions the pass could not write as FSR actions, because {why}"));
        continue;
      }

      let mut module = format!("import {{ {} }} from \"{HOST}\";\nimport type {{ {ACTION_CTX} }} from \"{HOST}\";\n", host.join(", "));
      for (input, schema) in schemas {
        module.push_str(&format!("import type {{ {input} }} from \"@schemas/{}\";\n", input.to_lowercase()));
        tree.insert(schema_file(&input), schema);
      }
      for item in parsed.body() {
        let Statement::ImportDeclaration(import) = item else { continue };
        if lossy(import.source.value) != KIT {
          module.push_str(&text[parsed.range(import.span)]);
          module.push('\n');
        }
      }
      module.push('\n');
      module.push_str(&written);
      tree.insert(format!("{dir}/{}", route_files::ACTIONS), module);

      // The server file loses its actions and what it imported from SvelteKit for them alone.
      let mut edits = Edits::default();
      edits.replace(line_range(&text, parsed.range(export)), "");
      let without = {
        let mut probe = Edits::default();
        probe.replace(parsed.range(export), "");
        probe.apply(&text)
      };
      for item in parsed.body() {
        let Statement::ImportDeclaration(import) = item else { continue };
        if lossy(import.source.value) != KIT {
          continue;
        }
        let line = &text[parsed.range(import.span)];
        let rest = without.replacen(line, "", 1);
        let kept: Vec<&ImportDeclarationSpecifier> = import_specifiers(import).iter().filter(|specifier| crate::zod::mentions(&rest, &local(specifier))).collect();
        if kept.len() != import_specifiers(import).len() {
          edits.replace(line_range(&text, parsed.range(import.span)), if kept.is_empty() { String::new() } else { import_text(&text, &parsed, import, &kept) });
        }
      }
      tree.insert(path.clone(), crate::items::tidy(&edits.apply(&text)));

      if let Some(markup) = tree.text(&page).map(str::to_owned) {
        let posted = forms(&markup, &route_id(&path), &names);
        if posted != markup {
          report.note(&page, 0, "its forms post to FSR actions now; when the session checks a token, each form carries it as `<input type=\"hidden\" name=\"_csrf\" value={csrf_token}>`, with `csrf_token` among the page's props");
          tree.insert(page, posted);
        }
      }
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

  const PAGE: &str = "<script>\n\tlet { data } = $props();\n</script>\n\n<form method=\"POST\" action=\"?/create\">\n\t<input name=\"description\" />\n</form>\n<form method=\"POST\" action=\"?/delete\">\n\t<input type=\"hidden\" name=\"id\" value=\"1\" />\n</form>\n";

  #[test]
  fn form_actions_become_actions_the_forms_post_to() {
    let server = "import { fail, redirect } from '@sveltejs/kit';\nimport * as db from '$lib/server/database.js';\n\nexport function load() {\n\treturn { todos: db.getTodos() };\n}\n\nexport const actions = {\n\tcreate: async ({ request }) => {\n\t\tconst data = await request.formData();\n\t\tif (!data.get('description')) return fail(422, 'Write something');\n\t\tdb.createTodo(data.get('description'));\n\t},\n\n\tdelete: async ({ request, fetch }) => {\n\t\tconst data = await request.formData();\n\t\tdb.deleteTodo(data.get('id'));\n\t\tredirect(303, '/');\n\t}\n};\n";
    let (tree, report) = migrated(&[("src/routes/todos/+page.server.js", server), ("src/routes/todos/+page.svelte", PAGE), ("src/lib/server/database.js", "export function getTodos() {\n\treturn [];\n}\n")]);
    assert_eq!(
      tree.text("app/routes/todos/actions.ts").unwrap(),
      "import { action, fail, redirect } from \"@snapfire/fsr/host\";\nimport type { ActionCtx } from \"@snapfire/fsr/host\";\nimport type { CreateInput } from \"@schemas/createinput\";\nimport type { DeleteActionInput } from \"@schemas/deleteactioninput\";\nimport * as db from '@src/lib/server/database.js';\n\nexport const create = action(async ({ input }: ActionCtx<CreateInput>) => {\n\t\tif (!input.description) fail(\"unprocessable_content\", 'Write something');\n\t\tdb.createTodo(input.description);\n\t});\n\nexport const deleteAction = action(async ({ input }: ActionCtx<DeleteActionInput>) => {\n\t\tdb.deleteTodo(input.id);\n\t\tredirect('/');\n\t});\n"
    );
    assert_eq!(tree.text("app/schemas/createinput.ts").unwrap(), "export interface CreateInput {\n  description?: string;\n}\n", "a field that is not there reaches the action, as it does in SvelteKit");
    assert_eq!(tree.text("app/routes/todos/page.loader.ts").unwrap(), "import * as db from '@src/lib/server/database.js';\n\nexport async function load() {\n\treturn { data: { todos: db.getTodos() } };\n}\n");
    let page = tree.text("app/routes/todos/page.svelte").unwrap();
    assert!(page.contains("<form method=\"POST\" action=\"/_sf/action/todos.create\">") && page.contains("<form method=\"POST\" action=\"/_sf/action/todos.deleteAction\">"), "{page}");
    let notes: Vec<&str> = report.notes.iter().map(|note| note.message.as_str()).collect();
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes.iter().any(|note| note.starts_with("its forms post to FSR actions now")) && notes.iter().any(|note| note.starts_with("the action `delete` is exported as `deleteAction`")), "{notes:?}");
  }

  #[test]
  fn the_default_action_is_submit_and_a_server_file_of_actions_alone_leaves_no_loader() {
    let server = "export const actions = {\n\tdefault: async ({ request }) => {\n\t\tconst data = await request.formData();\n\t\tconsole.log(data.get('name'));\n\t}\n};\n";
    let (tree, _) = migrated(&[("src/routes/+page.server.js", server), ("src/routes/+page.svelte", "<form method=\"POST\">\n\t<input name=\"name\" />\n</form>\n")]);
    assert!(tree.text("app/routes/actions.ts").unwrap().contains("export const submit = action(async ({ input }: ActionCtx<SubmitInput>) => {\n\t\tconsole.log(input.name);\n\t});"), "{}", tree.text("app/routes/actions.ts").unwrap());
    assert!(!tree.contains("app/routes/page.loader.ts") && !tree.contains("app/routes/page.server.ts"));
    assert_eq!(tree.text("app/routes/page.svelte").unwrap(), "<form action=\"/_sf/action/$root.submit\" method=\"POST\">\n\t<input name=\"name\" />\n</form>\n");
  }

  #[test]
  fn an_actions_input_names_each_field_once_and_a_file_input_is_an_upload() {
    let server = "export const actions = {\n\tsave: async ({ request }) => {\n\t\tconst data = await request.formData();\n\t\tconsole.log(data.get('photo'), data.get('note'), data.get('note'));\n\t}\n};\n";
    let form = "<form method=\"POST\" action=\"?/save\"><input name=\"photo\" type=\"file\" /><input type=\"text\" name=\"note\"></form>\n";
    let (tree, _) = migrated(&[("src/routes/+page.server.js", server), ("src/routes/+page.svelte", form), ("src/routes/shop/+page.server.js", server), ("src/routes/shop/+page.svelte", form)]);
    assert_eq!(tree.text("app/schemas/saveinput.ts").unwrap(), "export interface SaveInput {\n  photo?: Upload;\n  note?: string;\n}\n");
    assert!(tree.text("app/schemas/shopsaveinput.ts").unwrap().starts_with("export interface ShopSaveInput {"), "a second route's action of the same name has a type of its own");
    assert!(tree.text("app/routes/shop/actions.ts").unwrap().contains("import type { ShopSaveInput } from \"@schemas/shopsaveinput\";"));
  }

  #[test]
  fn a_form_with_a_field_no_schema_can_name_has_an_untyped_input() {
    let server = "export const actions = {\n\tsave: async ({ request }) => {\n\t\tconst data = await request.formData();\n\t\tconsole.log(data.get('first-name'));\n\t}\n};\n";
    let (tree, _) = migrated(&[("src/routes/+page.server.js", server), ("src/routes/+page.svelte", "<form method=\"POST\" action=\"?/save\"></form>\n")]);
    assert!(tree.text("app/routes/actions.ts").unwrap().contains("({ input }: ActionCtx<any>) => {\n\t\tconsole.log(input[\"first-name\"]);"));
    assert!(!tree.contains("app/schemas/saveinput.ts"));
  }

  #[test]
  fn the_actions_of_a_route_with_no_page_are_left_with_a_note() {
    let server = "export const actions = {\n\tdefault: async () => {}\n};\n";
    let (tree, report) = migrated(&[("src/routes/logout/+page.server.js", server), ("src/routes/+page.svelte", "<p>x</p>\n")]);
    assert!(!tree.contains("app/routes/logout/actions.ts"));
    assert_eq!(tree.text("app/routes/logout/sveltekit.page.ts").unwrap(), server);
    assert!(report.notes.iter().any(|note| note.message.starts_with("form actions of a route with no page")), "{:?}", report.notes);
  }

  #[test]
  fn actions_that_read_the_request_another_way_are_left_with_a_note() {
    let server = "export const actions = {\n\tdefault: async ({ request }) => {\n\t\tconst body = await request.json();\n\t\tconsole.log(body);\n\t}\n};\n";
    let (tree, report) = migrated(&[("src/routes/+page.server.js", server), ("src/routes/+page.svelte", "<p>x</p>\n")]);
    assert!(!tree.contains("app/routes/actions.ts"));
    assert!(report.notes.iter().any(|note| note.message.starts_with("form actions the pass could not write as FSR actions, because of `default`: line 3 reads the request other than by `formData()`")), "{:?}", report.notes);
  }

  #[test]
  fn an_action_keeps_its_cookies_and_reads_the_requests_headers_as_fsrs() {
    let server = "export const actions = {\n\tdefault: async ({ cookies, request }) => {\n\t\tconst data = await request.formData();\n\t\tcookies.set('name', data.get('name'), { path: '/' });\n\t\tcookies.delete('old', { path: '/' });\n\t\tconsole.log(cookies.get('name'), request.headers.get('referer'));\n\t}\n};\n";
    let (tree, report) = migrated(&[("src/routes/+page.server.js", server), ("src/routes/+page.svelte", "<form method=\"POST\"><input name=\"name\"></form>\n")]);
    let actions = tree.text("app/routes/actions.ts").unwrap();
    assert!(
      actions.contains("export const submit = action(async ({ input, cookies, headers }: ActionCtx<SubmitInput>) => {\n\t\tcookies.set({ name: 'name', value: input.name ?? \"\", path: '/' });\n\t\tcookies.delete({ name: 'old', path: '/' });\n\t\tconsole.log(cookies.get('name')?.value, headers.get('referer'));\n\t});\n"),
      "{actions}"
    );
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert!(!notes.iter().any(|note| note.contains("takes `cookies`")), "{notes:#?}");
    assert_eq!(notes.iter().filter(|note| note.contains("SvelteKit wrote a cookie's value")).count(), 1, "{notes:#?}");
  }
}
