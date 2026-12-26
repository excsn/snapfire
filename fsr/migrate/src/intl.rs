//! next-intl, rewritten onto FSR's catalogs and its `t` and `rich`. The JSON message files become `app/locales/<tag>.yaml`. `const t = useTranslations("Cart")` goes and each `t("title")` becomes `t("Cart.title")`. `t.rich` becomes `rich`, with the functions among its values handed over as what each tag becomes.

use std::collections::BTreeMap;
use std::ops::Range;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Argument, BindingPattern, Expression, ImportDeclarationSpecifier, ModuleExportName, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
use snapfire_fsr_core::message::Message;

use crate::catalogs::{yaml, Entry, Node};
use crate::edit::Edits;
use crate::items::line_range;
use crate::syntax::{import_specifiers, is_script, jsx_ident, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

const MODULES: [&str; 2] = ["next-intl", "next-intl/server"];
const CLIENT: &str = "@snapfire/fsr/client";
const REACT_ADAPTER: &str = "@snapfire/fsr/client/react";
const CATALOGS: &str = "app/locales";

/// The directories a next-intl application keeps its message files under.
const MESSAGE_DIRS: [&str; 5] = ["messages", "locales", "translations", "lang", "i18n"];

/// What each export of next-intl that answers a translator is called with.
const TRANSLATORS: [&str; 2] = ["useTranslations", "getTranslations"];

/// The provider elements, which FSR needs none of: a page reads its messages from the document.
const PROVIDERS: [&str; 2] = ["NextIntlClientProvider", "NextIntlProvider"];

/// What next-intl's `createNavigation` hands back, moved onto Next's own exports, which the passes for `next/link` and `next/navigation` then move onto FSR's. next-intl's `Link` wrote the request's language into each address and FSR's `Link` writes an address as it stands, so each link is given the language in its `href`. The module that called `createNavigation` goes once nothing imports from it.
pub(crate) struct Navigation;

/// The functions of next-intl that make the navigation exports.
const MAKERS: [&str; 3] = ["createNavigation", "createSharedPathnamesNavigation", "createLocalizedPathnamesNavigation"];

/// Each export of a navigation module this pass moves, with Next's module and export that it wraps.
const WRAPPED: [(&str, &str, &str); 5] = [("Link", "next/link", "default"), ("usePathname", "next/navigation", "usePathname"), ("useRouter", "next/navigation", "useRouter"), ("redirect", "next/navigation", "redirect"), ("permanentRedirect", "next/navigation", "permanentRedirect")];

impl Pass for Navigation {
  fn name(&self) -> &'static str {
    "next-intl-navigation"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let scripts: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    let unmatched = routing(tree, &scripts, report);
    // Each navigation module with what it exports: the name it exports under and the name next-intl made.
    let mut modules: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for path in &scripts {
      let Some(text) = tree.text(path) else { continue };
      if !text.contains("next-intl/navigation") {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, path, text) else { continue };
      let exported = made(&parsed);
      if !exported.is_empty() {
        modules.insert(path.clone(), exported);
      }
    }
    if modules.is_empty() {
      return;
    }
    let mut kept: Vec<String> = Vec::new();
    for path in &scripts {
      let Some(text) = tree.text(path).map(str::to_owned) else { continue };
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, path, &text) else { continue };
      let (moved, left) = importer(tree, path, &text, &parsed, &modules, report);
      kept.extend(left);
      if let Some(moved) = moved {
        tree.insert(path.clone(), moved);
      }
    }
    for module in modules.keys().filter(|module| !kept.contains(module)) {
      tree.remove(module);
      report.removed(module.clone(), "it made next-intl's navigation, which the files that imported it now take from FSR");
    }
    // The middleware next-intl makes picks the request's locale, which FSR's host does from `[locales]`.
    for path in &scripts {
      if tree.text(path).is_some_and(|text| text.contains("next-intl/middleware") && text.contains("export default createMiddleware(")) {
        tree.remove(path);
        report.removed(path.clone(), "it was next-intl's middleware, which picked the request's locale; FSR's host reads it from the path, the cookie and the header as `[locales]` says");
      }
    }
    // The routing those were made from goes once nothing is left to import it.
    let imported = crate::unused::imports(tree);
    for path in &scripts {
      let unread = !imported.iter().any(|(from, reads)| from != path && reads.contains(path));
      if unread && tree.text(path).is_some_and(|text| text.contains("next-intl/routing") && text.contains("defineRouting(")) {
        tree.remove(path);
        let left: Vec<String> = unmatched.iter().filter(|(file, _)| file == path).map(|(_, name)| format!("`{name}`")).collect();
        let beside = if left.is_empty() { String::new() } else { format!(". Its {} had no counterpart there and went with it: a locale is a path prefix, the default locale is served without one and a path is the same in every language", left.join(", ")) };
        report.removed(path.clone(), format!("it held next-intl's routing, which is `[locales]` in the configuration now{beside}"));
      }
    }
  }
}

