//! i18next with react-i18next or next-i18next, rewritten onto FSR's catalogs and its `t`. The JSON resource files become `app/locales/<tag>.yaml` in ICU MessageFormat: `{{name}}` is `{name}` and the keys of a plural, `item_one` and `item_other`, fold into one message. `useTranslation` goes and each `t("key")` names its whole key. `<Trans i18nKey>` is `rich`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Argument, BindingPattern, Expression, ImportDeclarationSpecifier, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild, ModuleExportName, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
use snapfire_fsr_core::message::Message;

use crate::catalogs::{is_tag, yaml, Entry, Node};
use crate::edit::Edits;
use crate::items::line_range;
use crate::syntax::{import_specifiers, is_script, jsx_ident, key_name, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

const MODULES: [&str; 2] = ["react-i18next", "next-i18next"];
/// next-translate, whose hook and `<Trans>` are the default exports of modules under it.
const NEXT_TRANSLATE: &str = "next-translate/";
const CLIENT: &str = "@snapfire/fsr/client";
const ADAPTER: &str = "@snapfire/fsr/client/react";
const CATALOGS: &str = "app/locales";

/// The directories an i18next application keeps its resource files under, as `<dir>/<tag>/<namespace>.json` or `<dir>/<tag>.json`.
const RESOURCE_DIRS: [&str; 5] = ["locales", "translations", "i18n", "lang", "messages"];

/// The plural categories i18next writes after a key, `item_one`.
const CATEGORIES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

/// The options of a `t` call that are no argument of the message.
const OPTIONS: [&str; 8] = ["defaultValue", "ns", "context", "lng", "returnObjects", "postProcess", "interpolation", "replace"];

pub(crate) struct I18next;

/// Each resource file with its locale and its namespace, none for a file that is the locale's one namespace.
fn resource_files(tree: &Tree) -> Vec<(String, String, Option<String>)> {
  tree
    .paths()
    .filter_map(|path| {
      let mut parts = path.rsplit('/');
      let stem = parts.next()?.strip_suffix(".json")?;
      let (above, further) = (parts.next()?, parts.next());
      if is_tag(above) && further.is_some_and(|dir| RESOURCE_DIRS.contains(&dir)) {
        return Some((path.to_owned(), above.to_owned(), Some(stem.to_owned())));
      }
      (is_tag(stem) && RESOURCE_DIRS.contains(&above)).then(|| (path.to_owned(), stem.to_owned(), None))
    })
    .collect()
}

/// An i18next message as ICU MessageFormat. `{{name}}` is `{name}`, a brace or an apostrophe ICU would read as syntax is quoted and a numbered tag, `<0>`, takes a name, `<t0>`. Inside a plural's case `{{count}}` is `#`. The second answer says what the text held that has no ICU form.
fn message(text: &str, in_plural: bool) -> (String, Vec<&'static str>) {
  let mut out = String::with_capacity(text.len());
  let mut left = Vec::new();
  let chars: Vec<char> = text.chars().collect();
  let mut at = 0;
  let quotes = |c: char| matches!(c, '{' | '}' | '<' | '>') || (in_plural && c == '#');
  if text.contains("$t(") {
    left.push("it includes another message with `$t(key)`, which ICU has no form for; write that message's text here");
  }
  while at < chars.len() {
    let c = chars[at];
    match c {
      '{' if chars.get(at + 1) == Some(&'{') => {
        let Some(end) = (at + 2..chars.len().saturating_sub(1)).find(|i| chars[*i] == '}' && chars[*i + 1] == '}') else {
          out.push_str("'{{'");
          at += 2;
          continue;
        };
        let inner: String = chars[at + 2..end].iter().collect();
        let inner = inner.trim().trim_start_matches('-').trim();
        let (name, format) = match inner.split_once(',') {
          Some((name, format)) => (name.trim(), Some(format.trim())),
          None => (inner, None),
        };
        match (name, format) {
          ("count", None) if in_plural => out.push('#'),
          (name, None) => out.push_str(&format!("{{{name}}}")),
          (name, Some("number")) => out.push_str(&format!("{{{name}, number}}")),
          (name, Some(_)) => {
            left.push("it formats a value with an i18next format, which was dropped; write the ICU format, `{value, number}` or `{value, date, short}`");
            out.push_str(&format!("{{{name}}}"));
          }
        }
        at = end + 2;
      }
      '{' | '}' => {
        out.push_str(&format!("'{c}'"));
        at += 1;
      }
      '#' if in_plural => {
        out.push_str("'#'");
        at += 1;
      }
      '\'' if chars.get(at + 1).is_some_and(|next| quotes(*next)) => {
        out.push_str("''");
        at += 1;
      }
      '<' => {
        let closing = chars.get(at + 1) == Some(&'/');
        let from = at + 1 + closing as usize;
        let digits = chars[from..].iter().take_while(|c| c.is_ascii_digit()).count();
        match chars.get(from) {
          Some(_) if digits > 0 => {
            let number: String = chars[from..from + digits].iter().collect();
            out.push_str(if closing { "</t" } else { "<t" });
            out.push_str(&number);
            at = from + digits;
          }
          Some(next) if next.is_ascii_alphabetic() => {
            out.push('<');
            at += 1;
          }
          _ => {
            out.push_str("'<'");
            at += 1;
          }
        }
      }
      other => {
        out.push(other);
        at += 1;
      }
    }
  }
  (out, left)
}

/// The key a plural's member belongs to with whether it is an ordinal and its case: `item_other` is `item`, cardinal, `other`. A number after the key, `item_0` as next-translate writes it, is the case for that count alone, `=0`.
fn plural_member(key: &str) -> Option<(&str, bool, String)> {
  let (rest, category) = key.rsplit_once('_')?;
  if !category.is_empty() && category.chars().all(|c| c.is_ascii_digit()) {
    return Some((rest, false, format!("={category}")));
  }
  let category = CATEGORIES.into_iter().find(|known| *known == category)?;
  // i18next reads `_zero` for a count of 0 in every language. ICU's `zero` is a category only some languages have.
  let case = if category == "zero" { "=0".to_owned() } else { category.to_owned() };
  match rest.strip_suffix("_ordinal") {
    Some(base) => Some((base, true, case)),
    None => Some((rest, false, case)),
  }
}

/// One table of a resource file as catalog entries. The keys of a plural fold into one message under the key they share.
fn entries(prefix: &str, object: &serde_json::Map<String, serde_json::Value>, catalog: &str, report: &mut Report) -> Vec<Entry> {
  let text_of = |key: &str| object.get(key).and_then(|value| value.as_str());
  let mut folds: BTreeMap<(String, bool), Vec<(String, &str)>> = BTreeMap::new();
  let mut folded: BTreeSet<&str> = BTreeSet::new();
  for key in object.keys() {
    let Some((base, ordinal, category)) = plural_member(key) else { continue };
    let other = if ordinal { format!("{base}_ordinal_other") } else { format!("{base}_other") };
    let (Some(text), true) = (text_of(key), text_of(&other).is_some()) else { continue };
    folds.entry((base.to_owned(), ordinal)).or_default().push((category, text));
    folded.insert(key);
  }
  for key in object.keys() {
    let Some(base) = key.strip_suffix("_plural") else { continue };
    if let (Some(one), Some(other), false) = (text_of(base), text_of(key), folds.contains_key(&(base.to_owned(), false))) {
      folds.insert((base.to_owned(), false), vec![("one".to_owned(), one), ("other".to_owned(), other)]);
      folded.extend([key.as_str(), base]);
    }
  }
  let mut out = Vec::new();
  let held = |key: &str, text: String, left: Vec<&'static str>, out: &mut Vec<Entry>, report: &mut Report| {
    let full = if prefix.is_empty() { key.to_owned() } else { format!("{prefix}.{key}") };
    for why in left {
      report.note(catalog, 0, format!("`{full}`: {why}"));
    }
    if let Err(fault) = Message::parse(&text) {
      report.note(catalog, 0, format!("`{full}` is not a message FSR reads: {fault}. It was written as it stood, so `fsr build` stops on it until it is rewritten"));
    }
    out.push(Entry { key: key.to_owned(), comments: Vec::new(), node: Node::Message(text) });
  };
  for (key, value) in object {
    if folded.contains(key.as_str()) {
      continue;
    }
    let full = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
    match value {
      serde_json::Value::Object(inner) => out.push(Entry { key: key.clone(), comments: Vec::new(), node: Node::Table(entries(&full, inner, catalog, report)) }),
      serde_json::Value::String(text) => {
        let (text, left) = message(text, false);
        held(key, text, left, &mut out, report);
      }
      serde_json::Value::Number(number) => out.push(Entry { key: key.clone(), comments: Vec::new(), node: Node::Message(number.to_string()) }),
      serde_json::Value::Bool(flag) => out.push(Entry { key: key.clone(), comments: Vec::new(), node: Node::Message(flag.to_string()) }),
      serde_json::Value::Array(_) | serde_json::Value::Null => report.note(catalog, 0, format!("`{full}` is a list or null, which a catalog does not hold, so it was left out; give each item a key of its own")),
    }
  }
  for ((base, ordinal), mut cases) in folds {
    cases.sort_by_key(|(case, _)| match case.strip_prefix('=') {
      Some(count) => (0, count.parse::<usize>().unwrap_or(0)),
      None => (1, CATEGORIES.iter().position(|known| known == case).unwrap_or(CATEGORIES.len())),
    });
    let mut left = Vec::new();
    let mut text = format!("{{count, {}, ", if ordinal { "selectordinal" } else { "plural" });
    for (category, case) in cases {
      let (case, more) = message(case, true);
      left.extend(more);
      text.push_str(&format!("{category} {{{case}}} "));
    }
    text.pop();
    text.push('}');
    left.dedup();
    held(&base, text, left, &mut out, report);
  }
  out
}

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

