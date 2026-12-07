//! A package `migrate.toml` marks `absent`: one that is not there when the application runs. Each `import()` of it is written as a rejected promise. So is each `import()` of a module of the application that imports it, since that module cannot load either.

use std::collections::{BTreeMap, BTreeSet};

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Expression, ImportDeclarationSpecifier, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::Span;

use crate::edit::Edits;
use crate::syntax::{import_specifiers, is_script, lossy, parse};
use crate::{Report, Tree};

/// What an `import()` that cannot load is written as, naming the package that is missing.
fn rejection(package: &str) -> String {
  format!("Promise.reject(new TypeError(\"Failed to resolve module specifier '{package}'\"))")
}

/// One script's imports: what it needs loaded with it and what it loads later.
struct Imports {
  /// Each module imported for a value, with the line of the import.
  needed: Vec<(String, usize)>,
  /// Each `import()` of a module named by a string, by where the call is written.
  later: Vec<(String, std::ops::Range<usize>)>,
}

struct Later {
  found: Vec<(String, Span)>,
}

impl<'a> Visit<'a> for Later {
  fn visit_import_expression(&mut self, call: &js::ImportExpression<'a>) {
    if let Expression::StringLiteral(source) = &call.source {
      self.found.push((lossy(source.value), call.span));
    }
    walk::walk_import_expression(self, call);
  }
}

fn imports_of(path: &str, text: &str) -> Option<Imports> {
  let allocator = Allocator::default();
  let parsed = parse(&allocator, path, text).ok()?;
  let mut needed = Vec::new();
  for item in parsed.body() {
    match item {
      Statement::ImportDeclaration(import) if !import.import_kind.is_type() => {
        let specifiers = import_specifiers(import);
        let types_only = !specifiers.is_empty() && specifiers.iter().all(|s| matches!(s, ImportDeclarationSpecifier::ImportSpecifier(n) if n.import_kind.is_type()));
        if !types_only {
          needed.push((lossy(import.source.value), parsed.line(import.span)));
        }
      }
      Statement::ExportFromDeclaration(export) if !export.export_kind.is_type() => needed.push((lossy(export.source.value), parsed.line(export.span))),
      Statement::ExportAllDeclaration(export) if !export.export_kind.is_type() => needed.push((lossy(export.source.value), parsed.line(export.span))),
      _ => {}
    }
  }
  let mut later = Later { found: Vec::new() };
  later.visit_program(&parsed.program);
  Some(Imports { needed, later: later.found.into_iter().map(|(source, span)| (source, parsed.range(span))).collect() })
}

/// The absent package `source` names: the package itself or a path inside it.
fn package_of<'p>(absent: &'p BTreeSet<String>, source: &str) -> Option<&'p String> {
  absent.iter().find(|package| source == package.as_str() || source.strip_prefix(package.as_str()).is_some_and(|rest| rest.starts_with('/')))
}

/// The script a relative `source` names from `from`. A `.js` specifier names the TypeScript source that compiles to it.
fn resolve(tree: &Tree, from: &str, source: &str) -> Option<String> {
  if !source.starts_with("./") && !source.starts_with("../") {
    return None;
  }
  let mut parts: Vec<&str> = from.split('/').collect();
  parts.pop();
  for part in source.split('/') {
    match part {
      "." | "" => {}
      ".." => {
        parts.pop()?;
      }
      other => parts.push(other),
    }
  }
  let base = parts.join("/");
  let stem = [".js", ".jsx", ".mjs"].iter().find_map(|ext| base.strip_suffix(ext)).unwrap_or(&base);
  let tails = ["", ".ts", ".tsx", ".js", ".jsx", ".mts", ".mjs", "/index.ts", "/index.tsx", "/index.js", "/index.jsx"];
  std::iter::once(base.clone()).chain(tails.iter().map(|tail| format!("{stem}{tail}"))).find(|path| tree.text(path).is_some() && is_script(path))
}

/// Writes every `import()` that cannot load without a package in `absent` as the rejection. Each file that imports one outright is noted.
pub(crate) fn apply(tree: &mut Tree, absent: &BTreeSet<String>, report: &mut Report) {
  let mut scripts: BTreeMap<String, Imports> = BTreeMap::new();
  for path in tree.paths().filter(|p| is_script(p)).map(str::to_owned).collect::<Vec<_>>() {
    if let Some(imports) = tree.text(&path).and_then(|text| imports_of(&path, text)) {
      scripts.insert(path, imports);
    }
  }
  let mut unloadable: BTreeMap<String, String> = BTreeMap::new();
  for (path, imports) in &scripts {
    if let Some((package, line)) = imports.needed.iter().find_map(|(source, line)| package_of(absent, source).map(|package| (package, *line))) {
      unloadable.insert(path.clone(), package.clone());
      report.note(path, line, format!("imports `{package}`, which the map marks absent, so this file cannot load: each `import()` of it is written as the rejection"));
    }
  }
  loop {
    let mut grew = false;
    for (path, imports) in &scripts {
      if unloadable.contains_key(path) {
        continue;
      }
      let through = imports.needed.iter().find_map(|(source, _)| resolve(tree, path, source).and_then(|target| unloadable.get(&target).cloned()));
      if let Some(package) = through {
        unloadable.insert(path.clone(), package);
        grew = true;
      }
    }
    if !grew {
      break;
    }
  }
  for (path, imports) in &scripts {
    let mut edits = Edits::default();
    let mut changed = false;
    for (source, range) in &imports.later {
      let package = package_of(absent, source).cloned().or_else(|| resolve(tree, path, source).and_then(|target| unloadable.get(&target).cloned()));
      if let Some(package) = package {
        edits.replace(range.clone(), rejection(&package));
        changed = true;
      }
    }
    if changed {
      let rewritten = edits.apply(tree.text(path).unwrap_or_default());
      tree.insert(path.clone(), rewritten);
    }
  }
}