/// `[locales]` from what `defineRouting` was given. A setting FSR has no counterpart for is noted and answered with the file that held it.
fn routing(tree: &Tree, scripts: &[String], report: &mut Report) -> Vec<(String, String)> {
  struct Defined<'r, 'p, 'a> {
    path: &'r str,
    parsed: &'p Parsed<'a>,
    report: &'r mut Report,
    unmatched: Vec<(String, String)>,
  }
  impl<'a> Visit<'a> for Defined<'_, '_, 'a> {
    fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
      let named = matches!(&call.callee, Expression::Identifier(callee) if callee.name == "defineRouting");
      let Some(Argument::ObjectExpression(options)) = call.arguments.first().filter(|_| named) else { return walk::walk_call_expression(self, call) };
      let (mut supported, mut default) = (Vec::new(), None);
      for property in &options.properties {
        match crate::syntax::key_value(property) {
          Some(("locales", Expression::ArrayExpression(list))) => supported = list.elements.iter().filter_map(|element| match element { js::ArrayExpressionElement::StringLiteral(tag) => Some(lossy(tag.value)), _ => None }).collect(),
          Some(("defaultLocale", Expression::StringLiteral(tag))) => default = Some(lossy(tag.value)),
          Some((name @ ("pathnames" | "localePrefix" | "domains" | "localeDetection" | "localeCookie" | "alternateLinks"), _)) => {
            let line = self.parsed.line(property.span());
            self.report.note(self.path, line, format!("`{name}` of next-intl's routing has no counterpart in `[locales]`, so it was left out: a locale is a path prefix, the default locale is served without one and a path is the same in every language"));
            self.unmatched.push((self.path.to_owned(), name.to_owned()));
          }
          _ => {}
        }
      }
      if !supported.is_empty() {
        let tags: Vec<String> = supported.iter().map(|tag| format!("\"{tag}\"")).collect();
        let default = default.map(|tag| format!("default = \"{tag}\"\n")).unwrap_or_default();
        self.report.config.push(format!("[locales]\nsupported = [{}]\n{default}", tags.join(", ")));
      }
    }
  }
  let mut unmatched = Vec::new();
  for path in scripts {
    let Some(text) = tree.text(path) else { continue };
    if !text.contains("defineRouting") {
      continue;
    }
    let allocator = Allocator::default();
    let Ok(parsed) = parse(&allocator, path, text) else { continue };
    let mut defined = Defined { path, parsed: &parsed, report, unmatched: Vec::new() };
    defined.visit_program(&parsed.program);
    unmatched.append(&mut defined.unmatched);
  }
  unmatched
}

/// What a module exports of a navigation maker's answer: `export const { Link, usePathname: usePath } = createNavigation(routing)` is `Link` as `Link` and `usePath` as `usePathname`.
fn made(parsed: &Parsed) -> Vec<(String, String)> {
  let mut out = Vec::new();
  for item in parsed.body() {
    let Statement::ExportDeclaration(export) = item else { continue };
    let js::Declaration::VariableDeclaration(declaration) = &export.declaration else { continue };
    for declarator in &declaration.declarations {
      let (BindingPattern::ObjectPattern(pattern), Some(Expression::CallExpression(call))) = (&declarator.id, &declarator.init) else { continue };
      if !matches!(&call.callee, Expression::Identifier(callee) if MAKERS.contains(&callee.name.as_str())) {
        continue;
      }
      for property in &pattern.properties {
        let (js::PropertyKey::StaticIdentifier(key), BindingPattern::BindingIdentifier(local)) = (&property.key, &property.value) else { continue };
        out.push((local.name.to_string(), key.name.to_string()));
      }
    }
  }
  out
}

/// A `Link` element of a navigation module: where it stands and the attributes that decide its address.
struct Linked {
  /// The body of the function the element is written in, none at the top of the module or in a function written as one expression.
  body: Option<Span>,
  href: Option<(Span, Href)>,
  /// The `locale` attribute: the whole attribute and its value as written, in quotes when it is a string.
  locale: Option<(Span, String)>,
  element: Span,
}

enum Href {
  /// A path written out, without its quotes.
  Text(String),
  /// An expression, as written.
  Expression(String),
}

struct Links<'t, 'p, 'a> {
  text: &'t str,
  parsed: &'p Parsed<'a>,
  names: &'t [String],
  bodies: Vec<Option<Span>>,
  found: Vec<Linked>,
}

impl<'a> Visit<'a> for Links<'_, '_, 'a> {
  fn visit_function(&mut self, function: &js::Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
    self.bodies.push(function.body.as_ref().map(|body| body.span));
    walk::walk_function(self, function, flags);
    self.bodies.pop();
  }

  fn visit_arrow_function_expression(&mut self, arrow: &js::ArrowFunctionExpression<'a>) {
    self.bodies.push(match &arrow.body {
      js::ArrowFunctionBody::FunctionBody(body) => Some(body.span),
      _ => None,
    });
    walk::walk_arrow_function_expression(self, arrow);
    self.bodies.pop();
  }

  fn visit_jsx_element(&mut self, element: &js::JSXElement<'a>) {
    if let Some((name, _)) = jsx_ident(&element.opening_element.name) {
      if self.names.iter().any(|local| local == name) {
        let mut linked = Linked { body: self.bodies.last().copied().flatten(), href: None, locale: None, element: element.opening_element.span };
        for attribute in &element.opening_element.attributes {
          let js::JSXAttributeItem::Attribute(attribute) = attribute else { continue };
          let js::JSXAttributeName::Identifier(name) = &attribute.name else { continue };
          let written = |span: Span| self.text[self.parsed.range(span)].to_owned();
          match (name.name.as_str(), &attribute.value) {
            ("href", Some(js::JSXAttributeValue::StringLiteral(path))) => linked.href = Some((path.span, Href::Text(lossy(path.value)))),
            ("href", Some(js::JSXAttributeValue::ExpressionContainer(held))) => linked.href = Some((held.span, Href::Expression(written(held.expression.span())))),
            ("locale", Some(js::JSXAttributeValue::StringLiteral(tag))) => linked.locale = Some((attribute.span, format!("\"{}\"", lossy(tag.value)))),
            ("locale", Some(js::JSXAttributeValue::ExpressionContainer(held))) => linked.locale = Some((attribute.span, written(held.expression.span()))),
            _ => {}
          }
        }
        self.found.push(linked);
      }
    }
    walk::walk_jsx_element(self, element);
  }
}

