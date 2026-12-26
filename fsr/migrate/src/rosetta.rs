//! rosetta, rewritten onto FSR's catalogs and its `t`. rosetta is a table and a lookup with no bindings for a framework, so an application wraps an instance in code of its own. The pass moves the message files, each call on an instance that it can rewrite where the instance is made and the `import()` that loads a locale's table. A wrapper is left with a note.

use std::collections::BTreeMap;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Argument, BindingPattern, Expression, ImportDeclarationSpecifier, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};

use crate::catalogs::{from_json, locale_files, yaml, Entry, Read};
use crate::edit::Edits;
use crate::items::line_range;
use crate::syntax::{import_specifiers, is_script, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

const MODULES: [&str; 2] = ["rosetta", "rosetta/debug"];
const CLIENT: &str = "@snapfire/fsr/client";
const CATALOGS: &str = "app/locales";

/// The directories a rosetta application keeps its message files under.
const LOCALE_DIRS: [&str; 6] = ["locales", "lang", "i18n", "translations", "messages", "dictionaries"];

pub(crate) struct Rosetta;

/// A rosetta message as ICU MessageFormat: `{{name}}` is `{name}` and a place in a list, `{{0}}`, takes a name. The second answer says what the text held that has no ICU form.
fn message(text: &str) -> (String, Vec<&'static str>) {
  let mut out = String::with_capacity(text.len());
  let mut left = Vec::new();
  let mut rest = text;
  while let Some(open) = rest.find("{{") {
    out.push_str(&rest[..open]);
    let Some(close) = rest[open..].find("}}") else { break };
    let name = rest[open + 2..open + close].trim();
    if name.contains('.') {
      left.push("it reads a value inside another, `{{a.b}}`, which a message's argument cannot; hand the message the value itself");
    }
    match name.chars().all(|c| c.is_ascii_digit()) && !name.is_empty() {
      true => out.push_str(&format!("{{arg{name}}}")),
      false => out.push_str(&format!("{{{name}}}")),
    }
    rest = &rest[open + close + 2..];
  }
  out.push_str(rest);
  left.dedup();
  (out, left)
}

fn catalogs(tree: &mut Tree, report: &mut Report) {
  let mut merged: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
  for (path, tag) in locale_files(tree, &LOCALE_DIRS) {
    let Some(serde_json::Value::Object(root)) = tree.text(&path).and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok()) else {
      report.note(&path, 0, "not read as a message file: it is not a JSON object of messages");
      continue;
    };
    let catalog = format!("{CATALOGS}/{tag}.yaml");
    let mut read = |_: &str, value: &serde_json::Value| match value {
      serde_json::Value::Object(_) => Read::Nested,
      serde_json::Value::String(text) => {
        let (text, left) = message(text);
        Read::Message(text, left)
      }
      serde_json::Value::Number(number) => Read::Message(number.to_string(), Vec::new()),
      serde_json::Value::Bool(flag) => Read::Message(flag.to_string(), Vec::new()),
      serde_json::Value::Array(_) | serde_json::Value::Null => Read::Left("is a list or null, which a catalog does not hold, so it was left out; give each item a key of its own"),
    };
    merged.entry(tag).or_default().extend(from_json("", &root, &catalog, &mut read, report));
    tree.remove(&path);
  }
  for (tag, entries) in merged {
    tree.insert(format!("{CATALOGS}/{tag}.yaml"), yaml(&entries).into_bytes());
  }
}

/// What a file does with the rosetta instances it makes.
struct Found<'i> {
  factory: &'i str,
  /// Each instance: its name and the statement that makes it.
  instances: Vec<(String, Span)>,
  /// Each call of a member of an instance: the instance, the member, the call and its arguments, none when one is spread.
  calls: Vec<(String, String, Span, Option<Vec<Span>>)>,
  references: Vec<(String, Span)>,
  taken: Vec<Span>,
}

