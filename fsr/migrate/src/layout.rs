//! An FSR application written against `@snapfire/fsr-client`, `@snapfire/fsr-authoring` and `@snapfire/fsr`'s `Ctx`, rewritten onto `@snapfire/fsr/client`, `@snapfire/fsr/host`, `@snapfire/fsr/terminal`, `@snapfire/fsr/template` and `@snapfire/fsr/components`.
//!
//! A standard module goes to `@snapfire/fsr/client` when every member the file reads of it is one the browser has, else to `@snapfire/fsr/host`. A body file (a loader, an action, a route handler, middleware, a theme, a sitemap or a body test) and every file of a terminal application take the host side whole.

use std::collections::BTreeMap;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Expression, ImportDeclarationSpecifier, ModuleExportName, Statement};
use oxc_ast_visit::{walk, Visit};

use snapfire_fsr_core::context::BodyKind;
use snapfire_fsr_core::testing::BODY_TEST_ENDING;
use snapfire_fsr_lower::meaning::{platform_spelling, side_modules, type_home, Side};

use snapfire_fsr_core::context::route_files;
use crate::edit::Edits;
use crate::syntax::{is_script, lossy, parse, specifiers, Parsed};
use crate::{Report, Tree};

const OLD_CLIENT: &str = "@snapfire/fsr-client";
const OLD_STD: &str = "@snapfire/fsr-client/std";
const OLD_AUTHORING: &str = "@snapfire/fsr-authoring";
const OLD_TEMPLATE: &str = "@snapfire/fsr-authoring/template";
use snapfire_fsr_lower::meaning::{CLIENT_ROOT as CLIENT, HOST_ROOT as HOST, NATIVE_ROOT as ROOT, TERMINAL_ROOT as TERMINAL};
use snapfire_fsr_lower::{COMPONENTS_MODULE as COMPONENTS, TEMPLATE_MODULE as TEMPLATE};

/// The members the browser has of `module`, as the build lists them under `@snapfire/fsr/client`. `None` for a module the browser has none of.
fn client_members(module: &str) -> Option<Vec<&'static str>> {
  side_modules(Side::Client).into_iter().find(|(held, _)| *held == module).map(|(_, names)| names)
}

/// Whether `path` is a body FSR runs in a host only: a loader, a body test or a file a body kind names.
fn is_body(path: &str) -> bool {
  let name = path.rsplit('/').next().unwrap_or(path);
  name.ends_with(route_files::LOADER_ENDING) || name.ends_with(BODY_TEST_ENDING) || BodyKind::names_file(name)
}

/// Whether `imported`, a type the old standard module exported, is one no module exports now.
fn homeless(imported: &str, is_type: bool) -> bool {
  is_type && type_home(imported).is_none() && !matches!(imported, "Scope")
}

/// Whether any file of `tree` is a terminal page, which a host renders.
fn is_terminal(tree: &Tree) -> bool {
  tree.iter().filter(|(p, _)| p.starts_with("app/")).any(|(_, bytes)| std::str::from_utf8(bytes).is_ok_and(|text| text.contains("\"@snapfire/fsr/terminal")))
}

/// The catalogs of `tree` in the first form: each `app/locales/<tag>.toml`.
fn first_form_catalogs(tree: &Tree) -> Vec<String> {
  tree.paths().filter(|p| p.strip_prefix(CATALOGS).is_some_and(|file| !file.contains('/') && file.ends_with(".toml"))).map(str::to_owned).collect()
}

const CATALOGS: &str = "app/locales/";

/// Each catalog in the first form rewritten as `<tag>.yaml` holding ICU MessageFormat, the TOML file taken out. A key counts as called by name when a script under `app/` holds it between quotes.
fn convert_catalogs(tree: &Tree, out: &mut Tree, report: &mut Report) {
  let scripts: Vec<&str> = tree.iter().filter(|(p, _)| p.starts_with("app/") && is_script(p)).filter_map(|(_, bytes)| std::str::from_utf8(bytes).ok()).collect();
  let called = |key: &str| ["\"", "'", "`"].iter().any(|quote| scripts.iter().any(|text| text.contains(&format!("{quote}{key}{quote}"))));
  for path in first_form_catalogs(tree) {
    let Some(text) = tree.text(&path) else { continue };
    match crate::catalogs::icu_catalog(text, &called) {
      Ok(converted) => {
        let yaml = format!("{}.yaml", path.trim_end_matches(".toml"));
        for note in converted.notes {
          report.note(&yaml, 0, note);
        }
        out.remove(&path);
        out.insert(yaml, converted.yaml.into_bytes());
      }
      Err(e) => report.note(&path, 0, format!("not rewritten as a YAML catalog: {e}")),
    }
  }
}