/// `text` with each import from a navigation module sent to Next's own module and each of its links given the language. The second answer names each navigation module the file still imports from.
fn importer(tree: &Tree, path: &str, text: &str, parsed: &Parsed, modules: &BTreeMap<String, Vec<(String, String)>>, report: &mut Report) -> (Option<String>, Vec<String>) {
  let mut edits = Edits::default();
  let mut kept: Vec<String> = Vec::new();
  let mut links: Vec<String> = Vec::new();
  // Each import of a navigation module: its lines and what replaces them.
  let mut imports: Vec<(Range<usize>, String)> = Vec::new();
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    let source = lossy(import.source.value);
    let Some(module) = crate::unused::resolve(tree, path, &source).filter(|module| modules.contains_key(module)) else { continue };
    let exported = &modules[&module];
    let mut lines = String::new();
    let mut hooks: Vec<String> = Vec::new();
    let mut left: Vec<String> = Vec::new();
    for specifier in import_specifiers(import) {
      let ImportDeclarationSpecifier::ImportSpecifier(named) = specifier else {
        left.push(text[parsed.range(specifier.span())].to_owned());
        continue;
      };
      let imported = match &named.imported {
        ModuleExportName::IdentifierName(i) => i.name.to_string(),
        ModuleExportName::IdentifierReference(i) => i.name.to_string(),
        ModuleExportName::StringLiteral(s) => lossy(s.value),
      };
      let local = named.local.name.to_string();
      let wrapped = exported.iter().find(|(name, _)| *name == imported).and_then(|(_, made)| WRAPPED.iter().find(|(name, _, _)| name == made));
      match wrapped {
        Some((_, next, "default")) => {
          lines.push_str(&format!("import {local} from \"{next}\";\n"));
          links.push(local);
        }
        Some((_, _, export)) => hooks.push(if local == *export { local } else { format!("{export} as {local}") }),
        None => {
          report.note(path, parsed.line(named.span), format!("`{imported}` of next-intl's navigation has no counterpart in FSR, so it was left for you"));
          left.push(text[parsed.range(named.span)].to_owned());
        }
      }
    }
    if !hooks.is_empty() {
      lines.push_str(&format!("import {{ {} }} from \"next/navigation\";\n", hooks.join(", ")));
    }
    if !left.is_empty() {
      lines.push_str(&format!("import {{ {} }} from \"{source}\";\n", left.join(", ")));
      kept.push(module);
    }
    imports.push((line_range(text, parsed.range(import.span)), lines));
  }
  if imports.is_empty() {
    return (None, kept);
  }
  let mut found = Links { text, parsed, names: &links, bodies: Vec::new(), found: Vec::new() };
  found.visit_program(&parsed.program);
  let mut reads: Vec<Span> = Vec::new();
  for linked in &found.found {
    let Some((at, href)) = &linked.href else { continue };
    let line = parsed.line(linked.element);
    let object = matches!(href, Href::Expression(written) if written.trim_start().starts_with('{'));
    if object {
      report.note(path, line, "this link's `href` is an object, which FSR's `Link` does not take, so its language was not written in; write the path with the language before it");
      continue;
    }
    // A link to a language written out names it. Any other link takes the language of the request, which the function it is written in reads once.
    let prefix = match &linked.locale {
      Some((_, tag)) if tag.starts_with('"') => Ok(tag.trim_matches('"').to_owned()),
      Some((_, tag)) => Err(tag.clone()),
      None => Err("locale".to_owned()),
    };
    let reads_request = linked.locale.is_none();
    if reads_request && linked.body.is_none() {
      report.note(path, line, "this link is not inside a function with a body, where `useLocale()` could be read, so its language was not written in; write the path with the language before it");
      continue;
    }
    let with = match (&prefix, href) {
      (Ok(tag), Href::Text(to)) => format!("\"/{tag}{}\"", if to == "/" { "" } else { to.as_str() }),
      (Ok(tag), Href::Expression(to)) => format!("{{`/{tag}${{{to}}}`}}"),
      (Err(read), Href::Text(to)) => format!("{{`/${{{read}}}{}`}}", if to == "/" { "" } else { to.as_str() }),
      (Err(read), Href::Expression(to)) => format!("{{`/${{{read}}}${{{to}}}`}}"),
    };
    edits.replace(parsed.range(*at), with);
    if let Some((attribute, _)) = &linked.locale {
      let range = parsed.range(*attribute);
      let before = text[..range.start].trim_end_matches([' ', '\t']).len();
      edits.replace(before..range.end, "");
    }
    if let (true, Some(body)) = (reads_request, linked.body) {
      if !reads.contains(&body) {
        reads.push(body);
      }
    }
  }
  let mut imports_locale = false;
  for body in reads {
    let range = parsed.range(body);
    let held = &text[range.clone()];
    let header = &text[text[..range.start].rfind('\n').map_or(0, |at| at + 1)..range.start];
    if held.contains("const locale") || held.contains("let locale") || header.contains("locale") {
      continue;
    }
    // The line after the brace that opens the body, indented as the body's first line is.
    let first = range.start + 1 + held[1..].len() - held[1..].trim_start_matches([' ', '\t', '\r']).trim_start_matches('\n').len();
    let indent: String = text[first..].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    edits.replace(first..first, format!("{indent}const locale = useLocale();\n"));
    imports_locale = true;
  }
  if imports_locale && !text.contains("useLocale") {
    imports[0].1.push_str(&format!("import {{ useLocale }} from \"{REACT_ADAPTER}\";\n"));
  }
  for (range, lines) in imports {
    edits.replace(range, lines);
  }
  (Some(edits.apply(text)), kept)
}

pub(crate) struct NextIntl;