/// Writes every resource file into its locale's catalog, a namespace's file under the namespace's name. Answers whether the files were kept by namespace.
fn catalogs(tree: &mut Tree, report: &mut Report) -> bool {
  let files = resource_files(tree);
  let namespaced = files.iter().any(|(_, _, namespace)| namespace.is_some());
  let mut merged: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
  for (path, tag, namespace) in files {
    let Some(serde_json::Value::Object(root)) = tree.text(&path).and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok()) else {
      report.note(&path, 0, "not read as a resource file: it is not a JSON object of messages");
      continue;
    };
    let catalog = format!("{CATALOGS}/{tag}.yaml");
    let held = match &namespace {
      Some(namespace) => vec![Entry { key: namespace.clone(), comments: Vec::new(), node: Node::Table(entries(namespace, &root, &catalog, report)) }],
      None => entries("", &root, &catalog, report),
    };
    merge(merged.entry(tag).or_default(), held);
    tree.remove(&path);
  }
  for (tag, entries) in merged {
    tree.insert(format!("{CATALOGS}/{tag}.yaml"), yaml(&entries).into_bytes());
  }
  namespaced
}

/// The namespace `t("key")` reads when nothing names one: what `defaultNS` says in a script of the application, `common` under next-i18next, else i18next's `translation`.
fn default_namespace(tree: &Tree, scripts: &[String]) -> String {
  let mut next = false;
  for path in scripts {
    let Some(text) = tree.text(path) else { continue };
    next |= text.contains("next-i18next");
    if let Some(at) = text.find("defaultNS") {
      let after = &text[at + "defaultNS".len()..];
      let quoted = after.trim_start().strip_prefix(':').map(str::trim_start).and_then(|rest| {
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        rest[1..].split_once(quote).map(|(name, _)| name)
      });
      if let Some(name) = quoted {
        return name.to_owned();
      }
    }
  }
  if next { "common".to_owned() } else { "translation".to_owned() }
}

