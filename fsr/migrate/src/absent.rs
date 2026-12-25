//! A package `migrate.toml` marks `absent`: one that is not there when the application runs. Each `import()` of it is written as a rejected promise. A module of the application that imports it cannot load either, so it is left out of the project: each `import()` of it is the same rejection and each type read from it is `any`.

use std::collections::{BTreeMap, BTreeSet};

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Declaration, Expression, ImportDeclarationSpecifier, ModuleExportName, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::Span;

use crate::edit::Edits;
use crate::items::line_range;
use crate::syntax::{import_specifiers, is_script, lossy, parse};
use crate::{Report, Tree};

/// What an `import()` that cannot load is written as, naming the package that is missing.
fn rejection(package: &str) -> String {
  format!("Promise.reject(new TypeError(\"Failed to resolve module specifier '{package}'\"))")
}

/// One script's imports: what it needs loaded with it, what it loads later and what it reads types from.
struct Imports {
  /// Each module imported for a value, with the line of the import.
  needed: Vec<(String, usize)>,
  /// Each `import()` of a module named by a string, by where the call is written.
  later: Vec<(String, std::ops::Range<usize>)>,
  /// Each import of types alone: the module, the lines of the import and each name it binds with the export it names.
  types: Vec<(String, std::ops::Range<usize>, Vec<(String, String)>)>,
  /// What each export is: a type, a value or both.
  exports: BTreeMap<String, Exported>,
}

#[derive(Clone, Copy, PartialEq)]
enum Exported {
  Type,
  Value,
  Both,
}

/// What an import of types alone becomes when its module is left out: each name as `any`.
fn as_any(names: &[(String, String)], exports: &BTreeMap<String, Exported>) -> String {
  let mut out = String::new();
  for (local, imported) in names {
    match exports.get(imported).copied().unwrap_or(Exported::Both) {
      Exported::Type => out.push_str(&format!("type {local} = any;\n")),
      Exported::Value => out.push_str(&format!("declare const {local}: any;\n")),
      Exported::Both => out.push_str(&format!("declare const {local}: any;\ntype {local} = any;\n")),
    }
  }
  out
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
  let (mut needed, mut types, mut exports) = (Vec::new(), Vec::new(), BTreeMap::new());
  for item in parsed.body() {
    match item {
      Statement::ImportDeclaration(import) => {
        let specifiers = import_specifiers(import);
        let types_only = import.import_kind.is_type() || (!specifiers.is_empty() && specifiers.iter().all(|s| matches!(s, ImportDeclarationSpecifier::ImportSpecifier(n) if n.import_kind.is_type())));
        if !types_only {
          needed.push((lossy(import.source.value), parsed.line(import.span)));
          continue;
        }
        let names = specifiers
          .iter()
          .map(|specifier| match specifier {
            ImportDeclarationSpecifier::ImportSpecifier(named) => {
              let imported = match &named.imported {
                ModuleExportName::IdentifierName(i) => i.name.to_string(),
                ModuleExportName::IdentifierReference(i) => i.name.to_string(),
                ModuleExportName::StringLiteral(s) => lossy(s.value),
              };
              (named.local.name.to_string(), imported)
            }
            ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => (default.local.name.to_string(), "default".to_owned()),
            ImportDeclarationSpecifier::ImportNamespaceSpecifier(all) => (all.local.name.to_string(), "*".to_owned()),
          })
          .collect();
        types.push((lossy(import.source.value), line_range(text, parsed.range(import.span)), names));
      }
      Statement::ExportFromDeclaration(export) if !export.export_kind.is_type() => needed.push((lossy(export.source.value), parsed.line(export.span))),
      Statement::ExportAllDeclaration(export) if !export.export_kind.is_type() => needed.push((lossy(export.source.value), parsed.line(export.span))),
      Statement::ExportDeclaration(export) => match &export.declaration {
        Declaration::TSInterfaceDeclaration(held) => drop(exports.insert(held.id.name.to_string(), Exported::Type)),
        Declaration::TSTypeAliasDeclaration(held) => drop(exports.insert(held.id.name.to_string(), Exported::Type)),
        Declaration::FunctionDeclaration(held) => drop(held.id.as_ref().map(|id| exports.insert(id.name.to_string(), Exported::Value))),
        Declaration::VariableDeclaration(held) => {
          for declared in &held.declarations {
            if let js::BindingPattern::BindingIdentifier(id) = &declared.id {
              exports.insert(id.name.to_string(), Exported::Value);
            }
          }
        }
        _ => {}
      },
      Statement::ExportDefaultDeclaration(_) => drop(exports.insert("default".to_owned(), Exported::Value)),
      _ => {}
    }
  }
  let mut later = Later { found: Vec::new() };
  later.visit_program(&parsed.program);
  Some(Imports { needed, later: later.found.into_iter().map(|(source, span)| (source, parsed.range(span))).collect(), types, exports })
}