impl Pass for NextIntl {
  fn name(&self) -> &'static str {
    "next-intl"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let scripts: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    if !scripts.iter().any(|path| tree.text(path).is_some_and(|text| text.contains("next-intl"))) {
      return;
    }
    catalogs(tree, report);
    for path in &scripts {
      let Some(text) = tree.text(path).map(str::to_owned) else { continue };
      if !text.contains("messages") {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, path, &text) else { continue };
      let mut handed = Handed { text: &text, parsed: &parsed, found: Vec::new() };
      handed.visit_program(&parsed.program);
      if handed.found.is_empty() {
        continue;
      }
      let mut edits = Edits::default();
      for range in handed.found {
        edits.replace(range, "");
      }
      tree.insert(path.clone(), edits.apply(&text));
    }
    for path in scripts {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains("next-intl") {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      if let Some(moved) = rewritten(&path, &text, &parsed, report) {
        tree.insert(path, moved);
      }
    }
  }
}

/// Whether `stem` is a locale tag as a message file is named: `en`, `pt-BR`, `zh_Hans_CN`.
fn is_tag(stem: &str) -> bool {
  let mut parts = stem.split(['-', '_']);
  let language = parts.next().unwrap_or_default();
  (2..=3).contains(&language.len()) && language.chars().all(|c| c.is_ascii_lowercase()) && parts.all(|part| (2..=8).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Each JSON message file of `tree` with the locale it is named for: `<tag>.json` under a directory of [`MESSAGE_DIRS`] at any depth.
fn message_files(tree: &Tree) -> Vec<(String, String)> {
  tree
    .paths()
    .filter_map(|path| {
      let stem = path.rsplit('/').next()?.strip_suffix(".json")?;
      let under = path.split('/').rev().skip(1).any(|dir| MESSAGE_DIRS.contains(&dir));
      (is_tag(stem) && under).then(|| (path.to_owned(), stem.to_owned()))
    })
    .collect()
}

/// Every message file merged into one catalog per locale, written as `app/locales/<tag>.yaml`. The JSON files are taken out. A message FSR's reader refuses is written as it was and noted with its key.
fn catalogs(tree: &mut Tree, report: &mut Report) {
  let mut merged: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
  for (path, tag) in message_files(tree) {
    let Some(root) = tree.text(&path).and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok()) else {
      report.note(&path, 0, "not read as a message file: it is not JSON");
      continue;
    };
    let serde_json::Value::Object(root) = root else {
      report.note(&path, 0, "not read as a message file: it is not an object of messages");
      continue;
    };
    let catalog = format!("{CATALOGS}/{tag}.yaml");
    let entries = entries("", &root, &catalog, report);
    merge(merged.entry(tag).or_default(), entries);
    tree.remove(&path);
  }
  for (tag, entries) in merged {
    tree.insert(format!("{CATALOGS}/{tag}.yaml"), yaml(&entries).into_bytes());
  }
}

fn entries(prefix: &str, object: &serde_json::Map<String, serde_json::Value>, catalog: &str, report: &mut Report) -> Vec<Entry> {
  let mut out = Vec::new();
  for (key, value) in object {
    let full = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
    let node = match value {
      serde_json::Value::Object(inner) => Node::Table(entries(&full, inner, catalog, report)),
      serde_json::Value::String(text) => {
        if let Err(fault) = Message::parse(text) {
          report.note(catalog, 0, format!("`{full}` is not a message FSR reads: {fault}. It was written as it stood, so `fsr build` stops on it until it is rewritten"));
        }
        Node::Message(text.clone())
      }
      serde_json::Value::Number(number) => Node::Message(number.to_string()),
      serde_json::Value::Bool(flag) => Node::Message(flag.to_string()),
      serde_json::Value::Array(_) | serde_json::Value::Null => {
        report.note(catalog, 0, format!("`{full}` is a list or null, which a catalog does not hold, so it was left out; give each item a key of its own"));
        continue;
      }
    };
    out.push(Entry { key: key.clone(), comments: Vec::new(), node });
  }
  out
}

/// `more` laid into `into`: a namespace both hold is merged and a message both hold takes the later one.
fn merge(into: &mut Vec<Entry>, more: Vec<Entry>) {
  for entry in more {
    match into.iter_mut().find(|held| held.key == entry.key) {
      Some(held) => match (&mut held.node, entry.node) {
        (Node::Table(held), Node::Table(more)) => merge(held, more),
        (held, node) => *held = node,
      },
      None => into.push(entry),
    }
  }
}

/// Each `messages` property that loads message files, with its comma and its lines: what a loader handed the page for next-intl's provider. A page reads its messages from the document, so the property goes.
struct Handed<'t, 'p, 'a> {
  text: &'t str,
  parsed: &'p Parsed<'a>,
  found: Vec<Range<usize>>,
}

impl<'a> Visit<'a> for Handed<'_, '_, 'a> {
  fn visit_object_property(&mut self, property: &js::ObjectProperty<'a>) {
    let named = matches!(&property.key, js::PropertyKey::StaticIdentifier(name) if name.name == "messages");
    let range = self.parsed.range(property.span);
    let value = &self.text[self.parsed.range(property.value.span())];
    let loads = (value.contains("require(") || value.contains("import(")) && MESSAGE_DIRS.iter().any(|dir| value.contains(&format!("{dir}/")));
    if !(named && loads) {
      return walk::walk_object_property(self, property);
    }
    let after = &self.text[range.end..];
    let spaces = after.len() - after.trim_start_matches([' ', '\t']).len();
    let end = if after[spaces..].starts_with(',') { range.end + spaces + 1 } else { range.end };
    self.found.push(line_range(self.text, range.start..end));
  }
}

/// A name bound to a translator: `const t = useTranslations("Cart")`.
struct Bound {
  name: String,
  /// The namespace its keys are under, none for the whole catalog. `Err` holds why it could not be read.
  namespace: Result<Option<String>, &'static str>,
  declaration: Span,
  /// The function body or the program the name is declared in.
  scope: Span,
}

/// A use of a bound translator.
enum Use {
  /// `t("key", values?)`.
  Call { call: Span, key: Option<String>, values: Option<Values> },
  /// `t.rich("key", values)` and the other members.
  Member { call: Span, member: String, key: Option<String>, values: Option<Values> },
}

