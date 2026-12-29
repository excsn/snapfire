//! `[fetch] origins` for a migrated project. A body's `fetch` reaches only the origins the configuration lists, so each address a loader, an action, a handler or the middleware writes out has its origin listed. An address worked out as the program runs gets a note.

use std::collections::BTreeSet;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Expression};
use oxc_ast_visit::{walk, Visit};
use oxc_span::Span;
use snapfire_fsr_core::context::BodyKind;
use snapfire_fsr_service::fetch::origin_of;

use crate::syntax::{argument, lossy, parse};
use crate::{Report, Tree};

/// What an argument says of the address fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Address {
  /// On this origin: an address written out or a template whose text before its first `${}` ends the host.
  Origin(String),
  /// A path of this application.
  Own,
  /// This name, which is the address when it is a parameter of the function the call is in.
  Name(String),
  Unknown,
}

fn written(text: &str, whole: bool) -> Address {
  let ends_host = text.split_once("://").is_some_and(|(_, rest)| rest.contains(['/', '?', '#']));
  match origin_of(text).filter(|_| whole || ends_host) {
    Some(origin) => Address::Origin(origin),
    None if text.starts_with('/') && !text.starts_with("//") => Address::Own,
    None => Address::Unknown,
  }
}

fn address(expr: &Expression) -> Address {
  match expr {
    Expression::StringLiteral(text) => written(&lossy(text.value), true),
    Expression::TemplateLiteral(template) => match template.quasis.first() {
      Some(first) => written(first.value.raw.as_str(), template.expressions.is_empty()),
      None => Address::Unknown,
    },
    Expression::Identifier(name) => Address::Name(name.name.to_string()),
    _ => Address::Unknown,
  }
}

#[derive(Default)]
struct Fetches {
  /// The function each call is in, innermost last: its name when it has one and its parameters.
  within: Vec<(Option<String>, Vec<String>)>,
  /// The name a function written as a variable's value takes.
  naming: Option<String>,
  /// Each `fetch`: the call and its address.
  fetched: Vec<(Span, Address)>,
  /// A named function that fetches one of its parameters: the name and the parameter's place.
  through: Vec<(String, usize)>,
  /// Every call of a plain name: the call, the name and each argument's address.
  calls: Vec<(Span, String, Vec<Address>)>,
}

impl Fetches {
  fn enter(&mut self, name: Option<String>, params: &js::FormalParameters) {
    let params = params.items.iter().map(|param| match &param.pattern {
      BindingPattern::BindingIdentifier(id) => id.name.to_string(),
      _ => String::new(),
    });
    self.within.push((name, params.collect()));
  }
}

impl<'a> Visit<'a> for Fetches {
  fn visit_variable_declarator(&mut self, declarator: &js::VariableDeclarator<'a>) {
    if let (BindingPattern::BindingIdentifier(id), Some(Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_))) = (&declarator.id, &declarator.init) {
      self.naming = Some(id.name.to_string());
    }
    walk::walk_variable_declarator(self, declarator);
  }

  fn visit_function(&mut self, function: &js::Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
    let name = function.id.as_ref().map(|id| id.name.to_string()).or(self.naming.take());
    self.enter(name, &function.params);
    walk::walk_function(self, function, flags);
    self.within.pop();
  }

  fn visit_arrow_function_expression(&mut self, arrow: &js::ArrowFunctionExpression<'a>) {
    let name = self.naming.take();
    self.enter(name, &arrow.params);
    walk::walk_arrow_function_expression(self, arrow);
    self.within.pop();
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let Expression::Identifier(callee) = &call.callee {
      let addresses: Vec<Address> = call.arguments.iter().map(|arg| address(argument(arg))).collect();
      match callee.name.as_str() {
        "fetch" => {
          let first = addresses.into_iter().next().unwrap_or(Address::Unknown);
          let place = match (&first, self.within.last()) {
            (Address::Name(name), Some((Some(function), params))) => params.iter().position(|param| param == name).map(|at| (function.clone(), at)),
            _ => None,
          };
          match place {
            Some(place) => self.through.push(place),
            None => self.fetched.push((call.span, first)),
          }
        }
        name => self.calls.push((call.span, name.to_owned(), addresses)),
      }
    }
    walk::walk_call_expression(self, call);
  }
}