impl<'a, 'i> Visit<'a> for Found<'i> {
  fn visit_variable_declaration(&mut self, declaration: &js::VariableDeclaration<'a>) {
    if let [declarator] = declaration.declarations.as_slice() {
      if let (BindingPattern::BindingIdentifier(name), Some(Expression::CallExpression(call))) = (&declarator.id, &declarator.init) {
        if matches!(&call.callee, Expression::Identifier(callee) if callee.name == self.factory) {
          self.instances.push((name.name.to_string(), declaration.span));
          if let Expression::Identifier(callee) = &call.callee {
            self.taken.push(callee.span);
          }
        }
      }
    }
    walk::walk_variable_declaration(self, declaration);
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let Expression::StaticMemberExpression(member) = &call.callee {
      if let Expression::Identifier(object) = &member.object {
        if self.instances.iter().any(|(name, _)| *name == object.name.as_str()) {
          let spread = call.arguments.iter().any(|argument| matches!(argument, Argument::SpreadElement(_)));
          self.calls.push((object.name.to_string(), member.property.name.to_string(), call.span, (!spread).then(|| call.arguments.iter().map(GetSpan::span).collect())));
          self.taken.push(object.span);
        }
      }
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    self.references.push((identifier.name.to_string(), identifier.span));
  }
}

fn rewritten(path: &str, text: &str, parsed: &Parsed, report: &mut Report) -> Option<String> {
  let mut imports = Vec::new();
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    if !MODULES.contains(&lossy(import.source.value).as_str()) {
      continue;
    }
    for specifier in import_specifiers(import) {
      if let ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier) = specifier {
        imports.push((specifier.local.name.to_string(), line_range(text, parsed.range(import.span))));
      }
    }
  }
  let (factory, import_line) = imports.first()?.clone();
  let mut found = Found { factory: &factory, instances: Vec::new(), calls: Vec::new(), references: Vec::new(), taken: Vec::new() };
  found.visit_program(&parsed.program);

  let mut edits = Edits::default();
  let (mut reads, mut tags) = (false, false);
  let mut wrapped: Vec<String> = Vec::new();
  for (instance, member, call, args) in &found.calls {
    let written = |span: &Span| &text[parsed.range(*span)];
    match (member.as_str(), args.as_deref()) {
      ("t", Some([key])) => {
        edits.replace(parsed.range(*call), format!("t({})", written(key)));
        reads = true;
      }
      ("t", Some([key, params])) => {
        edits.replace(parsed.range(*call), format!("t({}, {})", written(key), written(params)));
        reads = true;
      }
      ("locale", Some([])) => {
        edits.replace(parsed.range(*call), "localeTag()");
        tags = true;
      }
      ("t", Some(_)) => {
        report.note(path, parsed.line(*call), format!("`{instance}.t` names a language of its own, which FSR's `t` does not take: a message is read in the locale of the request"));
        wrapped.push(instance.clone());
      }
      ("t", None) => {
        report.note(path, parsed.line(*call), format!("`{instance}.t` is handed its arguments spread, in a wrapper of the application's own. FSR's `t` from `{CLIENT}` reads the request's locale and the catalogs with no instance and no provider, so call it where the wrapper's `t` is called and take the wrapper out"));
        wrapped.push(instance.clone());
      }
      _ => {
        report.note(path, parsed.line(*call), format!("`{instance}.{member}` sets a locale or its table. FSR reads the catalogs and the request's locale itself, so the call can go"));
        wrapped.push(instance.clone());
      }
    }
  }
  for (name, at) in &found.references {
    if found.instances.iter().any(|(instance, _)| instance == name) && !found.taken.contains(at) && !wrapped.contains(name) {
      report.note(path, parsed.line(*at), format!("`{name}` is a rosetta instance handed on as a value; where its `t` is called, call `t` from `{CLIENT}`"));
      wrapped.push(name.clone());
    }
  }
  let client: Vec<&str> = [(reads, "t"), (tags, "localeTag")].iter().filter(|(needed, _)| *needed).map(|(_, name)| *name).collect();
  let import = if client.is_empty() { String::new() } else { format!("import {{ {} }} from \"{CLIENT}\";\n", client.join(", ")) };
  match wrapped.is_empty() {
    true => {
      for (_, declaration) in &found.instances {
        edits.replace(line_range(text, parsed.range(*declaration)), "");
      }
      edits.replace(import_line, import);
    }
    false => edits.replace(import_line.start..import_line.start, import),
  }
  let out = edits.apply(text);
  (out != text).then_some(out)
}