/// A translator a declaration binds: `const { t } = useTranslation("cart")`.
struct Bound {
  name: String,
  /// The namespace its keys are under. `Err` holds why it could not be read.
  namespace: Result<Option<String>, &'static str>,
  /// `keyPrefix`, which every key of the translator starts with.
  prefix: Option<String>,
  /// The other names the declaration binds, `i18n` and `ready`.
  beside: Vec<String>,
  /// The name next-translate's hook binds to the locale, `lang`.
  locale: Option<String>,
  declaration: Span,
  scope: Span,
}

/// A `<Trans>` element with what it names.
struct Placed {
  element: Span,
  as_child: bool,
  key: Option<String>,
  namespace: Option<String>,
  /// The source of `values`, `count` and each tag with its element and whether the element has children of its own.
  values: Option<Span>,
  count: Option<Span>,
  tags: Result<Vec<(String, Span, bool)>, &'static str>,
}

struct Found<'i> {
  /// Whether the hook is next-translate's, which also hands over the locale as `lang`.
  translate: bool,
  hook: Option<&'i str>,
  trans: Option<&'i str>,
  scopes: Vec<Span>,
  bound: Vec<Bound>,
  /// Each call of a name: the name, its callee and the call.
  calls: Vec<(String, Span, Span, Option<String>, Option<Span>, Option<Vec<(String, Span)>>)>,
  placed: Vec<Placed>,
  children: Vec<Span>,
  taken: Vec<Span>,
  references: Vec<(String, Span)>,
}

fn literal(argument: Option<&Argument>) -> Option<String> {
  match argument? {
    Argument::StringLiteral(text) => Some(lossy(text.value)),
    Argument::TemplateLiteral(template) if template.expressions.is_empty() => template.quasis.first().and_then(|quasi| quasi.value.cooked).map(lossy),
    _ => None,
  }
}

fn attribute<'e, 'a>(element: &'e js::JSXElement<'a>, name: &str) -> Option<&'e js::JSXAttribute<'a>> {
  element.opening_element.attributes.iter().find_map(|item| match item {
    JSXAttributeItem::Attribute(attribute) if matches!(&attribute.name, JSXAttributeName::Identifier(id) if id.name == name) => Some(&**attribute),
    _ => None,
  })
}

fn attribute_text(attribute: &js::JSXAttribute) -> Option<String> {
  match attribute.value.as_ref()? {
    JSXAttributeValue::StringLiteral(text) => Some(lossy(text.value)),
    JSXAttributeValue::ExpressionContainer(container) => match container.expression.as_expression()? {
      Expression::StringLiteral(text) => Some(lossy(text.value)),
      _ => None,
    },
    _ => None,
  }
}

fn attribute_expression<'e, 'a>(attribute: &'e js::JSXAttribute<'a>) -> Option<&'e Expression<'a>> {
  match attribute.value.as_ref()? {
    JSXAttributeValue::ExpressionContainer(container) => container.expression.as_expression(),
    _ => None,
  }
}

impl<'i> Found<'i> {
  fn scoped(&mut self, span: Span, visit: impl FnOnce(&mut Self)) {
    self.scopes.push(span);
    visit(self);
    self.scopes.pop();
  }