/// Lists the origin of every address a body file under `app/` fetches, straight or through a function of the file that fetches its parameter, as one `[fetch]` table. A fetch whose address the file does not write out gets a note.
pub(crate) fn declare(tree: &Tree, report: &mut Report) {
  let files: Vec<&str> = tree.paths().filter(|path| path.starts_with("app/") && BodyKind::names_file(path.rsplit('/').next().unwrap_or(path))).collect();
  let mut origins = BTreeSet::new();
  for path in files {
    let Some(text) = tree.text(path) else { continue };
    if !text.contains("fetch(") {
      continue;
    }
    let allocator = Allocator::default();
    let Ok(parsed) = parse(&allocator, path, text) else { continue };
    let mut fetches = Fetches::default();
    fetches.visit_program(&parsed.program);
    let passed = fetches.calls.iter().flat_map(|(call, name, addresses)| fetches.through.iter().filter(move |(function, _)| function == name).map(move |(_, at)| (*call, addresses.get(*at).cloned().unwrap_or(Address::Unknown))));
    let mut unknown = None;
    for (call, address) in fetches.fetched.iter().cloned().chain(passed) {
      match address {
        Address::Origin(origin) => {
          origins.insert(origin);
        }
        Address::Own => {}
        Address::Name(_) | Address::Unknown => {
          unknown.get_or_insert(call);
        }
      }
    }
    if let Some(call) = unknown {
      report.note(path, parsed.line(call), "its `fetch` reads an address worked out as the program runs. A body fetches only from the origins `[fetch] origins` lists in `config/fsr.common.toml`, so list each origin it reaches there");
    }
  }
  if !origins.is_empty() {
    report.config.push(format!("[fetch]\norigins = [{}]\n", origins.iter().map(|origin| format!("{origin:?}")).collect::<Vec<_>>().join(", ")));
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn declared(files: &[(&str, &str)]) -> Report {
    let mut tree = Tree::new();
    for (path, text) in files {
      tree.insert(*path, *text);
    }
    let mut report = Report::default();
    declare(&tree, &mut report);
    report
  }

  #[test]
  fn an_address_written_out_has_its_origin_listed_once() {
    let loader = "export async function load() {\n  const a = await fetch(\"https://API.example.com/books?shelf=1\");\n  const b = await fetch(`https://api.example.com/books/${1}`);\n  const c = await fetch('http://127.0.0.1:8080');\n  const d = await fetch('/api/own');\n  return { a, b, c, d };\n}\n";
    let report = declared(&[("app/routes/page.loader.ts", loader), ("app/routes/page.tsx", "fetch(\"https://browser.example.com/x\");\n")]);
    assert_eq!(report.config, ["[fetch]\norigins = [\"http://127.0.0.1:8080\", \"https://api.example.com\"]\n"]);
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  #[test]
  fn an_address_passed_to_a_function_that_fetches_its_parameter_has_its_origin_listed() {
    let loader = "async function read(address: string) {\n  const response = await fetch(address);\n  return await response.json();\n}\n\nconst post = async (body: string, to: string) => fetch(to, { method: \"POST\", body });\n\nexport async function load() {\n  return { policy: read(\"https://shop.example.com/policy\"), sent: await post(\"x\", \"https://hooks.example.com/in\") };\n}\n";
    let report = declared(&[("app/routes/page.loader.ts", loader)]);
    assert_eq!(report.config, ["[fetch]\norigins = [\"https://hooks.example.com\", \"https://shop.example.com\"]\n"]);
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  #[test]
  fn an_address_worked_out_as_the_program_runs_gets_a_note_and_no_origin() {
    let actions = "const base = process.env.API;\n\nexport const send = action(async ({ input }: ActionCtx) => {\n  await fetch(`${base}/send`);\n  await fetch(`https://api.example.com${input.path}`);\n});\n";
    let report = declared(&[("app/routes/actions.ts", actions)]);
    assert!(report.config.is_empty(), "a host the text does not end is no origin: {:?}", report.config);
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(notes[0].starts_with("app/routes/actions.ts:4: its `fetch` reads an address worked out as the program runs."), "{notes:#?}");
  }
}
