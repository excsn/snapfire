//! What a SvelteKit `load` or action does with `cookies`, `request.headers` and `setHeaders`, written as FSR's `cookies`, `headers` and `response`. SvelteKit's `cookies.get` answers the value where FSR's answers `{ name, value }`, its `cookies.set` takes its options as a third argument where FSR's takes one object and its `setHeaders` takes every header at once where FSR sets one at a time.

use std::ops::Range;

use oxc_ast::ast::{self as js, Expression};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};

use crate::edit::Edits;
use crate::syntax::{argument, key_name};

/// The names a function bound from its event.
#[derive(Default, Clone, Copy)]
pub(crate) struct Names<'n> {
  pub cookies: Option<&'n str>,
  pub request: Option<&'n str>,
  pub set_headers: Option<&'n str>,
}

/// A `cookies.set(...)` or a `cookies.delete(...)`.
pub(crate) struct Write {
  pub call: Span,
  pub delete: bool,
  args: Vec<Span>,
  /// The options when they are written as an object in place, with each key the object names.
  options: Option<(Span, Vec<String>)>,
}

impl Write {
  /// The value a `cookies.set` writes.
  pub(crate) fn value(&self) -> Option<Span> {
    self.args.get(1).copied().filter(|_| !self.delete)
  }
}

#[derive(Default)]
pub(crate) struct Found {
  /// Each `cookies.get(name)`.
  pub gets: Vec<Span>,
  pub writes: Vec<Write>,
  /// Each `request.headers` a header is read from.
  pub headers: Vec<Span>,
  /// Each `setHeaders({ ... })` whose keys are written out, with every key and its value.
  pub set_headers: Vec<(Span, Vec<(String, Span)>)>,
  /// Where `setHeaders` is used any other way.
  pub set_headers_other: Option<Span>,
  /// Where `request` is read for anything but its headers.
  pub request_other: Option<Span>,
}

struct Scan<'n> {
  names: Names<'n>,
  found: Found,
}

/// The options `cookies.set` reads in FSR.
const OPTIONS: [&str; 8] = snapfire_fsr_core::context::COOKIE_OPTIONS;

impl<'a> Visit<'a> for Scan<'_> {
  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let Expression::StaticMemberExpression(callee) = &call.callee {
      if matches!(&callee.object, Expression::Identifier(object) if self.names.cookies == Some(object.name.as_str())) {
        let args: Vec<Span> = call.arguments.iter().map(|arg| argument(arg).span()).collect();
        match (callee.property.name.as_str(), args.len()) {
          ("get", 1) => self.found.gets.push(call.span),
          (method @ ("set" | "delete"), _) => {
            let options = call.arguments.get(if method == "set" { 2 } else { 1 }).and_then(|arg| match argument(arg) {
              Expression::ObjectExpression(object) => Some((object.span, object.properties.iter().filter_map(|property| match property {
                js::ObjectPropertyKind::ObjectProperty(property) => key_name(&property.key).map(str::to_owned),
                _ => None,
              }).collect())),
              _ => None,
            });
            self.found.writes.push(Write { call: call.span, delete: method == "delete", args, options });
          }
          _ => {}
        }
        for arg in &call.arguments {
          self.visit_argument(arg);
        }
        return;
      }
    }
    if let (Expression::Identifier(callee), Some(name)) = (&call.callee, self.names.set_headers) {
      if callee.name == name {
        let written = match call.arguments.as_slice() {
          [only] => match argument(only) {
            Expression::ObjectExpression(object) => object.properties.iter().map(|property| match property {
              js::ObjectPropertyKind::ObjectProperty(property) => key_name(&property.key).map(|key| (key.to_owned(), property.value.span())),
              _ => None,
            }).collect::<Option<Vec<_>>>(),
            _ => None,
          },
          _ => None,
        };
        match written {
          Some(headers) => self.found.set_headers.push((call.span, headers)),
          None => {
            self.found.set_headers_other.get_or_insert(call.span);
          }
        }
        for arg in &call.arguments {
          self.visit_argument(arg);
        }
        return;
      }
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_static_member_expression(&mut self, member: &js::StaticMemberExpression<'a>) {
    if member.property.name == "headers" && matches!(&member.object, Expression::Identifier(object) if self.names.request == Some(object.name.as_str())) {
      self.found.headers.push(member.span);
      return;
    }
    walk::walk_static_member_expression(self, member);
  }

  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    let name = Some(identifier.name.as_str());
    if name == self.names.set_headers {
      self.found.set_headers_other.get_or_insert(identifier.span);
    }
    if name == self.names.request {
      self.found.request_other.get_or_insert(identifier.span);
    }
  }
}