/// The values a call hands a message: each property of the object literal with whether it is a function, none when it is not an object literal with plain properties.
struct Values {
  span: Span,
  properties: Option<Vec<(Span, bool)>>,
}

struct Found<'i> {
  /// The local name of each translator import.
  translators: &'i [String],
  scopes: Vec<Span>,
  bound: Vec<Bound>,
  uses: Vec<(String, Span, Use)>,
  /// Each identifier already accounted for as a callee, a member's object or a declaration.
  taken: Vec<Span>,
  references: Vec<(String, Span)>,
}

fn values_of(argument: Option<&Argument>) -> Option<Values> {
  let argument = argument?;
  let properties = match argument {
    Argument::ObjectExpression(object) => object
      .properties
      .iter()
      .map(|property| match property {
        js::ObjectPropertyKind::ObjectProperty(property) if matches!(property.key, js::PropertyKey::StaticIdentifier(_) | js::PropertyKey::StringLiteral(_)) => Some((property.span, matches!(property.value, Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)))),
        _ => None,
      })
      .collect::<Option<Vec<_>>>(),
    _ => None,
  };
  Some(Values { span: argument.span(), properties })
}

fn literal(argument: Option<&Argument>) -> Option<String> {
  match argument? {
    Argument::StringLiteral(text) => Some(lossy(text.value)),
    _ => None,
  }
}

impl<'i> Found<'i> {
  /// The namespace a translator call names: none, a string or an object with a `namespace` string.
  fn namespace(call: &js::CallExpression) -> Result<Option<String>, &'static str> {
    match call.arguments.first() {
      None => Ok(None),
      Some(Argument::StringLiteral(text)) => Ok(Some(lossy(text.value))),
      Some(Argument::ObjectExpression(object)) => {
        let mut namespace = None;
        for property in &object.properties {
          match crate::syntax::key_value(property) {
            Some(("namespace", Expression::StringLiteral(text))) => namespace = Some(lossy(text.value)),
            Some(("namespace", _)) => return Err("its namespace is not a string written out"),
            Some(_) => {}
            None => return Err("its options are not plain properties"),
          }
        }
        Ok(namespace)
      }
      Some(_) => Err("its namespace is not a string written out"),
    }
  }

  fn translator<'a, 'e>(&self, e: &'e Expression<'a>) -> Option<&'e js::CallExpression<'a>> {
    let e = match e {
      Expression::AwaitExpression(awaited) => &awaited.argument,
      other => other,
    };
    let Expression::CallExpression(call) = e else { return None };
    let Expression::Identifier(callee) = &call.callee else { return None };
    self.translators.iter().any(|local| local == callee.name.as_str()).then_some(&**call)
  }

  fn scoped(&mut self, span: Span, visit: impl FnOnce(&mut Self)) {
    self.scopes.push(span);
    visit(self);
    self.scopes.pop();
  }
}

impl<'a, 'i> Visit<'a> for Found<'i> {
  fn visit_function_body(&mut self, body: &js::FunctionBody<'a>) {
    self.scoped(body.span, |this| walk::walk_function_body(this, body));
  }

  fn visit_variable_declaration(&mut self, declaration: &js::VariableDeclaration<'a>) {
    if let [declarator] = declaration.declarations.as_slice() {
      if let (BindingPattern::BindingIdentifier(name), Some(init)) = (&declarator.id, &declarator.init) {
        if let Some(call) = self.translator(init) {
          let scope = self.scopes.last().copied().unwrap_or(Span::new(0, u32::MAX));
          self.bound.push(Bound { name: name.name.to_string(), namespace: Self::namespace(call), declaration: declaration.span, scope });
          if let Expression::Identifier(callee) = &call.callee {
            self.taken.push(callee.span);
          }
        }
      }
    }
    walk::walk_variable_declaration(self, declaration);
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    match &call.callee {
      Expression::Identifier(callee) => {
        self.uses.push((callee.name.to_string(), callee.span, Use::Call { call: call.span, key: literal(call.arguments.first()), values: values_of(call.arguments.get(1)) }));
      }
      Expression::StaticMemberExpression(member) => {
        if let Expression::Identifier(object) = &member.object {
          self.uses.push((object.name.to_string(), object.span, Use::Member { call: call.span, member: member.property.name.to_string(), key: literal(call.arguments.first()), values: values_of(call.arguments.get(1)) }));
        }
      }
      _ => {}
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    self.references.push((identifier.name.to_string(), identifier.span));
  }
}

/// The values of a call as `(args, tags)` texts: the plain properties and the functions, each `{ ... }` or none when it holds nothing.
fn split(text: &str, parsed: &Parsed, values: &Values) -> Option<(Option<String>, Option<String>)> {
  let properties = values.properties.as_ref()?;
  let list = |function: bool| -> Option<String> {
    let held: Vec<&str> = properties.iter().filter(|(_, is)| *is == function).map(|(span, _)| &text[parsed.range(*span)]).collect();
    (!held.is_empty()).then(|| format!("{{ {} }}", held.join(", ")))
  };
  Some((list(false), list(true)))
}

fn quoted(namespace: Option<&str>, key: &str) -> String {
  let full = match namespace {
    Some(namespace) => format!("{namespace}.{key}"),
    None => key.to_owned(),
  };
  format!("\"{}\"", full.replace('\\', "\\\\").replace('"', "\\\""))
}

fn rewritten(path: &str, text: &str, parsed: &Parsed, report: &mut Report) -> Option<String> {
  let mut edits = Edits::default();
  // Each import of next-intl: its line, its specifiers as written and the name each is imported as.
  let mut imports: Vec<(Range<usize>, String, Vec<(String, String, String)>)> = Vec::new();
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    let module = lossy(import.source.value);
    if !MODULES.contains(&module.as_str()) || import.import_kind.is_type() {
      continue;
    }
    let mut named = Vec::new();
    for specifier in import_specifiers(import) {
      let ImportDeclarationSpecifier::ImportSpecifier(specifier) = specifier else { continue };
      let imported = match &specifier.imported {
        ModuleExportName::IdentifierName(i) => i.name.to_string(),
        ModuleExportName::IdentifierReference(i) => i.name.to_string(),
        ModuleExportName::StringLiteral(s) => lossy(s.value),
      };
      named.push((imported, specifier.local.name.to_string(), text[parsed.range(specifier.span)].to_owned()));
    }
    imports.push((line_range(text, parsed.range(import.span)), module, named));
  }
  if imports.is_empty() {
    return None;
  }
  let local_of = |export: &str| imports.iter().flat_map(|(_, _, named)| named).find(|(imported, _, _)| imported == export).map(|(_, local, _)| local.clone());
  let translators: Vec<String> = TRANSLATORS.iter().filter_map(|export| local_of(export)).collect();