/// The absent package `source` names: the package itself or a path inside it.
fn package_of<'p>(absent: &'p BTreeSet<String>, source: &str) -> Option<&'p String> {
  absent.iter().find(|package| source == package.as_str() || source.strip_prefix(package.as_str()).is_some_and(|rest| rest.starts_with('/')))
}

/// Why nothing loads a package the map marks absent.
const ABSENT: &str = "which the map marks absent, so nothing could load it";

/// Each script of `tree` a spec cannot load, with why. Either it imports a module only a host or a terminal program has, for a value, or it imports a script that does.
pub(crate) fn beyond_a_spec(tree: &Tree) -> BTreeMap<String, String> {
  use snapfire_fsr_lower::meaning::{HOST_ROOT, TERMINAL_ROOT};
  let beyond = |source: &str| [HOST_ROOT, TERMINAL_ROOT].into_iter().any(|root| source == root || source.strip_prefix(root).is_some_and(|rest| rest.starts_with('/'))).then(|| source.to_owned());
  closure(tree, &read(tree), beyond, "which a spec cannot load").into_iter().map(|(path, (_, why))| (path, why)).collect()
}

/// Each script of `tree` that cannot load without a package in `absent`, with why. Either it imports the package for a value or it imports a script that cannot load.
pub(crate) fn unloadable(tree: &Tree, absent: &BTreeSet<String>) -> BTreeMap<String, String> {
  closure(tree, &read(tree), |source| package_of(absent, source).cloned(), ABSENT).into_iter().map(|(path, (_, why))| (path, why)).collect()
}

fn read(tree: &Tree) -> BTreeMap<String, Imports> {
  let mut scripts = BTreeMap::new();
  for path in tree.paths().filter(|p| is_script(p)) {
    if let Some(imports) = tree.text(path).and_then(|text| imports_of(path, text)) {
      scripts.insert(path.to_owned(), imports);
    }
  }
  scripts
}

/// Each script that cannot load, with the module it is missing and why it needs it. `missing` names the module a specifier stands for when nothing could load it and `because` says why nothing could.
fn closure(tree: &Tree, scripts: &BTreeMap<String, Imports>, missing: impl Fn(&str) -> Option<String>, because: &str) -> BTreeMap<String, (String, String)> {
  let mut unloadable: BTreeMap<String, (String, String)> = BTreeMap::new();
  for (path, imports) in scripts {
    if let Some(package) = imports.needed.iter().find_map(|(source, _)| missing(source)) {
      unloadable.insert(path.clone(), (package.clone(), format!("imports `{package}`, {because}")));
    }
  }
  loop {
    let mut grew = false;
    for (path, imports) in scripts {
      if unloadable.contains_key(path) {
        continue;
      }
      let through = imports.needed.iter().find_map(|(source, _)| crate::unused::resolve(tree, path, source).and_then(|target| unloadable.get(&target).map(|(package, _)| (target, package.clone()))));
      if let Some((target, package)) = through {
        unloadable.insert(path.clone(), (package.clone(), format!("imports `{target}`, which cannot load without `{package}`")));
        grew = true;
      }
    }
    if !grew {
      return unloadable;
    }
  }
}

/// Writes each `import()` that cannot load without a package in `absent` as the rejection and each type read from a script that cannot load as `any`. The scripts themselves are left out when the migration ends.
pub(crate) fn apply(tree: &mut Tree, absent: &BTreeSet<String>, report: &mut Report) {
  let scripts = read(tree);
  let unloadable = closure(tree, &scripts, |source| package_of(absent, source).cloned(), ABSENT);
  for (path, imports) in &scripts {
    if unloadable.contains_key(path) {
      continue;
    }
    let mut edits = Edits::default();
    let mut changed = false;
    for (source, range) in &imports.later {
      let package = package_of(absent, source).cloned().or_else(|| crate::unused::resolve(tree, path, source).and_then(|target| unloadable.get(&target).map(|(package, _)| package.clone())));
      if let Some(package) = package {
        edits.replace(range.clone(), rejection(&package));
        changed = true;
      }
    }
    for (source, lines, names) in &imports.types {
      let Some(target) = crate::unused::resolve(tree, path, source).filter(|target| unloadable.contains_key(target)) else { continue };
      edits.replace(lines.clone(), as_any(names, &scripts[&target].exports));
      let named: Vec<String> = names.iter().map(|(local, _)| format!("`{local}`")).collect();
      report.note(path, 0, format!("{} came from `{target}`, which is left out, so each is `any` here", named.join(", ")));
      changed = true;
    }
    if changed {
      let rewritten = edits.apply(tree.text(path).unwrap_or_default());
      tree.insert(path.clone(), rewritten);
    }
  }
}