/// Whether `tree` names an old specifier anywhere under `app/` or holds a catalog in the first form.
pub fn is_old_layout(tree: &Tree) -> bool {
  !first_form_catalogs(tree).is_empty() || tree.iter().filter(|(p, _)| p.starts_with("app/")).any(|(_, bytes)| {
    std::str::from_utf8(bytes).is_ok_and(|text| text.contains(OLD_CLIENT) || text.contains(OLD_AUTHORING) || text.contains("from \"@snapfire/fsr\""))
  })
}

/// `tree` with every old specifier under `app/` rewritten and its import map renamed, leaving out each entry `supplied`, what the host adds to every import map, already maps to the same place.
pub fn relayout(tree: &Tree, supplied: &[(String, String)]) -> (Tree, Report) {
  let mut report = Report::default();
  let mut out = tree.clone();
  let terminal = is_terminal(tree);
  let paths: Vec<String> = tree.paths().filter(|p| p.starts_with("app/")).map(str::to_owned).collect();
  for path in paths {
    let Some(text) = tree.text(&path) else { continue };
    let rewritten = if path.ends_with("importmap.json") {
      import_map(text, supplied)
    } else if is_script(&path) {
      let allocator = Allocator::default();
      match parse(&allocator, &path, text) {
        Ok(parsed) => {
          let mut notes = Vec::new();
          let rewritten = script(&parsed, text, terminal || is_body(&path), &mut notes);
          for (line, message) in notes {
            report.note(&path, line, message);
          }
          rewritten
        }
        Err(e) => {
          report.note(&path, 0, format!("not rewritten, it does not parse: {e}"));
          continue;
        }
      }
    } else if path.ends_with(".vue") || path.ends_with(".svelte") || path.ends_with(".mdx") {
      component_text(text)
    } else {
      continue;
    };
    if rewritten != text {
      out.insert(path, rewritten.into_bytes());
    }
  }
  convert_catalogs(tree, &mut out, &mut report);
  (out, report)
}

/// A specifier that maps whole, with no member deciding where it goes.
fn renamed(specifier: &str) -> Option<String> {
  match specifier {
    OLD_CLIENT => Some(CLIENT.to_owned()),
    OLD_AUTHORING => Some(HOST.to_owned()),
    OLD_TEMPLATE => Some(TEMPLATE.to_owned()),
    _ => specifier.strip_prefix("@snapfire/fsr-client/").filter(|rest| *rest != "std").map(|rest| format!("{CLIENT}/{rest}")),
  }
}

/// A Vue, Svelte or MDX file: whatever its script imports, the browser runs it, so the standard module is the client's.
fn component_text(text: &str) -> String {
  let mut out = text.replace(&format!("\"{OLD_STD}\""), &format!("\"{CLIENT}\"")).replace(&format!("'{OLD_STD}'"), &format!("'{CLIENT}'"));
  for (old, new) in [(OLD_TEMPLATE, TEMPLATE), (OLD_AUTHORING, HOST)] {
    out = out.replace(&format!("\"{old}\""), &format!("\"{new}\"")).replace(&format!("'{old}'"), &format!("'{new}'"));
  }
  out = out.replace(&format!("\"{OLD_CLIENT}/"), &format!("\"{CLIENT}/")).replace(&format!("'{OLD_CLIENT}/"), &format!("'{CLIENT}/"));
  out.replace(&format!("\"{OLD_CLIENT}\""), &format!("\"{CLIENT}\"")).replace(&format!("'{OLD_CLIENT}'"), &format!("'{CLIENT}'"))
}

/// Each name a file reads off `local`, as `local.name`, with where it first reads it; `None` when it uses `local` any other way.
fn members_read(parsed: &Parsed, local: &str) -> Option<BTreeMap<String, oxc_span::Span>> {
  struct Reads<'a> {
    local: &'a str,
    names: BTreeMap<String, oxc_span::Span>,
    whole: bool,
  }
  impl<'a> Visit<'a> for Reads<'_> {
    fn visit_static_member_expression(&mut self, m: &js::StaticMemberExpression<'a>) {
      if let Expression::Identifier(id) = &m.object {
        if id.name == self.local {
          self.names.entry(m.property.name.to_string()).or_insert(m.span);
          return;
        }
      }
      walk::walk_static_member_expression(self, m);
    }
    fn visit_identifier_reference(&mut self, id: &js::IdentifierReference<'a>) {
      if id.name == self.local {
        self.whole = true;
      }
    }
    fn visit_binding_identifier(&mut self, id: &js::BindingIdentifier<'a>) {
      if id.name == self.local {
        self.whole = true;
      }
    }
    fn visit_import_declaration(&mut self, _: &js::ImportDeclaration<'a>) {}
  }
  let mut reads = Reads { local, names: BTreeMap::new(), whole: false };
  reads.visit_program(&parsed.program);
  (!reads.whole).then_some(reads.names)
}