/// What `body` does with the names its function bound.
pub(crate) fn scan<'a>(body: &js::FunctionBody<'a>, names: Names<'_>) -> Found {
  let mut scan = Scan { names, found: Found::default() };
  scan.visit_function_body(body);
  scan.found
}

/// The same for a function whose body is one expression.
pub(crate) fn scan_expression<'a>(body: &Expression<'a>, names: Names<'_>) -> Found {
  let mut scan = Scan { names, found: Found::default() };
  scan.visit_expression(body);
  scan.found
}

impl Found {
  /// Whether the body reads or writes a cookie.
  pub(crate) fn cookies(&self) -> bool {
    !self.gets.is_empty() || !self.writes.is_empty()
  }

  /// Whether every use of `setHeaders` is one the pass writes again.
  pub(crate) fn sets_headers(&self) -> bool {
    !self.set_headers.is_empty() && self.set_headers_other.is_none()
  }

  /// Writes each use as FSR's. `text` is the source `range` answers a span's place in and `cookies` the name the function bound them under. Answers a note for each option FSR's `cookies.set` does not read, with the call it was given to.
  pub(crate) fn apply(&self, text: &str, cookies: &str, range: &dyn Fn(Span) -> Range<usize>, edits: &mut Edits) -> Vec<(Span, String)> {
    let mut notes = Vec::new();
    for get in &self.gets {
      let end = range(*get).end;
      edits.replace(end - 1..end, ")?.value");
    }
    for write in &self.writes {
      let named = if write.delete { 1 } else { 2 };
      if write.args.len() <= named {
        continue;
      }
      let name = range(write.args[0]);
      edits.replace(name.start..name.start, "{ name: ");
      if !write.delete {
        edits.replace(name.end..range(write.args[1]).start, ", value: ");
      }
      let before = range(write.args[named - 1]).end;
      match &write.options {
        Some((object, keys)) => {
          let object = range(*object);
          match text[object.start + 1..object.end - 1].trim().is_empty() {
            true => edits.replace(before..object.end, " }"),
            false => edits.replace(before..object.start + 1, ","),
          }
          for key in keys.iter().filter(|key| !OPTIONS.contains(&key.as_str())) {
            notes.push((write.call, format!("`{cookies}.{}` is given `{key}`, which FSR's does not read; take it out", if write.delete { "delete" } else { "set" })));
          }
        }
        None => {
          let options = range(write.args[named]);
          edits.replace(before..options.start, ", ...");
          edits.replace(options.end..options.end, " }");
        }
      }
    }
    for headers in &self.headers {
      edits.replace(range(*headers), "headers");
    }
    if self.sets_headers() {
      for (call, headers) in &self.set_headers {
        let at = range(*call);
        let indent: String = text[..at.start].rsplit('\n').next().unwrap_or_default().chars().take_while(|c| c.is_whitespace()).collect();
        let lines: Vec<String> = headers.iter().map(|(name, value)| format!("response.headers.set({:?}, {})", name.to_ascii_lowercase(), &text[range(*value)])).collect();
        edits.replace(at, lines.join(&format!(";\n{indent}")));
      }
    }
    notes
  }
}

/// What a file that reads or writes a cookie is told once: the two frameworks differ in what they do to a value.
pub(crate) const ENCODING: &str = "SvelteKit wrote a cookie's value through `encodeURIComponent` and read it back decoded. FSR reads and writes it as it is, so a value that may hold more than letters, digits and `-_.~` goes through `encodeURIComponent` where it is set and `decodeURIComponent` where it is read";

#[cfg(test)]
mod tests {
  use super::*;
  use oxc_allocator::Allocator;
  use oxc_ast::ast::{Declaration, Statement};

  #[test]
  fn each_use_of_the_three_names_is_found() {
    let text = "export function load() {\n\tconst seen = jar.get('seen');\n\tsend({ 'Cache-Control': 'max-age=60', age: String(1) });\n\tjar.set('a', 'b', { path: '/' });\n\treturn req.headers.get('x');\n}\n";
    let allocator = Allocator::default();
    let parsed = crate::syntax::parse(&allocator, "page.loader.ts", text).unwrap();
    let Statement::ExportDeclaration(export) = &parsed.body()[0] else { panic!("an export") };
    let Declaration::FunctionDeclaration(function) = &export.declaration else { panic!("a function") };
    let found = scan(function.body.as_ref().unwrap(), Names { cookies: Some("jar"), request: Some("req"), set_headers: Some("send") });
    assert_eq!((found.gets.len(), found.writes.len(), found.headers.len()), (1, 1, 1));
    assert_eq!(found.set_headers.iter().map(|(_, headers)| headers.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()).collect::<Vec<_>>(), [["Cache-Control", "age"]]);
    assert!(found.sets_headers() && found.request_other.is_none(), "{:?} {:?}", found.set_headers_other, found.request_other);
  }
}