  let mut found = Found { translators: &translators, scopes: Vec::new(), bound: Vec::new(), uses: Vec::new(), taken: Vec::new(), references: Vec::new() };
  found.visit_program(&parsed.program);

  // The translator a use of `name` at `at` belongs to: the one declared in the smallest scope around it.
  let owner = |name: &str, at: Span| found.bound.iter().enumerate().filter(|(_, bound)| bound.name == name && bound.scope.start <= at.start && at.end <= bound.scope.end).min_by_key(|(_, bound)| bound.scope.end - bound.scope.start).map(|(index, _)| index);
  let mut handled = vec![Vec::<(Range<usize>, String)>::new(); found.bound.len()];
  let mut obstacles: Vec<(Span, String)> = Vec::new();
  let mut taken: Vec<Span> = found.taken.clone();
  let (mut needs_t, mut needs_rich) = (false, false);
  for bound in &found.bound {
    if let Err(why) = &bound.namespace {
      obstacles.push((bound.declaration, format!("`{}` is a translator and {why}", bound.name)));
    }
  }
  for (name, at, used) in &found.uses {
    let Some(index) = owner(name, *at) else { continue };
    taken.push(*at);
    let bound = &found.bound[index];
    let namespace = bound.namespace.clone().ok().flatten();
    let (call, member, key, values) = match used {
      Use::Call { call, key, values } => (*call, None, key, values),
      Use::Member { call, member, key, values } => (*call, Some(member.as_str()), key, values),
    };
    let Some(key) = key else {
      obstacles.push((call, format!("`{name}` is called with a key that is not a string written out, which FSR's `t` cannot be checked against the catalog for; write the whole key, `t(\"{}.<key>\")`", namespace.as_deref().unwrap_or("namespace"))));
      continue;
    };
    let key = quoted(namespace.as_deref(), key);
    let parts = match values {
      Some(values) => match split(text, parsed, values) {
        Some(parts) => Some(parts),
        // Values that are not written out are handed to `t` whole: only `rich` has functions to tell apart.
        None if member.is_none() => Some((Some(text[parsed.range(values.span)].to_owned()), None)),
        None => {
          obstacles.push((values.span, format!("the values `{name}` is handed are not an object written out, so the functions among them cannot be told from the arguments")));
          continue;
        }
      },
      None => None,
    };
    let (args, tags) = parts.unwrap_or((None, None));
    let with = match (member, tags) {
      (None, None) => match args {
        Some(args) => format!("t({key}, {args})"),
        None => format!("t({key})"),
      },
      (None | Some("rich"), tags) => format!("rich({key}, {}, {})", args.as_deref().unwrap_or("null"), tags.as_deref().unwrap_or("{}")),
      (Some(other), _) => {
        obstacles.push((call, format!("`{name}.{other}` has no counterpart in FSR")));
        continue;
      }
    };
    needs_rich |= with.starts_with("rich(");
    needs_t |= with.starts_with("t(");
    handled[index].push((parsed.range(call), with));
  }
  for (name, at) in &found.references {
    if !taken.contains(at) && owner(name, *at).is_some() {
      obstacles.push((*at, format!("`{name}` is a translator handed on as a value, which FSR's `t` replaces only where it is called")));
    }
  }