/// The path `imported` from the old standard module goes to.
fn std_home(parsed: &Parsed, imported: &str, local: &str, is_type: bool, host: bool) -> String {
  if let Some(home) = type_home(imported) {
    return home.to_owned();
  }
  if homeless(imported, is_type) {
    return OLD_STD.to_owned();
  }
  match imported {
    "Scope" => TERMINAL.to_owned(),
    module if snapfire_fsr_lower::meaning::TERMINAL_STD_MODULES.contains(&module) => TERMINAL.to_owned(),
    "native" => ROOT.to_owned(),
    "localeTag" => CLIENT.to_owned(),
    "t" if !host => CLIENT.to_owned(),
    _ if host => HOST.to_owned(),
    module => {
      match (client_members(module), members_read(parsed, local)) {
        (Some(members), Some(read)) if read.keys().filter(|name| platform_spelling(module, name).is_none()).all(|name| members.contains(&name.as_str())) => CLIENT.to_owned(),
        _ => HOST.to_owned(),
      }
    }
  }
}

/// The path a name imported from the old `@snapfire/fsr` or `@snapfire/fsr-authoring/template` goes to.
fn split_home(source: &str, imported: &str) -> String {
  match (source, imported) {
    (ROOT, "native") => ROOT.to_owned(),
    (ROOT, _) => HOST.to_owned(),
    (OLD_TEMPLATE, "Island") => COMPONENTS.to_owned(),
    _ => TEMPLATE.to_owned(),
  }
}

fn imported_name(named: &js::ImportSpecifier) -> String {
  match &named.imported {
    ModuleExportName::IdentifierName(id) => id.name.to_string(),
    ModuleExportName::IdentifierReference(id) => id.name.to_string(),
    ModuleExportName::StringLiteral(s) => lossy(s.value),
  }
}

fn names_type(import: &js::ImportDeclaration, named: &js::ImportSpecifier) -> bool {
  import.import_kind.is_type() || named.import_kind.is_type()
}

/// What the rewrite of an import from the old standard module cannot carry over, each with its line: a type no module exports now and a member an application writes in the platform's own spelling.
fn left_over(import: &js::ImportDeclaration, parsed: &Parsed, notes: &mut Vec<(usize, String)>) {
  for spec in import.specifiers.iter().flatten() {
    let ImportDeclarationSpecifier::ImportSpecifier(named) = spec else { continue };
    let imported = imported_name(named);
    if homeless(&imported, names_type(import, named)) {
      notes.push((parsed.line(named.span), format!("`{imported}` is exported by no module now, so its import is left as it was")));
      continue;
    }
    for (name, span) in members_read(parsed, named.local.name.as_str()).unwrap_or_default() {
      if let Some(spelling) = platform_spelling(&imported, &name) {
        notes.push((parsed.line(span), format!("`{imported}.{name}` is no member of the standard library now: it is written `{spelling}`")));
      }
    }
  }
}

/// One import's named specifiers grouped by where each goes, every group written as its own import.
fn regroup(import: &js::ImportDeclaration, text: &str, parsed: &Parsed, home: impl Fn(&str, &str, bool) -> String) -> String {
  let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
  for spec in import.specifiers.iter().flatten() {
    let (imported, local, written, is_type) = match spec {
      ImportDeclarationSpecifier::ImportSpecifier(named) => (imported_name(named), named.local.name.to_string(), text[parsed.range(named.span)].to_owned(), names_type(import, named)),
      ImportDeclarationSpecifier::ImportDefaultSpecifier(d) => ("default".to_owned(), d.local.name.to_string(), String::new(), false),
      ImportDeclarationSpecifier::ImportNamespaceSpecifier(ns) => ("*".to_owned(), ns.local.name.to_string(), String::new(), false),
    };
    let target = home(&imported, &local, is_type);
    match spec {
      ImportDeclarationSpecifier::ImportSpecifier(_) => groups.entry(target).or_default().push(written),
      ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => return format!("import * as {local} from \"{target}\";"),
      ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => return format!("import {local} from \"{target}\";"),
    }
  }
  let keyword = if import.import_kind.is_type() { "import type" } else { "import" };
  groups.into_iter().map(|(target, names)| format!("{keyword} {{ {} }} from \"{target}\";", names.join(", "))).collect::<Vec<_>>().join("\n")
}