impl Pass for Rosetta {
  fn name(&self) -> &'static str {
    "rosetta"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let scripts: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    let uses = |text: &str| MODULES.iter().any(|module| text.contains(&format!("\"{module}\"")) || text.contains(&format!("'{module}'")));
    if !scripts.iter().any(|path| tree.text(path).is_some_and(uses)) {
      return;
    }
    catalogs(tree, report);
    for path in scripts {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !uses(&text) {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      if let Some(moved) = rewritten(&path, &text, &parsed, report) {
        tree.insert(path, moved);
      }
    }
    crate::message_imports::emptied(tree, &LOCALE_DIRS, report);
    crate::catalogs::declare(tree, report, None);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn run(files: &[(&str, &str)]) -> (Tree, Report) {
    let mut tree = Tree::new();
    for (path, text) in files {
      tree.insert(*path, *text);
    }
    let mut report = Report::default();
    Rosetta.run(&mut tree, &mut report);
    (tree, report)
  }

  const EN: &str = r#"{ "intro": { "welcome": "Welcome, {{username}}!", "pair": "{{0}} and {{1}}" } }"#;
  const DE: &str = r#"{ "intro": { "welcome": "Willkommen, {{username}}!", "pair": "{{0}} und {{1}}" } }"#;

  #[test]
  fn message_files_become_catalogs_and_a_call_on_an_instance_is_fsrs_t() {
    let title = "import rosetta from \"rosetta\";\n\nconst i18n = rosetta();\n\nexport default function Title({ username }) {\n  return <h1 lang={i18n.locale()}>{i18n.t(\"intro.welcome\", { username })}</h1>;\n}\n";
    let (tree, report) = run(&[("app/src/components/title.js", title), ("app/src/locales/en.json", EN), ("app/src/locales/de.json", DE)]);
    assert_eq!(tree.text("app/locales/de.yaml").unwrap(), "intro:\n  welcome: \"Willkommen, {username}!\"\n  pair: \"{arg0} und {arg1}\"\n");
    assert_eq!(tree.text("app/src/components/title.js").unwrap(), "import { t, localeTag } from \"@snapfire/fsr/client\";\n\n\nexport default function Title({ username }) {\n  return <h1 lang={localeTag()}>{t(\"intro.welcome\", { username })}</h1>;\n}\n");
    assert_eq!(report.config, ["[locales]\nsupported = [\"en\", \"de\"]\ndefault = \"en\"\n"]);
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  #[test]
  fn a_wrapper_around_an_instance_is_left_with_a_note_and_the_import_of_a_table_is_emptied() {
    let wrapper = "import rosetta from \"rosetta\";\n\nconst i18n = rosetta();\ni18n.locale(\"en\");\n\nexport const wrapped = {\n  t: (...args) => i18n.t(...args),\n};\n";
    let loader = "export async function load({ params }) {\n  const { default: lngDict = {} } = await import(`../../src/locales/${params.lng}.json`);\n  return { lngDict };\n}\n";
    let (tree, report) = run(&[("app/src/lib/i18n.js", wrapper), ("app/routes/[lng]/page.loader.ts", loader), ("app/src/locales/en.json", EN)]);
    assert_eq!(tree.text("app/src/lib/i18n.js").unwrap(), wrapper);
    assert!(tree.text("app/routes/[lng]/page.loader.ts").unwrap().contains("const { default: lngDict = {} } = await Promise.resolve({ default: {} });"));
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    for expected in [
      "app/src/lib/i18n.js:4: `i18n.locale` sets a locale or its table",
      "app/src/lib/i18n.js:7: `i18n.t` is handed its arguments spread",
      "app/routes/[lng]/page.loader.ts:2: this `import()` loaded a locale's messages",
    ] {
      assert!(notes.iter().any(|note| note.starts_with(expected)), "no note starting `{expected}` among {notes:#?}");
    }
  }
}