  let mut kept: Vec<String> = Vec::new();
  let mut adapter: Vec<String> = Vec::new();
  let translators_moved = obstacles.is_empty();
  for (span, why) in &obstacles {
    report.note(path, parsed.line(*span), format!("{why}, so this file's translators were left for you"));
  }
  if translators_moved {
    for (bound, calls) in found.bound.iter().zip(handled) {
      edits.replace(line_range(text, parsed.range(bound.declaration)), "");
      for (range, with) in calls {
        edits.replace(range, with);
      }
    }
  }
  let mut providers: Vec<String> = Vec::new();
  for (_, _, named) in &imports {
    for (imported, local, written) in named {
      match imported.as_str() {
        name if TRANSLATORS.contains(&name) && translators_moved => {}
        "useLocale" => adapter.push(if local == "useLocale" { "useLocale".to_owned() } else { format!("useLocale as {local}") }),
        name if PROVIDERS.contains(&name) => providers.push(local.clone()),
        name if TRANSLATORS.contains(&name) => kept.push(written.clone()),
        other => {
          report.note(path, 0, format!("`{other}` from next-intl has no counterpart this pass writes, so it was left for you"));
          kept.push(written.clone());
        }
      }
    }
  }
  if !providers.is_empty() {
    let mut elements = Providers { names: &providers, found: Vec::new() };
    elements.visit_program(&parsed.program);
    for (opening, closing, attributes) in elements.found {
      edits.replace(parsed.range(opening), "<>");
      if let Some(closing) = closing {
        edits.replace(parsed.range(closing), "</>");
      }
      let dropped: Vec<&str> = attributes.iter().map(String::as_str).filter(|name| !matches!(*name, "messages" | "locale")).collect();
      if !dropped.is_empty() {
        report.note(path, parsed.line(opening), format!("the next-intl provider is gone, since a page reads its messages from the document. Its {} went with it: a message's dates are written in UTC and its formats are the ones ICU names", dropped.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")));
      }
    }
  }

  for (at, (range, module, _)) in imports.iter().enumerate() {
    let mine: Vec<&String> = imports[at].2.iter().map(|(_, _, written)| written).filter(|written| kept.contains(written)).collect();
    let mut lines = String::new();
    if !mine.is_empty() {
      lines.push_str(&format!("import {{ {} }} from \"{module}\";\n", mine.iter().map(|written| written.as_str()).collect::<Vec<_>>().join(", ")));
    }
    if at == 0 {
      let client: Vec<&str> = [(needs_t && translators_moved, "t"), (needs_rich && translators_moved, "rich")].iter().filter(|(needed, _)| *needed).map(|(_, name)| *name).collect();
      if !client.is_empty() {
        lines.push_str(&format!("import {{ {} }} from \"{CLIENT}\";\n", client.join(", ")));
      }
      if !adapter.is_empty() {
        lines.push_str(&format!("import {{ {} }} from \"{REACT_ADAPTER}\";\n", adapter.join(", ")));
      }
    }
    edits.replace(range.clone(), lines);
  }
  let out = edits.apply(text);
  (out != text).then_some(out)
}

/// Each provider element: its opening tag, its closing tag and the names of its attributes.
struct Providers<'n> {
  names: &'n [String],
  found: Vec<(Span, Option<Span>, Vec<String>)>,
}

impl<'a, 'n> Visit<'a> for Providers<'n> {
  fn visit_jsx_element(&mut self, element: &js::JSXElement<'a>) {
    if let Some((name, _)) = jsx_ident(&element.opening_element.name) {
      if self.names.iter().any(|local| local == name) {
        let attributes = element
          .opening_element
          .attributes
          .iter()
          .filter_map(|attribute| match attribute {
            js::JSXAttributeItem::Attribute(attribute) => match &attribute.name {
              js::JSXAttributeName::Identifier(name) => Some(name.name.to_string()),
              _ => None,
            },
            _ => None,
          })
          .collect();
        self.found.push((element.opening_element.span, element.closing_element.as_ref().map(|closing| closing.span), attributes));
      }
    }
    walk::walk_jsx_element(self, element);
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
    NextIntl.run(&mut tree, &mut report);
    (tree, report)
  }

  const PAGE: &str = "import { useTranslations } from \"next-intl\";\n\nexport default function Cart({ count }) {\n  const t = useTranslations(\"Cart\");\n  return (\n    <main>\n      <h1>{t(\"title\")}</h1>\n      <p>{t(\"count\", { count })}</p>\n      <p>{t.rich(\"terms\", { name: \"Ann\", b: (chunks) => <b>{chunks}</b> })}</p>\n    </main>\n  );\n}\n";