fn script(parsed: &Parsed, text: &str, host: bool, notes: &mut Vec<(usize, String)>) -> String {
  let mut edits = Edits::default();
  let mut whole: Vec<std::ops::Range<usize>> = Vec::new();
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    let source = lossy(import.source.value);
    let range = parsed.range(import.span);
    if source == OLD_STD {
      left_over(import, parsed, notes);
    }
    let replaced = match source.as_str() {
      OLD_STD => Some(regroup(import, text, parsed, |imported, local, is_type| std_home(parsed, imported, local, is_type, host))),
      ROOT | OLD_TEMPLATE => Some(regroup(import, text, parsed, |imported, _, _| split_home(&source, imported))),
      _ => None,
    };
    if let Some(replaced) = replaced {
      edits.replace(range.clone(), replaced);
      whole.push(range);
    }
  }
  for spec in specifiers(parsed) {
    if whole.iter().any(|r| r.start <= spec.range.start && spec.range.end <= r.end) {
      continue;
    }
    let target = match spec.value.as_str() {
      OLD_STD => Some(if host { HOST.to_owned() } else { CLIENT.to_owned() }),
      other => renamed(other),
    };
    if let Some(target) = target {
      edits.replace(spec.range, target);
    }
  }
  if edits.is_empty() {
    return text.to_owned();
  }
  edits.apply(text)
}

/// The import map with each old key renamed and without each entry `supplied` maps the same way. The standard module's one entry becomes one per module the browser loads beside `native`'s. Text that is not a JSON object with `imports` is renamed line by line.
fn import_map(text: &str, supplied: &[(String, String)]) -> String {
  let Ok(serde_json::Value::Object(mut map)) = serde_json::from_str::<serde_json::Value>(text) else { return import_map_lines(text) };
  let Some(serde_json::Value::Object(imports)) = map.get("imports") else { return import_map_lines(text) };
  let mut kept = serde_json::Map::new();
  let mut changed = false;
  for (key, value) in imports {
    let entries: Vec<(String, serde_json::Value)> = if key == OLD_STD {
      let dir = value.as_str().and_then(|url| url.strip_suffix("std.js")).unwrap_or_default();
      let mut entries: Vec<(String, serde_json::Value)> = side_modules(Side::Client).iter().map(|(module, _)| (format!("{CLIENT}/{module}"), serde_json::Value::String(format!("{dir}{module}.js")))).collect();
      entries.push((ROOT.to_owned(), serde_json::Value::String(format!("{dir}native.js"))));
      entries
    } else {
      vec![(renamed(key).unwrap_or_else(|| key.clone()), value.clone())]
    };
    for (name, url) in entries {
      if name != *key {
        changed = true;
      }
      if supplied.iter().any(|(specifier, at)| *specifier == name && url.as_str() == Some(at.as_str())) {
        changed = true;
        continue;
      }
      kept.entry(name).or_insert(url);
    }
  }
  if !changed {
    return text.to_owned();
  }
  map.insert("imports".to_owned(), serde_json::Value::Object(kept));
  let mut out = serde_json::to_string_pretty(&serde_json::Value::Object(map)).unwrap_or_else(|_| text.to_owned());
  out.push('\n');
  out
}

/// [`import_map`] for text that does not read as JSON: each old key renamed where it stands.
fn import_map_lines(text: &str) -> String {
  let mut out = String::with_capacity(text.len());
  for line in text.split_inclusive('\n') {
    let trimmed = line.trim_start();
    let indent = &line[..line.len() - trimmed.len()];
    let Some(rest) = trimmed.strip_prefix('"') else {
      out.push_str(line);
      continue;
    };
    let Some((key, after)) = rest.split_once('"') else {
      out.push_str(line);
      continue;
    };
    let comma = trimmed.trim_end().ends_with(',');
    let value = after.split('"').nth(1).unwrap_or_default();
    if key == OLD_STD {
      let dir = value.strip_suffix("std.js").unwrap_or(value);
      let mut entries: Vec<String> = side_modules(Side::Client).iter().map(|(module, _)| format!("{indent}\"{CLIENT}/{module}\": \"{dir}{module}.js\"")).collect();
      entries.push(format!("{indent}\"{ROOT}\": \"{dir}native.js\""));
      out.push_str(&entries.join(",\n"));
      out.push_str(if comma { ",\n" } else { "\n" });
      continue;
    }
    match renamed(key) {
      Some(new) => out.push_str(&line.replacen(&format!("\"{key}\""), &format!("\"{new}\""), 1)),
      None => out.push_str(line),
    }
  }
  out
}
