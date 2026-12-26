//! The `import()` an application loads a locale's messages with. Once a pass has turned the message files into catalogs the import has nothing to load, so it answers an empty table.

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Expression};
use oxc_ast_visit::{walk, Visit};
use oxc_span::Span;

use crate::catalogs::is_tag;
use crate::edit::Edits;
use crate::syntax::{is_script, lossy, parse};
use crate::{Report, Tree};

const EMPTY: &str = "Promise.resolve({ default: {} })";

/// Each `import()` with what it names, a `*` standing where the name is worked out as the program runs.
#[derive(Default)]
struct Imports {
  found: Vec<(Span, String)>,
}

impl<'a> Visit<'a> for Imports {
  fn visit_import_expression(&mut self, import: &js::ImportExpression<'a>) {
    match &import.source {
      Expression::StringLiteral(text) => self.found.push((import.span, lossy(text.value))),
      Expression::TemplateLiteral(template) => self.found.push((import.span, template.quasis.iter().map(|quasi| quasi.value.cooked.map(lossy).unwrap_or_default()).collect::<Vec<_>>().join("*"))),
      _ => {}
    }
    walk::walk_import_expression(self, import);
  }
}

/// Whether `named` is a locale's message file under one of `dirs`: `<dir>/<tag>.json` or `<dir>/<tag>/<namespace>.json`, the tag or the namespace written out or worked out.
fn loads_messages(named: &str, dirs: &[&str]) -> bool {
  let segments: Vec<&str> = named.split('/').collect();
  let Some(stem) = segments.last().and_then(|file| file.strip_suffix(".json")) else { return false };
  let locale = |part: &str| part.contains('*') || is_tag(part);
  let above = segments.len().checked_sub(2).map(|at| segments[at]);
  (locale(stem) || above.is_some_and(locale)) && segments.iter().any(|segment| dirs.contains(segment))
}

/// Rewrites every `import()` of a message file under one of `dirs` to answer an empty table, with a note.
pub(crate) fn emptied(tree: &mut Tree, dirs: &[&str], report: &mut Report) {
  let scripts: Vec<String> = tree.paths().filter(|path| path.starts_with("app/") && is_script(path)).map(str::to_owned).collect();
  for path in scripts {
    let Some(text) = tree.text(&path).filter(|text| text.contains("import(")).map(str::to_owned) else { continue };
    let allocator = Allocator::default();
    let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
    let mut imports = Imports::default();
    imports.visit_program(&parsed.program);
    let mut edits = Edits::default();
    for (span, named) in imports.found.iter().filter(|(_, named)| loads_messages(named, dirs)) {
      edits.replace(parsed.range(*span), EMPTY);
      report.note(&path, parsed.line(*span), "this `import()` loaded a locale's messages, which FSR reads from `app/locales/<tag>.yaml` itself. It answers an empty table now, so what hands the table on can go");
    }
    let out = edits.apply(&text);
    if out != text {
      tree.insert(path, out);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn an_import_of_a_message_file_answers_an_empty_table_and_any_other_is_left() {
    let mut tree = Tree::new();
    let loader = "export default async function load(locale: string) {\n  const settings = await import(\"./settings.json\");\n  const pictures = await import(`../pictures/${locale}.json`);\n  return import(`../compiled-lang/${locale}.json`).then((module) => module.default);\n}\n";
    tree.insert("app/src/helper/load.ts", loader);
    tree.insert("app/src/helper/resources.ts", "export const load = (lng: string, ns: string) => import(`@/locales/${lng}/${ns}.json`);\nexport const english = () => import(\"../lang/en.json\");\n");
    let mut report = Report::default();
    emptied(&mut tree, &["lang", "compiled-lang", "locales"], &mut report);
    assert_eq!(tree.text("app/src/helper/load.ts").unwrap(), "export default async function load(locale: string) {\n  const settings = await import(\"./settings.json\");\n  const pictures = await import(`../pictures/${locale}.json`);\n  return Promise.resolve({ default: {} }).then((module) => module.default);\n}\n");
    assert_eq!(tree.text("app/src/helper/resources.ts").unwrap(), "export const load = (lng: string, ns: string) => Promise.resolve({ default: {} });\nexport const english = () => Promise.resolve({ default: {} });\n");
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert_eq!(notes.len(), 3, "{notes:#?}");
    assert!(notes[0].starts_with("app/src/helper/load.ts:4: this `import()` loaded a locale's messages"), "{notes:#?}");
  }
}