  #[test]
  fn a_translator_goes_and_each_call_names_its_whole_key() {
    let (tree, report) = run(&[("app/routes/cart/page.tsx", PAGE)]);
    let moved = tree.text("app/routes/cart/page.tsx").unwrap();
    assert_eq!(moved, "import { t, rich } from \"@snapfire/fsr/client\";\n\nexport default function Cart({ count }) {\n  return (\n    <main>\n      <h1>{t(\"Cart.title\")}</h1>\n      <p>{t(\"Cart.count\", { count })}</p>\n      <p>{rich(\"Cart.terms\", { name: \"Ann\" }, { b: (chunks) => <b>{chunks}</b> })}</p>\n    </main>\n  );\n}\n", "{:?}", report.notes);
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  #[test]
  fn each_translator_keeps_its_own_namespace_and_a_server_one_is_awaited() {
    let source = "import { getTranslations } from \"next-intl/server\";\n\nexport async function Head() {\n  const t = await getTranslations({ locale: \"en\", namespace: \"Meta\" });\n  return <title>{t(\"title\")}</title>;\n}\n\nexport async function Foot() {\n  const t = await getTranslations();\n  return <p>{t(\"Foot.note\")}</p>;\n}\n";
    let (tree, _) = run(&[("app/src/Head.tsx", source)]);
    let moved = tree.text("app/src/Head.tsx").unwrap();
    assert!(moved.contains("<title>{t(\"Meta.title\")}</title>") && moved.contains("<p>{t(\"Foot.note\")}</p>"), "{moved}");
    assert!(!moved.contains("getTranslations") && moved.starts_with("import { t } from \"@snapfire/fsr/client\";\n"), "{moved}");
  }

  #[test]
  fn a_translator_that_cannot_be_followed_leaves_the_file_with_a_note() {
    let source = "import { useTranslations } from \"next-intl\";\n\nexport function Label({ name }) {\n  const t = useTranslations(\"Labels\");\n  return <span>{t(name)}</span>;\n}\n";
    let (tree, report) = run(&[("app/src/Label.tsx", source)]);
    assert_eq!(tree.text("app/src/Label.tsx").unwrap(), source);
    assert!(report.notes.iter().any(|note| note.line == 5 && note.message.contains("a key that is not a string written out")), "{:?}", report.notes);
  }

  #[test]
  fn the_provider_goes_and_use_locale_comes_from_the_adapter() {
    let source = "import { NextIntlClientProvider, useLocale } from \"next-intl\";\n\nexport default function Layout({ children, messages }) {\n  const locale = useLocale();\n  return (\n    <NextIntlClientProvider messages={messages} timeZone=\"Europe/Vienna\">\n      <div lang={locale}>{children}</div>\n    </NextIntlClientProvider>\n  );\n}\n";
    let (tree, report) = run(&[("app/routes/layout.tsx", source)]);
    let moved = tree.text("app/routes/layout.tsx").unwrap();
    assert_eq!(moved, "import { useLocale } from \"@snapfire/fsr/client/react\";\n\nexport default function Layout({ children, messages }) {\n  const locale = useLocale();\n  return (\n    <>\n      <div lang={locale}>{children}</div>\n    </>\n  );\n}\n");
    assert!(report.notes.iter().any(|note| note.message.contains("`timeZone`")), "{:?}", report.notes);
  }

  #[test]
  fn a_loader_stops_handing_the_page_its_messages() {
    let loader = "export async function load({ locale }) {\n  return {\n    messages: {\n      ...require(`../messages/shared/${locale}.json`),\n      ...require(`../messages/index/${locale}.json`),\n    },\n    now: new Date().getTime(),\n  };\n}\n";
    let (tree, _) = run(&[("app/routes/page.tsx", PAGE), ("app/routes/page.loader.ts", loader), ("messages/index/en.json", "{ \"Cart\": { \"title\": \"Cart\" } }")]);
    assert_eq!(tree.text("app/routes/page.loader.ts").unwrap(), "export async function load({ locale }) {\n  return {\n    now: new Date().getTime(),\n  };\n}\n");
  }

  /// REQUESTS 11.142.
  #[test]
  fn what_create_navigation_exports_becomes_fsrs_own_with_the_language_in_each_link() {
    let routing = "import { defineRouting } from \"next-intl/routing\";\n\nexport const routing = defineRouting({ locales: [\"en\", \"de\"], defaultLocale: \"en\", localePrefix: \"always\" });\n";
    let navigation = "import { createNavigation } from \"next-intl/navigation\";\nimport { routing } from \"./routing\";\n\nexport const { Link, redirect, usePathname, useRouter, getPathname } = createNavigation(routing);\n";
    let nav = "\"use client\";\nimport { Link, usePathname } from \"@/i18n/navigation\";\n\nexport default function Nav({ slug }) {\n  const pathname = usePathname();\n  return (\n    <nav>\n      <Link href=\"/about\">About</Link>\n      <Link href={`/posts/${slug}`}>Post</Link>\n      <Link href=\"/\" locale=\"de\">Deutsch</Link>\n      <span>{pathname}</span>\n    </nav>\n  );\n}\n";
    let page = "import Nav from \"@/components/Nav\";\n\nexport default function Page() {\n  return <main><Nav slug=\"a\" /></main>;\n}\n";
    let mut input = Tree::new();
    for (path, text) in [
      ("package.json", r#"{ "dependencies": { "next": "latest", "next-intl": "latest" } }"#),
      ("tsconfig.json", r#"{ "compilerOptions": { "paths": { "@/*": ["./src/*"] } } }"#),
      ("src/i18n/routing.ts", routing),
      ("src/i18n/navigation.ts", navigation),
      ("src/components/Nav.tsx", nav),
      ("src/app/page.tsx", page),
    ] {
      input.insert(path, text);
    }
    let (out, report) = crate::migrate(&input);
    let written: String = out.iter().map(|(path, bytes)| format!("== {path}\n{}\n", String::from_utf8_lossy(bytes))).collect();
    let moved = out.iter().find(|(path, _)| path.ends_with("components/Nav.tsx")).map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned()).unwrap_or_else(|| panic!("{written}"));
    assert!(moved.contains("const locale = useLocale();") && moved.contains("<Link href={`/${locale}/about`}>About</Link>"), "a link carries the request's language: {moved}");
    assert!(moved.contains("<Link href={`/${locale}${`/posts/${slug}`}`}>Post</Link>"), "{moved}");
    assert!(moved.contains("<Link href=\"/de\">Deutsch</Link>"), "a link to another language names it: {moved}");
    assert!(moved.contains("usePath()") && !moved.contains("i18n/navigation") && !moved.contains("next/"), "the hooks and the link are FSR's: {moved}");
    assert!(!out.iter().any(|(path, _)| path.ends_with("i18n/navigation.ts")), "the module that made them goes: {written}");
    assert!(report.config.iter().any(|table| table == "[locales]\nsupported = [\"en\", \"de\"]\ndefault = \"en\"\n"), "{:?}", report.config);
    assert!(report.removed.iter().any(|removed| removed.file.ends_with("i18n/routing.ts") && removed.why.contains("`localePrefix`")), "the routing goes with what it held that FSR has no setting for: {:?}", report.removed);
  }

  #[test]
  fn message_files_merge_into_one_yaml_catalog_per_locale() {
    let (tree, report) = run(&[
      ("app/routes/page.tsx", PAGE),
      ("messages/shared/en.json", "{ \"Navigation\": { \"home\": \"Home\" } }"),
      ("messages/cart/en.json", "{ \"Cart\": { \"count\": \"{count, plural, one {# item} other {# items}}\", \"when\": \"{d, date, ::yyyyMMdd}\" } }"),
      ("messages/cart/de.json", "{ \"Cart\": { \"count\": \"{count, plural, one {# Artikel} other {# Artikel}}\" } }"),
      ("package.json", "{}"),
    ]);
    assert!(!tree.contains("messages/shared/en.json") && !tree.contains("messages/cart/de.json") && tree.contains("package.json"));
    let en = tree.text("app/locales/en.yaml").unwrap();
    assert!(en.contains("Navigation:\n  home: \"Home\"\n") && en.contains("  count: \"{count, plural, one {# item} other {# items}}\"\n"), "{en}");
    assert_eq!(tree.text("app/locales/de.yaml").unwrap(), "Cart:\n  count: \"{count, plural, one {# Artikel} other {# Artikel}}\"\n");
    assert!(report.notes.iter().any(|note| note.file == "app/locales/en.yaml" && note.message.contains("`Cart.when` is not a message FSR reads")), "{:?}", report.notes);
  }
}
