//! The `which` package as `system.which`, which answers the program's path or null. `which(name)` rejects when the program is not found, so it is written with that rejection. `which(name, { nothrow: true })` and its `sync` form are the member as it is.

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Argument, Expression, MemberExpression, ObjectPropertyKind, PropertyKey};
use oxc_ast_visit::{walk, Visit};
use oxc_span::GetSpan;

use crate::edit::Edits;
use crate::items::line_range;
use crate::packages::{held, std_member, Held};
use crate::syntax::{is_script, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

pub(crate) struct Which;

impl Pass for Which {
  fn name(&self) -> &'static str {
    "which"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let paths: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    for path in paths {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains("which") {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      let held = held(&parsed, &text, "which");
      if held.is_empty() {
        continue;
      }
      let (member, import) = std_member(&parsed, "system");
      let mut uses = Uses { parsed: &parsed, text: &text, held: &held, member: &member, edits: Edits::default(), unmapped: Vec::new() };
      uses.visit_program(&parsed.program);
      let Uses { mut edits, unmapped, .. } = uses;
      if !unmapped.is_empty() {
        for (line, written) in unmapped {
          report.note(&path, line, format!("`{written}`: `which` has no FSR counterpart for this use, so the file still imports it"));
        }
        continue;
      }
      let mut import = import;
      for h in &held {
        if !h.dynamic && import.is_some() {
          edits.replace(h.binding.clone(), import.take().unwrap_or_default());
        } else {
          edits.replace(if h.dynamic { h.binding.clone() } else { line_range(&text, h.binding.clone()) }, "");
        }
      }
      if let Some(import) = import {
        let at = parsed.body().first().map(|item| parsed.range(item.span()).start).unwrap_or(0);
        edits.replace(at..at, format!("{import}\n"));
      }
      tree.insert(path, edits.apply(&text));
    }
  }
}

struct Uses<'a> {
  parsed: &'a Parsed<'a>,
  text: &'a str,
  held: &'a [Held],
  member: &'a str,
  edits: Edits,
  /// Each use with no member, by line and as written.
  unmapped: Vec<(usize, String)>,
}

/// Whether `options` is `{ nothrow: true }` and nothing else.
fn nothrow(options: &Argument) -> bool {
  let Argument::ObjectExpression(object) = options else { return false };
  let [ObjectPropertyKind::ObjectProperty(only)] = object.properties.as_slice() else { return false };
  matches!(&only.key, PropertyKey::StaticIdentifier(key) if key.name == "nothrow") && matches!(&only.value, Expression::BooleanLiteral(b) if b.value)
}

impl Uses<'_> {
  fn holds(&self, name: &str) -> bool {
    self.held.iter().any(|h| name == h.local.as_str() && !h.namespace)
  }

  /// `which(name)` awaited, `which(name, { nothrow: true })` awaited and `which.sync(name, { nothrow: true })` as the member call.
  fn mapped(&self, call: &js::CallExpression, awaited: bool) -> Option<String> {
    let sync = match &call.callee {
      Expression::Identifier(callee) if self.holds(&callee.name) => false,
      Expression::StaticMemberExpression(m) if m.property.name == "sync" && matches!(&m.object, Expression::Identifier(object) if self.holds(&object.name)) => true,
      _ => return None,
    };
    let name = call.arguments.first()?;
    let written = &self.text[self.parsed.range(name.span())];
    match (call.arguments.get(1), sync, awaited) {
      (Some(options), _, _) if call.arguments.len() == 2 && nothrow(options) && (sync || awaited) => Some(format!("{}.which({written})", self.member)),
      (None, false, true) => {
        let missing = match name {
          Argument::StringLiteral(literal) => format!("{:?}", format!("not found: {}", lossy(literal.value))),
          Argument::Identifier(_) => format!("`not found: ${{{written}}}`"),
          _ => return None,
        };
        Some(format!("({}.which({written}) ?? Promise.reject(new Error({missing})))", self.member))
      }
      _ => None,
    }
  }
}

impl<'a> Visit<'a> for Uses<'_> {
  fn visit_import_declaration(&mut self, _: &js::ImportDeclaration<'a>) {}

  fn visit_expression(&mut self, n: &Expression<'a>) {
    let (span, call, awaited) = match n {
      Expression::AwaitExpression(awaited) => match &awaited.argument {
        Expression::CallExpression(call) => (awaited.span, call, true),
        _ => return walk::walk_expression(self, n),
      },
      Expression::CallExpression(call) => (call.span, call, false),
      _ => return walk::walk_expression(self, n),
    };
    match self.mapped(call, awaited) {
      Some(written) if awaited => self.edits.replace(self.parsed.range(span), format!("await {written}")),
      Some(written) => self.edits.replace(self.parsed.range(span), written),
      None => walk::walk_expression(self, n),
    }
  }

  fn visit_member_expression(&mut self, n: &MemberExpression<'a>) {
    if let Expression::Identifier(object) = n.object() {
      if self.held.iter().any(|h| object.name == h.local.as_str()) {
        self.unmapped.push((self.parsed.line(n.span()), self.text[self.parsed.range(n.span())].to_owned()));
        return;
      }
    }
    walk::walk_member_expression(self, n);
  }

  fn visit_identifier_reference(&mut self, n: &js::IdentifierReference<'a>) {
    if self.held.iter().any(|h| n.name == h.local.as_str()) {
      self.unmapped.push((self.parsed.line(n.span), n.name.to_string()));
    }
  }
}