  fn placed(&mut self, element: &js::JSXElement, as_child: bool) {
    let key = attribute(element, "i18nKey").and_then(attribute_text);
    let tags = match attribute(element, "components").map(attribute_expression) {
      None => Ok(Vec::new()),
      Some(Some(Expression::ObjectExpression(object))) => object
        .properties
        .iter()
        .map(|property| match property {
          js::ObjectPropertyKind::ObjectProperty(property) => match (key_name(&property.key), &property.value) {
            (Some(name), Expression::JSXElement(tag)) => Some((name.to_owned(), tag.span, !tag.children.is_empty())),
            _ => None,
          },
          _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("its `components` are not elements written out under names"),
      Some(Some(Expression::ArrayExpression(list))) => list
        .elements
        .iter()
        .enumerate()
        .map(|(at, item)| match item.as_expression() {
          Some(Expression::JSXElement(tag)) => Some((format!("t{at}"), tag.span, !tag.children.is_empty())),
          _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("its `components` are not a list of elements written out"),
      Some(_) => Err("its `components` are not written out"),
    };
    self.placed.push(Placed {
      element: element.span,
      as_child,
      key,
      namespace: attribute(element, "ns").and_then(attribute_text),
      values: attribute(element, "values").and_then(attribute_expression).map(GetSpan::span),
      count: attribute(element, "count").and_then(attribute_expression).map(GetSpan::span),
      tags,
    });
  }
}

impl<'a, 'i> Visit<'a> for Found<'i> {
  fn visit_function_body(&mut self, body: &js::FunctionBody<'a>) {
    self.scoped(body.span, |this| walk::walk_function_body(this, body));
  }

  fn visit_variable_declaration(&mut self, declaration: &js::VariableDeclaration<'a>) {
    if let [declarator] = declaration.declarations.as_slice() {
      if let Some(Expression::CallExpression(call)) = &declarator.init {
        if let (Expression::Identifier(callee), Some(hook)) = (&call.callee, self.hook) {
          if callee.name == hook {
            let mut names: Vec<(Option<&str>, String)> = Vec::new();
            match &declarator.id {
              BindingPattern::ObjectPattern(pattern) => {
                for property in &pattern.properties {
                  if let (Some(key), BindingPattern::BindingIdentifier(bound)) = (key_name(&property.key), &property.value) {
                    names.push((Some(key), bound.name.to_string()));
                  }
                }
              }
              BindingPattern::ArrayPattern(pattern) => {
                for (at, element) in pattern.elements.iter().enumerate() {
                  if let Some(BindingPattern::BindingIdentifier(bound)) = element.as_binding_pattern() {
                    names.push((Some(["t", "i18n", "ready"].get(at).copied().unwrap_or("more")), bound.name.to_string()));
                  }
                }
              }
              _ => {}
            }
            let locale = names.iter().find(|(key, _)| self.translate && *key == Some("lang")).map(|(_, name)| name.clone());
            let translator = names.iter().find(|(key, _)| *key == Some("t")).map(|(_, name)| name.clone());
            if let Some(name) = translator.or_else(|| locale.is_some().then(String::new)) {
              let namespace = match call.arguments.first() {
                None => Ok(None),
                Some(Argument::StringLiteral(text)) => Ok(Some(lossy(text.value))),
                Some(Argument::ArrayExpression(list)) => match list.elements.first().and_then(|first| first.as_expression()) {
                  Some(Expression::StringLiteral(text)) => Ok(Some(lossy(text.value))),
                  _ => Err("its namespaces are not strings written out"),
                },
                Some(Argument::Identifier(id)) if id.name == "undefined" => Ok(None),
                Some(_) => Err("its namespace is not a string written out"),
              };
              let prefix = match call.arguments.get(1) {
                Some(Argument::ObjectExpression(options)) => options.properties.iter().find_map(|property| match crate::syntax::key_value(property) {
                  Some(("keyPrefix", Expression::StringLiteral(text))) => Some(lossy(text.value)),
                  _ => None,
                }),
                _ => None,
              };
              let scope = self.scopes.last().copied().unwrap_or(Span::new(0, u32::MAX));
              let beside = names.iter().filter(|(key, name)| *key != Some("t") && Some(name) != locale.as_ref()).map(|(_, name)| name.clone()).collect();
              self.bound.push(Bound { name, namespace, prefix, beside, locale, declaration: declaration.span, scope });
              self.taken.push(callee.span);
            }
          }
        }
      }
    }
    walk::walk_variable_declaration(self, declaration);
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let Expression::Identifier(callee) = &call.callee {
      let options = match call.arguments.get(1) {
        Some(Argument::ObjectExpression(object)) => object
          .properties
          .iter()
          .map(|property| match property {
            js::ObjectPropertyKind::ObjectProperty(property) => key_name(&property.key).map(|key| (key.to_owned(), property.span)),
            _ => None,
          })
          .collect::<Option<Vec<_>>>(),
        _ => None,
      };
      self.calls.push((callee.name.to_string(), callee.span, call.span, literal(call.arguments.first()), call.arguments.get(1).map(GetSpan::span), options));
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_jsx_child(&mut self, child: &JSXChild<'a>) {
    if let (JSXChild::Element(element), Some(trans)) = (child, self.trans) {
      if jsx_ident(&element.opening_element.name).is_some_and(|(name, _)| name == trans) {
        self.children.push(element.span);
        self.placed(element, true);
      }
    }
    walk::walk_jsx_child(self, child);
  }

  fn visit_jsx_element(&mut self, element: &js::JSXElement<'a>) {
    if let Some(trans) = self.trans {
      if jsx_ident(&element.opening_element.name).is_some_and(|(name, _)| name == trans) && !self.children.contains(&element.span) {
        self.placed(element, false);
      }
    }
    walk::walk_jsx_element(self, element);
  }

  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    self.references.push((identifier.name.to_string(), identifier.span));
  }
}

/// `key` as FSR names it: under its namespace when the resources were kept by namespace, with the translator's prefix. `cart:title` names its own namespace.
fn whole_key(key: &str, namespace: Option<&str>, prefix: Option<&str>, default: &str, namespaced: bool) -> String {
  let (named, key) = match key.split_once(':') {
    Some((named, key)) => (Some(named), key),
    None => (None, key),
  };
  let mut parts: Vec<&str> = Vec::new();
  if namespaced {
    parts.push(named.or(namespace).unwrap_or(default));
  }
  parts.extend(prefix);
  parts.push(key);
  format!("\"{}\"", parts.join(".").replace('\\', "\\\\").replace('"', "\\\""))
}

fn rewritten(path: &str, text: &str, parsed: &Parsed, default: &str, namespaced: bool, report: &mut Report) -> Option<String> {
  let mut imports: Vec<(Range<usize>, String, Vec<(String, String, String)>)> = Vec::new();
  for item in parsed.body() {
    let Statement::ImportDeclaration(import) = item else { continue };
    let module = lossy(import.source.value);
    let default_of = module.strip_prefix(NEXT_TRANSLATE);
    if !(MODULES.contains(&module.as_str()) || default_of.is_some()) || import.import_kind.is_type() {
      continue;
    }
    let mut named = Vec::new();
    for specifier in import_specifiers(import) {
      match (specifier, default_of) {
        (ImportDeclarationSpecifier::ImportSpecifier(specifier), _) => {
          let imported = match &specifier.imported {
            ModuleExportName::IdentifierName(i) => i.name.to_string(),
            ModuleExportName::IdentifierReference(i) => i.name.to_string(),
            ModuleExportName::StringLiteral(s) => lossy(s.value),
          };
          named.push((imported, specifier.local.name.to_string(), text[parsed.range(specifier.span)].to_owned()));
        }
        (ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier), Some(export)) => named.push((export.to_owned(), specifier.local.name.to_string(), specifier.local.name.to_string())),
        _ => {}
      }
    }
    imports.push((line_range(text, parsed.range(import.span)), module, named));
  }
  if imports.is_empty() {
    return None;
  }
  let translate = imports.iter().any(|(_, module, _)| module.starts_with(NEXT_TRANSLATE));
  let library = if translate { "next-translate" } else { "i18next" };
  let local_of = |export: &str| imports.iter().flat_map(|(_, _, named)| named).find(|(imported, _, _)| imported == export).map(|(_, local, _)| local.clone());
  let (hook, trans) = (local_of("useTranslation"), local_of("Trans"));
  let mut found = Found { translate, hook: hook.as_deref(), trans: trans.as_deref(), scopes: Vec::new(), bound: Vec::new(), calls: Vec::new(), placed: Vec::new(), children: Vec::new(), taken: Vec::new(), references: Vec::new() };
  found.visit_program(&parsed.program);

  let owner = |name: Option<&str>, at: Span| found.bound.iter().enumerate().filter(|(_, bound)| name.is_none_or(|name| bound.name == name) && bound.scope.start <= at.start && at.end <= bound.scope.end).min_by_key(|(_, bound)| bound.scope.end - bound.scope.start).map(|(index, _)| index);
  let mut edits = Edits::default();
  let mut obstacles: Vec<(Span, String)> = Vec::new();
  let mut taken = found.taken.clone();
  let (mut needs_t, mut needs_rich) = (false, false);
  let mut handled: Vec<(Range<usize>, String)> = Vec::new();
  for bound in found.bound.iter().filter(|bound| !bound.name.is_empty()) {
    if let Err(why) = &bound.namespace {
      obstacles.push((bound.declaration, format!("`{}` is a translator and {why}", bound.name)));
    }
  }
  for (name, callee, call, key, second, options) in &found.calls {
    let Some(index) = owner(Some(name), *callee) else { continue };
    if name.is_empty() {
      continue;
    }
    taken.push(*callee);
    let bound = &found.bound[index];
    let Some(key) = key else {
      obstacles.push((*call, format!("`{name}` is called with a key that is not a string written out, which FSR's `t` cannot be checked against the catalog for")));
      continue;
    };
    let mut namespace = bound.namespace.clone().ok().flatten();
    let mut args: Vec<&str> = Vec::new();
    match (second, options) {
      (None, _) => {}
      (Some(_), Some(options)) => {
        for (option, span) in options {
          match option.as_str() {
            "defaultValue" => {}
            "ns" => match text[parsed.range(*span)].split_once(':').map(|(_, value)| value.trim().trim_matches(['"', '\''])) {
              Some(named) if !named.is_empty() && named.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) => namespace = Some(named.to_owned()),
              _ => obstacles.push((*span, format!("`{name}` is given an `ns` that is not a string written out"))),
            },
            other if OPTIONS.contains(&other) => obstacles.push((*span, format!("`{name}` is given `{other}`, which FSR's `t` has no counterpart for{}", if other == "context" { "; write the message as a `select` on a value the call passes" } else { "" }))),
            _ => args.push(&text[parsed.range(*span)]),
          }
        }
      }
      (Some(second), None) => {
        let written = &text[parsed.range(*second)];
        // A string in second place is the text i18next shows when the key is missing. The catalog holds the key.
        if !written.starts_with(['"', '\'', '`']) {
          obstacles.push((*second, format!("the options `{name}` is handed are not an object written out, so its arguments cannot be told from its options")));
        }
      }
    }
    let key = whole_key(key, namespace.as_deref(), bound.prefix.as_deref(), default, namespaced);
    needs_t = true;
    handled.push((parsed.range(*call), if args.is_empty() { format!("t({key})") } else { format!("t({key}, {{ {} }})", args.join(", ")) }));
  }
  for placed in &found.placed {
    let Some(key) = &placed.key else {
      obstacles.push((placed.element, "a `<Trans>` with no `i18nKey` names its message by its children, which FSR's catalogs do not; give it the key of its message".to_owned()));
      continue;
    };
    let tags = match &placed.tags {
      Ok(tags) => tags,
      Err(why) => {
        obstacles.push((placed.element, format!("a `<Trans>` and {why}")));
        continue;
      }
    };
    let bound = owner(None, placed.element).map(|index| &found.bound[index]);
    let namespace = placed.namespace.clone().or_else(|| bound.and_then(|bound| bound.namespace.clone().ok().flatten()));
    let key = whole_key(key, namespace.as_deref(), bound.and_then(|bound| bound.prefix.as_deref()), default, namespaced);
    let args = match (placed.values, placed.count) {
      (Some(values), Some(count)) => format!("{{ ...{}, count: {} }}", &text[parsed.range(values)], &text[parsed.range(count)]),
      (Some(values), None) => text[parsed.range(values)].to_owned(),
      (None, Some(count)) => format!("{{ count: {} }}", &text[parsed.range(count)]),
      (None, None) => "null".to_owned(),
    };
    let functions: Vec<String> = tags
      .iter()
      .map(|(name, element, own)| {
        let written = text[parsed.range(*element)].trim_end();
        let open = written.strip_suffix("/>").map(str::trim_end).unwrap_or_else(|| written.split_once('>').map_or(written, |(open, _)| open));
        let tag = open.trim_start_matches('<').split(|c: char| c.is_whitespace()).next().unwrap_or_default();
        // An element with children of its own keeps them where the message's tag wraps nothing.
        match own {
          true => format!("{name}: (children) => (children.length > 0 ? {open}>{{children}}</{tag}> : {written})"),
          false => format!("{name}: (children) => {open}>{{children}}</{tag}>"),
        }
      })
      .collect();
    let call = format!("rich({key}, {args}, {{ {} }})", functions.join(", "));
    needs_rich = true;
    handled.push((parsed.range(placed.element), if placed.as_child { format!("{{{call}}}") } else { call }));
  }
  for (name, at) in &found.references {
    if taken.contains(at) {
      continue;
    }
    if !name.is_empty() && owner(Some(name), *at).is_some() {
      obstacles.push((*at, format!("`{name}` is a translator handed on as a value, which FSR's `t` replaces only where it is called")));
    }
    if let Some(bound) = found.bound.iter().find(|bound| bound.beside.contains(name) && bound.scope.start <= at.start && at.end <= bound.scope.end) {
      obstacles.push((*at, format!("`{name}` comes from `useTranslation` beside `{}`; the locale is `useLocale()` from `@snapfire/fsr/client/react` and a change of language is a link to the page under the other locale", bound.name)));
    }
  }

  let moved = obstacles.is_empty();
  for (span, why) in &obstacles {
    report.note(path, parsed.line(*span), format!("{why}, so this file's translations were left for you"));
  }
  let mut needs_locale = false;
  if moved {
    for bound in &found.bound {
      let line = line_range(text, parsed.range(bound.declaration));
      let with = match &bound.locale {
        Some(local) => {
          needs_locale = true;
          let indent: String = text[line.clone()].chars().take_while(|c| c.is_whitespace() && *c != '\n').collect();
          format!("{indent}const {local} = useLocale();\n")
        }
        None => String::new(),
      };
      edits.replace(line, with);
    }
    for (range, with) in handled {
      edits.replace(range, with);
    }
  }
  let mut kept: Vec<String> = Vec::new();
  for (_, _, named) in &imports {
    for (imported, _, written) in named {
      match imported.as_str() {
        "useTranslation" | "Trans" if moved => {}
        "useTranslation" | "Trans" => kept.push(written.clone()),
        other => {
          report.note(path, 0, format!("`{other}` from {library} has no counterpart this pass writes, so it was left for you. FSR reads its catalogs itself and needs no provider and no `init`"));
          kept.push(written.clone());
        }
      }
    }
  }
  for (at, (range, module, named)) in imports.iter().enumerate() {
    let mine: Vec<&str> = named.iter().map(|(_, _, written)| written.as_str()).filter(|written| kept.iter().any(|held| held == written)).collect();
    let mut lines = String::new();
    match (mine.as_slice(), module.starts_with(NEXT_TRANSLATE)) {
      ([], _) => {}
      ([local], true) => lines.push_str(&format!("import {local} from \"{module}\";\n")),
      _ => lines.push_str(&format!("import {{ {} }} from \"{module}\";\n", mine.join(", "))),
    }
    if at == 0 && moved {
      let client: Vec<&str> = [(needs_t, "t"), (needs_rich, "rich")].iter().filter(|(needed, _)| *needed).map(|(_, name)| *name).collect();
      if !client.is_empty() {
        lines.push_str(&format!("import {{ {} }} from \"{CLIENT}\";\n", client.join(", ")));
      }
      if needs_locale {
        lines.push_str(&format!("import {{ useLocale }} from \"{ADAPTER}\";\n"));
      }
    }
    edits.replace(range.clone(), lines);
  }
  let out = edits.apply(text);
  (out != text).then_some(out)
}

impl Pass for I18next {
  fn name(&self) -> &'static str {
    "i18next"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let scripts: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    let uses = |text: &str| text.contains("i18next") || text.contains(NEXT_TRANSLATE);
    if !scripts.iter().any(|path| tree.text(path).is_some_and(uses)) {
      return;
    }
    // next-translate's settings, which the layout carries over for this pass to read.
    let settings: Vec<String> = tree.paths().filter(|path| *path == "app/src/i18n.json").map(str::to_owned).collect();
    let default = default_namespace(tree, &scripts.iter().chain(&settings).cloned().collect::<Vec<_>>());
    let namespaced = catalogs(tree, report);
    for path in scripts {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !uses(&text) {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      if text.contains(".init(") && (text.contains("initReactI18next") || text.contains("i18next")) && parsed.body().iter().any(|item| matches!(item, Statement::ImportDeclaration(import) if lossy(import.source.value) == "i18next")) {
        report.note(&path, 0, "it sets i18next up. FSR reads `app/locales/<tag>.yaml` itself and takes its locales from `[locales]` in the configuration, so the file and each import of it can go");
      }
      if let Some(moved) = rewritten(&path, &text, &parsed, &default, namespaced, report) {
        tree.insert(path, moved);
      }
    }
    let fallback = settings
      .iter()
      .find_map(|path| crate::catalogs::setting(tree.text(path)?, "defaultLocale"))
      .or_else(|| tree.paths().filter(|p| is_script(p)).find_map(|path| crate::catalogs::setting(tree.text(path)?, "fallbackLng").or_else(|| crate::catalogs::setting(tree.text(path)?, "defaultLocale"))))
      .map(str::to_owned);
    for path in settings {
      tree.remove(&path);
    }
    crate::message_imports::emptied(tree, &RESOURCE_DIRS, report);
    crate::catalogs::declare(tree, report, fallback.as_deref());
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
    I18next.run(&mut tree, &mut report);
    (tree, report)
  }

  const CART: &str = "import { useTranslation } from \"react-i18next\";\n\nexport default function Cart({ count, name }) {\n  const { t } = useTranslation(\"cart\");\n  return (\n    <main>\n      <h1>{t(\"title\")}</h1>\n      <p>{t(\"items\", { count })}</p>\n      <p>{t(\"common:hello\", { name, defaultValue: \"Hello\" })}</p>\n    </main>\n  );\n}\n";

  #[test]
  fn resource_files_become_icu_catalogs_with_each_plural_folded() {
    let cart = r#"{ "title": "Your cart", "items_one": "{{count}} item", "items_other": "{{count}} items", "place_ordinal_one": "{{count}}st", "place_ordinal_other": "{{count}}th", "empty_zero": "nothing", "empty_other": "{{count}} left", "note": "it's {{- name}}'s {braces} a < b" }"#;
    let (tree, report) = run(&[
      ("app/routes/page.tsx", CART),
      ("app/public/locales/en/cart.json", cart),
      ("app/public/locales/en/common.json", r#"{ "hello": "Hello {{name}}", "nested": { "bye": "Bye" } }"#),
      ("app/public/locales/de/common.json", r#"{ "hello": "Hallo {{name}}" }"#),
    ]);
    assert_eq!(
      tree.text("app/locales/en.yaml").unwrap(),
      "cart:\n  title: \"Your cart\"\n  note: \"it's {name}'s '{'braces'}' a '<' b\"\n  empty: \"{count, plural, =0 {nothing} other {# left}}\"\n  items: \"{count, plural, one {# item} other {# items}}\"\n  place: \"{count, selectordinal, one {#st} other {#th}}\"\n\ncommon:\n  hello: \"Hello {name}\"\n  nested:\n    bye: \"Bye\"\n"
    );
    assert!(tree.contains("app/locales/de.yaml") && !tree.contains("app/public/locales/en/cart.json"));
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  #[test]
  fn the_hook_goes_and_each_call_names_its_whole_key() {
    let (tree, report) = run(&[("app/routes/page.tsx", CART), ("app/public/locales/en/cart.json", "{}"), ("app/public/locales/en/common.json", "{}")]);
    assert_eq!(
      tree.text("app/routes/page.tsx").unwrap(),
      "import { t } from \"@snapfire/fsr/client\";\n\nexport default function Cart({ count, name }) {\n  return (\n    <main>\n      <h1>{t(\"cart.title\")}</h1>\n      <p>{t(\"cart.items\", { count })}</p>\n      <p>{t(\"common.hello\", { name })}</p>\n    </main>\n  );\n}\n"
    );
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  #[test]
  fn a_trans_with_a_key_is_rich_with_a_function_for_each_tag() {
    let page = "import { Trans, useTranslation } from \"next-i18next\";\n\nexport default function Note({ count }) {\n  const { t } = useTranslation();\n  return (\n    <p title={t(\"title\")}>\n      <Trans i18nKey=\"note\" count={count} components={{ bold: <strong className=\"b\" />, link: <a href=\"/terms\" /> }} />\n    </p>\n  );\n}\n";
    let (tree, report) = run(&[("app/routes/page.tsx", page), ("app/public/locales/en/common.json", r#"{ "note": "<bold>{{count}}</bold> left, <link>terms</link>", "old": "<0>first</0> and <1>second</1>" }"#)]);
    assert_eq!(
      tree.text("app/routes/page.tsx").unwrap(),
      "import { t, rich } from \"@snapfire/fsr/client\";\n\nexport default function Note({ count }) {\n  return (\n    <p title={t(\"common.title\")}>\n      {rich(\"common.note\", { count: count }, { bold: (children) => <strong className=\"b\">{children}</strong>, link: (children) => <a href=\"/terms\">{children}</a> })}\n    </p>\n  );\n}\n"
    );
    let catalog = tree.text("app/locales/en.yaml").unwrap().to_owned();
    assert!(catalog.contains("old: \"<t0>first</t0> and <t1>second</t1>\""), "a numbered tag takes a name: {catalog}");
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  #[test]
  fn what_the_pass_cannot_follow_leaves_the_file_with_a_note() {
    let page = "import { useTranslation, withTranslation } from \"react-i18next\";\n\nexport default function Page({ which }) {\n  const { t, i18n } = useTranslation();\n  return <p lang={i18n.language}>{t(which)}{t(\"hi\", { context: \"male\" })}</p>;\n}\n";
    let setup = "import i18n from \"i18next\";\nimport { initReactI18next } from \"react-i18next\";\n\ni18n.use(initReactI18next).init({ defaultNS: \"main\" });\n";
    let (tree, report) = run(&[("app/routes/page.tsx", page), ("app/src/i18n.ts", setup), ("app/locales/en/main.json", r#"{ "hi": "$t(greeting), {{when, datetime}}" }"#)]);
    assert_eq!(tree.text("app/routes/page.tsx").unwrap(), page);
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    for expected in [
      "app/routes/page.tsx:5: `t` is called with a key that is not a string written out",
      "app/routes/page.tsx:5: `t` is given `context`",
      "app/routes/page.tsx:5: `i18n` comes from `useTranslation` beside `t`",
      "app/routes/page.tsx: `withTranslation` from i18next has no counterpart",
      "app/src/i18n.ts: it sets i18next up",
      "app/locales/en.yaml: `main.hi`: it includes another message with `$t(key)`",
      "app/locales/en.yaml: `main.hi`: it formats a value with an i18next format",
    ] {
      assert!(notes.iter().any(|note| note.starts_with(expected)), "no note starting `{expected}` among {notes:#?}");
    }
  }
  #[test]
  fn next_translate_moves_as_i18next_does_and_its_lang_is_the_adapters_locale() {
    let page = "import Trans from \"next-translate/Trans\";\nimport useTranslation from \"next-translate/useTranslation\";\n\nexport default function Home({ count }) {\n  const { t, lang } = useTranslation(\"home\");\n  return (\n    <main lang={lang}>\n      <Trans i18nKey=\"home:title\" components={[<h1 className=\"title\" />, <a href=\"https://nextjs.org\">Next.js!</a>]} />\n      <p>{t(\"cart\", { count })} {t(\"common:powered\")}</p>\n    </main>\n  );\n}\n";
    let (tree, report) = run(&[
      ("app/routes/[lang]/page.js", page),
      ("app/src/locales/en/home.json", r#"{ "title": "<0>Welcome to <1></1></0>", "cart_0": "No items", "cart_one": "{{count}} item", "cart_other": "{{count}} items" }"#),
      ("app/src/locales/en/common.json", r#"{ "powered": "Powered by" }"#),
      ("app/src/locales/ca/home.json", r#"{ "title": "<0>Benvingut a <1></1></0>", "cart_0": "Cap article", "cart_one": "{{count}} article", "cart_other": "{{count}} articles" }"#),
      ("app/src/locales/ca/common.json", r#"{ "powered": "Fet amb" }"#),
      ("app/src/i18n.json", r#"{ "locales": ["en", "ca"], "defaultLocale": "ca", "pages": { "*": ["common"] } }"#),
    ]);
    assert_eq!(
      tree.text("app/routes/[lang]/page.js").unwrap(),
      "import { t, rich } from \"@snapfire/fsr/client\";\nimport { useLocale } from \"@snapfire/fsr/client/react\";\n\nexport default function Home({ count }) {\n  const lang = useLocale();\n  return (\n    <main lang={lang}>\n      {rich(\"home.title\", null, { t0: (children) => <h1 className=\"title\">{children}</h1>, t1: (children) => (children.length > 0 ? <a href=\"https://nextjs.org\">{children}</a> : <a href=\"https://nextjs.org\">Next.js!</a>) })}\n      <p>{t(\"home.cart\", { count })} {t(\"common.powered\")}</p>\n    </main>\n  );\n}\n"
    );
    let english = tree.text("app/locales/en.yaml").unwrap();
    assert!(english.contains("  title: \"<t0>Welcome to <t1></t1></t0>\"\n") && english.contains("=0 {No items} one {") && english.contains("  powered: \"Powered by\"\n"), "{english}");
    assert!(!tree.contains("app/src/i18n.json"));
    assert_eq!(report.config, ["[locales]\nsupported = [\"ca\", \"en\"]\ndefault = \"ca\"\n"]);
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(notes[0].starts_with("app/routes/[lang]: `[lang]` held the locale in the path."), "{notes:#?}");
  }

}
