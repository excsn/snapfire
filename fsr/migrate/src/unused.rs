//! What the migrated project cannot use, left out of it when the migration ends. The results name each file with why.

use std::collections::{BTreeMap, BTreeSet};

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Expression};
use oxc_ast_visit::{walk, Visit};

use crate::syntax::{is_script, parse, specifiers};
use crate::{Pass, Report, Tree};

/// Whether `path` is a test of the application's own.
fn is_test(path: &str) -> bool {
  let file = path.rsplit('/').next().unwrap_or(path);
  file.contains(".test.") || file.contains(".spec.")
}

/// Whether `path` is a script the project uses only when something imports it.
fn is_candidate(path: &str) -> bool {
  (path.starts_with("app/src/") || path.starts_with("app/tests/")) && is_script(path) && !is_test(path) && !matches!(path, "app/src/main.ts" | "app/src/main.tsx")
}

/// The script a specifier names from `from`. The specifier is a relative path or a path under `@src/`, `@routes/` or `@tests/`. A `.js` specifier names the TypeScript source that compiles to it.
pub(crate) fn resolve(tree: &Tree, from: &str, source: &str) -> Option<String> {
  let base = match source.split_once('/') {
    Some(("@src", rest)) => format!("app/src/{rest}"),
    Some(("@routes", rest)) => format!("app/routes/{rest}"),
    Some(("@tests", rest)) => format!("app/tests/{rest}"),
    _ if source.starts_with("./") || source.starts_with("../") => {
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
      parts.join("/")
    }
    _ => return None,
  };
  let stem = [".js", ".jsx", ".mjs"].iter().find_map(|ext| base.strip_suffix(ext)).unwrap_or(&base);
  let tails = ["", ".ts", ".tsx", ".js", ".jsx", ".mts", ".mjs", "/index.ts", "/index.tsx", "/index.js", "/index.jsx"];
  std::iter::once(base.clone()).chain(tails.iter().map(|tail| format!("{stem}{tail}"))).find(|path| tree.text(path).is_some() && is_script(path))
}

/// The start of each `import()` whose module is a template: the text before its first `${`.
struct Templates {
  starts: Vec<String>,
}

impl<'a> Visit<'a> for Templates {
  fn visit_import_expression(&mut self, call: &js::ImportExpression<'a>) {
    if let Expression::TemplateLiteral(template) = &call.source {
      if let Some(first) = template.quasis.first() {
        self.starts.push(first.value.raw.to_string());
      }
    }
    walk::walk_import_expression(self, call);
  }
}

/// Each script of `tree` with the scripts it imports, whether for a value, for a type or as the program runs.
pub(crate) fn imports(tree: &Tree) -> BTreeMap<String, BTreeSet<String>> {
  let scripts: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
  let mut out = BTreeMap::new();
  for path in &scripts {
    let Some(text) = tree.text(path) else { continue };
    let allocator = Allocator::default();
    let Ok(parsed) = parse(&allocator, path, text) else { continue };
    let mut found: BTreeSet<String> = specifiers(&parsed).into_iter().filter_map(|specifier| resolve(tree, path, &specifier.value)).collect();
    let mut templates = Templates { starts: Vec::new() };
    templates.visit_program(&parsed.program);
    for start in templates.starts {
      // A module chosen as the program runs: every script its fixed start could name is imported.
      if let Some(under) = resolve_dir(path, &start) {
        found.extend(scripts.iter().filter(|script| script.starts_with(&under)).cloned());
      }
    }
    out.insert(path.clone(), found);
  }
  out
}

/// The last pass: leaves out what the migrated project cannot use. A script that cannot load without an absent package goes, then a test FSR's testing API cannot run, then each script that only those imported. A script nothing imported in the application as it came is not this pass's to judge and stays.
pub(crate) struct Finish;

impl Pass for Finish {
  fn name(&self) -> &'static str {
    "finish"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let absent = report.absent.clone();
    if !absent.is_empty() {
      crate::absent::apply(tree, &absent, report);
    }
    let mut imported = imports(tree);
    for (path, why) in crate::absent::unloadable(tree, &absent) {
      tree.remove(&path);
      report.removed(path, why);
    }
    for (was, is) in crate::vitest::settle(tree, report) {
      if let Some(targets) = imported.remove(&was) {
        imported.insert(is, targets);
      }
    }
    loop {
      let orphaned: Vec<String> = imported
        .keys()
        .filter(|path| is_candidate(path) && tree.text(path).is_some())
        .filter(|path| {
          let mut importers = imported.iter().filter(|(_, targets)| targets.contains(*path)).map(|(importer, _)| importer).peekable();
          importers.peek().is_some() && importers.all(|importer| tree.text(importer).is_none())
        })
        .cloned()
        .collect();
      if orphaned.is_empty() {
        break;
      }
      for path in orphaned {
        tree.remove(&path);
        report.removed(path, "only what was left out imported it");
      }
    }
    let removed: BTreeSet<&str> = report.removed.iter().map(|removed| removed.file.as_str()).collect();
    report.notes.retain(|note| !removed.contains(note.file.as_str()));
  }
}

/// The path prefix a template's fixed start names from `from`.
fn resolve_dir(from: &str, start: &str) -> Option<String> {
  let (dir, _) = start.rsplit_once('/')?;
  let mut parts: Vec<&str> = match dir.split_once('/').map_or((dir, ""), |(head, rest)| (head, rest)) {
    ("@src", _) => vec!["app", "src"],
    (".", _) | ("..", _) => {
      let mut parts: Vec<&str> = from.split('/').collect();
      parts.pop();
      parts
    }
    _ => return None,
  };
  for part in dir.split('/') {
    match part {
      "." | "" | "@src" => {}
      ".." => {
        parts.pop()?;
      }
      other => parts.push(other),
    }
  }
  Some(format!("{}/", parts.join("/")))
}
