//! react-intl, rewritten onto FSR's catalogs and its `t`. The JSON message files become `app/locales/<tag>.yaml`, one message under each id. `<FormattedMessage>` and `intl.formatMessage` become `t(id, values)`, with a message that carries no id found by its text and its description. A number and a date are formatted by `Intl` under the document's locale and the provider goes.

use std::collections::BTreeMap;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, BindingPattern, Expression, ImportDeclarationSpecifier, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild, JSXElementName, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
use snapfire_fsr_core::message::Message;

use crate::catalogs::{is_tag, yaml, Entry, Node};
use crate::edit::Edits;
use crate::items::{import_text, line_range, local};
use crate::syntax::{argument, export_ident, import_specifiers, is_script, key_value, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

const PACKAGE: &str = "react-intl";
const CLIENT: &str = "@snapfire/fsr/client";
const INTL: &str = "@snapfire/fsr/client/intl";
const CATALOGS: &str = "app/locales";

/// The directories a react-intl application keeps its message files under.
const MESSAGE_DIRS: [&str; 7] = ["lang", "compiled-lang", "locales", "messages", "translations", "i18n", "intl"];

pub(crate) struct ReactIntl;

/// A message as its source writes it: the text and what its description says, which together name it where it carries no id.
type Written = (String, Option<String>);

/// Writes every message file as one catalog per locale, `app/locales/<tag>.yaml`. The answer is the id of each message by its text and description. A file holds `id: "message"` or what the extractor writes, `id: { defaultMessage, description }`. The JSON files are taken out.
fn catalogs(tree: &mut Tree, report: &mut Report) -> BTreeMap<Written, String> {
  let files: Vec<(String, String)> = tree
    .paths()
    .filter_map(|path| {
      let stem = path.rsplit('/').next()?.strip_suffix(".json")?;
      let under = path.split('/').rev().skip(1).any(|dir| MESSAGE_DIRS.contains(&dir));
      (is_tag(stem) && under).then(|| (path.to_owned(), stem.to_owned()))
    })
    .collect();
  let mut ids = BTreeMap::new();
  let mut merged: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
  for (path, tag) in files {
    let Some(serde_json::Value::Object(root)) = tree.text(&path).and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok()) else {
      report.note(&path, 0, "not read as a message file: it is not a JSON object of messages");
      continue;
    };
    let catalog = format!("{CATALOGS}/{tag}.yaml");
    let entries = merged.entry(tag).or_default();
    for (id, value) in &root {
      let (text, description) = match value {
        serde_json::Value::String(text) => (text.clone(), None),
        serde_json::Value::Object(extracted) => match extracted.get("defaultMessage").and_then(|message| message.as_str()) {
          Some(text) => (text.to_owned(), extracted.get("description").and_then(|description| description.as_str()).map(str::to_owned)),
          None => continue,
        },
        _ => {
          report.note(&path, 0, format!("`{id}` is a compiled message, which a catalog does not hold, so it was left out; convert the file the messages were extracted into"));
          continue;
        }
      };
      if let Err(fault) = Message::parse(&text) {
        report.note(&catalog, 0, format!("`{id}` is not a message FSR reads: {fault}. It was written as it stood, so `fsr build` stops on it until it is rewritten"));
      }
      if matches!(value, serde_json::Value::Object(_)) {
        ids.entry((text.clone(), description)).or_insert_with(|| id.clone());
      }
      let dotted = id.split('.').all(|part| !part.is_empty());
      let path: Vec<&str> = if dotted { id.split('.').collect() } else { vec![id.as_str()] };
      place(entries, &path, text);
    }
    tree.remove(&path);
  }
  for (tag, entries) in merged {
    tree.insert(format!("{CATALOGS}/{tag}.yaml"), yaml(&entries).into_bytes());
  }
  ids
}

/// Lays `text` into `entries` under `path`, each step but the last a namespace: `cart.count` is `count` under `cart`, as FSR's catalogs nest a dotted key.
fn place(entries: &mut Vec<Entry>, path: &[&str], text: String) {
  let [first, rest @ ..] = path else { return };
  let at = match entries.iter().position(|held| held.key == *first) {
    Some(at) => at,
    None => {
      entries.push(Entry { key: (*first).to_owned(), comments: Vec::new(), node: Node::Table(Vec::new()) });
      entries.len() - 1
    }
  };
  match (rest.is_empty(), &mut entries[at].node) {
    (true, node) => *node = Node::Message(text),
    (false, Node::Table(inner)) => place(inner, rest, text),
    (false, node) => {
      let mut inner = Vec::new();
      place(&mut inner, rest, text);
      *node = Node::Table(inner);
    }
  }
}

/// The message a descriptor names: its `id` when it writes one, else the id the catalogs hold for its text and description.
fn id_of(id: Option<String>, written: Option<Written>, ids: &BTreeMap<Written, String>) -> Option<String> {
  id.or_else(|| {
    let (text, description) = written?;
    ids.get(&(text.clone(), description)).or_else(|| {
      let mut same = ids.iter().filter(|((held, _), _)| *held == text).map(|(_, id)| id);
      match (same.next(), same.next()) {
        (Some(only), None) => Some(only),
        _ => None,
      }
    }).cloned()
  })
}

fn text_of(expr: &Expression) -> Option<String> {
  match expr {
    Expression::StringLiteral(text) => Some(lossy(text.value)),
    Expression::TemplateLiteral(template) if template.expressions.is_empty() => template.quasis.first().and_then(|quasi| quasi.value.cooked).map(lossy),
    _ => None,
  }
}

fn attribute_text(value: &Option<JSXAttributeValue>) -> Option<String> {
  match value.as_ref()? {
    JSXAttributeValue::StringLiteral(text) => Some(lossy(text.value)),
    JSXAttributeValue::ExpressionContainer(container) => container.expression.as_expression().and_then(text_of),
    _ => None,
  }
}

/// One use of react-intl the pass writes again: where it stands and what replaces it, `None` for one it leaves with why.
struct Use {
  span: Span,
  /// Whether it stands among JSX children, where an expression is written in braces.
  child: bool,
  with: Result<String, String>,
}

struct Uses<'t, 'p, 'a> {
  text: &'t str,
  parsed: &'p Parsed<'a>,
  ids: &'t BTreeMap<Written, String>,
  /// What the module calls each export of react-intl it imports.
  names: &'t [(String, String)],
  /// The names `useIntl()` is held under.
  intl: Vec<String>,
  found: Vec<Use>,
  /// The provider's opening and closing tags.
  providers: Vec<(Span, Option<Span>)>,
  /// Each `const intl = useIntl()` statement.
  hooks: Vec<Span>,
  needs_t: bool,
  needs_locale: bool,
}

impl Uses<'_, '_, '_> {
  fn imported(&self, local: &str) -> Option<&str> {
    self.names.iter().find(|(held, _)| held == local).map(|(_, imported)| imported.as_str())
  }

  fn source(&self, span: Span) -> &str {
    &self.text[self.parsed.range(span)]
  }

  /// `t(id)` or `t(id, values)` for a descriptor.
  fn translated(&mut self, id: Option<String>, written: Option<Written>, values: Option<&str>) -> Result<String, String> {
    let Some(id) = id_of(id, written.clone(), self.ids) else {
      return Err(match written {
        Some((text, _)) => format!("the message {text:?} carries no `id` and no message file holds it, so it was left; give it an id and a line in each catalog under `app/locales/`"),
        None => "a message whose `id` and text are worked out as the program runs, so it was left".to_owned(),
      });
    };
    self.needs_t = true;
    Ok(match values {
      Some(values) => format!("t({id:?}, {values})"),
      None => format!("t({id:?})"),
    })
  }

  fn element(&mut self, element: &js::JSXElement, child: bool) -> bool {
    let JSXElementName::IdentifierReference(name) = &element.opening_element.name else { return false };
    let Some(imported) = self.imported(name.name.as_str()).map(str::to_owned) else { return false };
    let mut attributes: Vec<(&str, &Option<JSXAttributeValue>)> = Vec::new();
    for attribute in &element.opening_element.attributes {
      match attribute {
        JSXAttributeItem::Attribute(attribute) => match &attribute.name {
          JSXAttributeName::Identifier(name) => attributes.push((name.name.as_str(), &attribute.value)),
          JSXAttributeName::NamespacedName(_) => return false,
        },
        JSXAttributeItem::SpreadAttribute(_) => {
          self.found.push(Use { span: element.span, child, with: Err(format!("`<{imported}>` takes a spread, so it was left")) });
          return true;
        }
      }
    }
    let attribute = |name: &str| attributes.iter().find(|(held, _)| *held == name).map(|(_, value)| *value);
    let expression = |value: &Option<JSXAttributeValue>| match value {
      Some(JSXAttributeValue::ExpressionContainer(container)) => container.expression.as_expression().map(|expr| self.text[self.parsed.range(expr.span())].to_owned()),
      Some(JSXAttributeValue::StringLiteral(text)) => Some(self.text[self.parsed.range(text.span)].to_owned()),
      _ => None,
    };
    let with = match imported.as_str() {
      "FormattedMessage" => {
        let id = attribute("id").and_then(attribute_text);
        let written = attribute("defaultMessage").and_then(attribute_text).map(|text| (text, attribute("description").and_then(attribute_text)));
        let values = attribute("values").and_then(expression);
        let functions = attribute("values").is_some_and(|value| matches!(value, Some(JSXAttributeValue::ExpressionContainer(container)) if container.expression.as_expression().is_some_and(holds_function)));
        match (functions, attributes.iter().find(|(name, _)| !matches!(*name, "id" | "defaultMessage" | "description" | "values"))) {
          (true, _) => Err("`<FormattedMessage>` hands its message a function for a tag; write it as `rich(id, values, tags)`, so it was left".to_owned()),
          (_, Some((other, _))) => Err(format!("`<FormattedMessage>` takes `{other}`, which `t` has no place for, so it was left")),
          _ => self.translated(id, written, values.as_deref()),
        }
      }
      "FormattedNumber" | "FormattedDate" | "FormattedTime" => {
        let format = if imported == "FormattedNumber" { "NumberFormat" } else { "DateTimeFormat" };
        match (attribute("value").and_then(expression), attributes.len(), imported.as_str()) {
          (Some(value), 1, "FormattedNumber" | "FormattedDate") => {
            self.needs_locale = true;
            Ok(format!("new Intl.{format}(localeTag()).format({value})"))
          }
          (Some(value), 1, _) => {
            self.needs_locale = true;
            Ok(format!("new Intl.{format}(localeTag(), {{ hour: \"numeric\", minute: \"numeric\" }}).format({value})"))
          }
          _ => Err(format!("`<{imported}>` takes options beside its `value`; write it as `new Intl.{format}(localeTag(), options).format(value)`, so it was left")),
        }
      }
      "IntlProvider" | "RawIntlProvider" => {
        self.providers.push((element.opening_element.span, element.closing_element.as_ref().map(|closing| closing.span)));
        return false;
      }
      other => Err(format!("`<{other}>` has no counterpart the pass writes, so it was left")),
    };
    self.found.push(Use { span: element.span, child, with });
    true
  }
}

fn holds_function(expr: &Expression) -> bool {
  match expr {
    Expression::ObjectExpression(object) => object.properties.iter().any(|property| matches!(key_value(property), Some((_, Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_))))),
    _ => false,
  }
}

impl<'a> Visit<'a> for Uses<'_, '_, 'a> {
  fn visit_jsx_child(&mut self, child: &JSXChild<'a>) {
    if let JSXChild::Element(element) = child {
      if self.element(element, true) {
        return;
      }
    }
    walk::walk_jsx_child(self, child);
  }

  fn visit_jsx_element(&mut self, element: &js::JSXElement<'a>) {
    if !self.element(element, false) {
      walk::walk_jsx_element(self, element);
    }
  }

  fn visit_variable_declaration(&mut self, declaration: &js::VariableDeclaration<'a>) {
    if let [declarator] = declaration.declarations.as_slice() {
      if let (BindingPattern::BindingIdentifier(name), Some(Expression::CallExpression(call))) = (&declarator.id, &declarator.init) {
        if matches!(&call.callee, Expression::Identifier(callee) if self.imported(callee.name.as_str()) == Some("useIntl")) {
          self.intl.push(name.name.to_string());
          self.hooks.push(declaration.span);
          return;
        }
      }
    }
    walk::walk_variable_declaration(self, declaration);
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let Expression::StaticMemberExpression(callee) = &call.callee {
      if matches!(&callee.object, Expression::Identifier(object) if self.intl.iter().any(|name| name == object.name.as_str())) {
        let args: Vec<&Expression> = call.arguments.iter().map(argument).collect();
        let with = match (callee.property.name.as_str(), args.as_slice()) {
          ("formatMessage", [Expression::ObjectExpression(descriptor), rest @ ..]) if rest.len() <= 1 => {
            let field = |name: &str| descriptor.properties.iter().find_map(|property| key_value(property).filter(|(key, _)| *key == name).and_then(|(_, value)| text_of(value)));
            let written = field("defaultMessage").map(|text| (text, field("description")));
            let values = rest.first().map(|values| self.source(values.span()).to_owned());
            match rest.first().is_some_and(|values| holds_function(values)) {
              true => Err("`formatMessage` hands its message a function for a tag; write it as `rich(id, values, tags)`, so it was left".to_owned()),
              false => self.translated(field("id"), written, values.as_deref()),
            }
          }
          ("formatNumber", [value]) => {
            self.needs_locale = true;
            Ok(format!("new Intl.NumberFormat(localeTag()).format({})", self.source(value.span())))
          }
          ("formatNumber", [value, options]) => {
            self.needs_locale = true;
            Ok(format!("new Intl.NumberFormat(localeTag(), {}).format({})", self.source(options.span()), self.source(value.span())))
          }
          ("formatDate", [value]) => {
            self.needs_locale = true;
            Ok(format!("new Intl.DateTimeFormat(localeTag()).format({})", self.source(value.span())))
          }
          ("formatDate", [value, options]) => {
            self.needs_locale = true;
            Ok(format!("new Intl.DateTimeFormat(localeTag(), {}).format({})", self.source(options.span()), self.source(value.span())))
          }
          (other, _) => Err(format!("`intl.{other}` has no counterpart the pass writes, so it was left")),
        };
        self.found.push(Use { span: call.span, child: false, with });
        return;
      }
    }
    walk::walk_call_expression(self, call);
  }

  fn visit_static_member_expression(&mut self, member: &js::StaticMemberExpression<'a>) {
    if member.property.name == "locale" && matches!(&member.object, Expression::Identifier(object) if self.intl.iter().any(|name| name == object.name.as_str())) {
      self.needs_locale = true;
      self.found.push(Use { span: member.span, child: false, with: Ok("localeTag()".to_owned()) });
      return;
    }
    walk::walk_static_member_expression(self, member);
  }
}

/// Each place a name is read, to tell whether an import is still used once the rewrites are made.
struct Reads<'n> {
  names: &'n [String],
  found: Vec<(String, Span)>,
}

impl<'a> Visit<'a> for Reads<'_> {
  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    if self.names.iter().any(|name| name == identifier.name.as_str()) {
      self.found.push((identifier.name.to_string(), identifier.span));
    }
  }
}

/// What each hook call binds, as in `const { locale } = useRouter()`, with every read of a name.
#[derive(Default)]
struct Held {
  /// The names bound, the declaration and the hook's name where it is called.
  declared: Vec<(Vec<String>, Span, String, Span)>,
  read: Vec<(String, Span)>,
}

impl<'a> Visit<'a> for Held {
  fn visit_variable_declaration(&mut self, declaration: &js::VariableDeclaration<'a>) {
    if let [declarator] = declaration.declarations.as_slice() {
      if let Some(Expression::CallExpression(call)) = &declarator.init {
        if let (Expression::Identifier(callee), true) = (&call.callee, call.arguments.is_empty()) {
          let names = match &declarator.id {
            js::BindingPattern::BindingIdentifier(name) => Some(vec![name.name.to_string()]),
            js::BindingPattern::ObjectPattern(pattern) if pattern.rest.is_none() => pattern.properties.iter().map(|property| match &property.value {
              js::BindingPattern::BindingIdentifier(name) => Some(name.name.to_string()),
              _ => None,
            }).collect(),
            _ => None,
          };
          if let (Some(names), true) = (names, callee.name.starts_with("use")) {
            self.declared.push((names, declaration.span, callee.name.to_string(), callee.span));
          }
        }
      }
    }
    walk::walk_variable_declaration(self, declaration);
  }

  fn visit_identifier_reference(&mut self, identifier: &js::IdentifierReference<'a>) {
    self.read.push((identifier.name.to_string(), identifier.span));
  }
}

fn rewritten(path: &str, text: &str, parsed: &Parsed, ids: &BTreeMap<Written, String>, report: &mut Report) -> Option<String> {
  let import = parsed.body().iter().find_map(|item| match item {
    Statement::ImportDeclaration(import) if lossy(import.source.value) == PACKAGE => Some(import),
    _ => None,
  })?;
  let names: Vec<(String, String)> = import_specifiers(import)
    .iter()
    .filter_map(|specifier| match specifier {
      ImportDeclarationSpecifier::ImportSpecifier(named) => export_ident(&named.imported).map(|imported| (local(specifier), imported.to_owned())),
      _ => None,
    })
    .collect();
  let mut uses = Uses { text, parsed, ids, names: &names, intl: Vec::new(), found: Vec::new(), providers: Vec::new(), hooks: Vec::new(), needs_t: false, needs_locale: false };
  uses.visit_program(&parsed.program);
  let Uses { intl, found, providers, hooks, needs_t, needs_locale, .. } = uses;

  let mut edits = Edits::default();
  let mut gone: Vec<Span> = Vec::new();
  for used in &found {
    match &used.with {
      Ok(with) => {
        edits.replace(parsed.range(used.span), if used.child { format!("{{{with}}}") } else { with.clone() });
        gone.push(used.span);
      }
      Err(why) => report.note(path, parsed.line(used.span), why.clone()),
    }
  }
  for (open, close) in &providers {
    edits.replace(parsed.range(*open), "<>");
    gone.push(*open);
    if let Some(close) = close {
      edits.replace(parsed.range(*close), "</>");
      gone.push(*close);
    }
  }

  // What a hook handed over for the provider alone, `const { locale, defaultLocale } = useRouter()`, has no reader left once the provider is a fragment. The hook's import goes with it when nothing else calls the hook.
  let opened: Vec<Span> = providers.iter().map(|(open, _)| *open).collect();
  let mut held = Held::default();
  held.visit_program(&parsed.program);
  for (bound, declaration, hook, called) in &held.declared {
    let reads: Vec<&Span> = held.read.iter().filter(|(name, _)| bound.contains(name)).map(|(_, span)| span).collect();
    if reads.is_empty() || !reads.iter().all(|span| opened.iter().any(|open| open.start <= span.start && span.end <= open.end)) {
      continue;
    }
    edits.replace(line_range(text, parsed.range(*declaration)), "");
    if held.read.iter().any(|(name, span)| name == hook && span != called) {
      continue;
    }
    for item in parsed.body() {
      let Statement::ImportDeclaration(other) = item else { continue };
      if let [only] = import_specifiers(other) {
        if local(only) == *hook {
          edits.replace(line_range(text, parsed.range(other.span)), "");
        }
      }
    }
  }

  // A name of react-intl or a held `intl` that is read only inside what was rewritten has no reader left.
  let locals: Vec<String> = names.iter().map(|(local, _)| local.clone()).chain(intl.iter().cloned()).collect();
  let mut reads = Reads { names: &locals, found: Vec::new() };
  for item in parsed.body() {
    if !matches!(item, Statement::ImportDeclaration(_)) {
      reads.visit_statement(item);
    }
  }
  let inside = |span: &Span, outer: &[Span]| outer.iter().any(|held| held.start <= span.start && span.end <= held.end);
  let still_read = |name: &str, apart: &[Span]| reads.found.iter().any(|(read, span)| read == name && !inside(span, &gone) && !inside(span, apart));
  let mut unheld = Vec::new();
  for (name, hook) in intl.iter().zip(&hooks) {
    if !still_read(name, &[]) {
      edits.replace(line_range(text, parsed.range(*hook)), "");
      unheld.push(*hook);
    }
  }
  let kept: Vec<&ImportDeclarationSpecifier> = import_specifiers(import).iter().filter(|specifier| still_read(&local(specifier), &unheld)).collect();
  let mut line = if kept.is_empty() { String::new() } else { import_text(text, parsed, import, &kept) };
  if needs_t {
    line.push_str(&format!("import {{ t }} from \"{CLIENT}\";\n"));
  }
  if needs_locale {
    line.push_str(&format!("import {{ localeTag }} from \"{INTL}\";\n"));
  }
  edits.replace(line_range(text, parsed.range(import.span)), line);
  Some(edits.apply(text))
}

impl Pass for ReactIntl {
  fn name(&self) -> &'static str {
    "react-intl"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let scripts: Vec<String> = tree.paths().filter(|path| path.starts_with("app/") && is_script(path)).map(str::to_owned).collect();
    if !scripts.iter().any(|path| tree.text(path).is_some_and(|text| text.contains(PACKAGE))) {
      return;
    }
    let ids = catalogs(tree, report);
    for path in scripts {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains(PACKAGE) {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      if let Some(moved) = rewritten(&path, &text, &parsed, &ids, report) {
        tree.insert(path, moved);
      }
    }
    crate::message_imports::emptied(tree, &MESSAGE_DIRS, report);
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
    ReactIntl.run(&mut tree, &mut report);
    (tree, report)
  }

  const EN: &str = "{\n  \"I0B7AG\": { \"defaultMessage\": \"Hello, World!\", \"description\": \"Index Page: Content\" },\n  \"Ml7614\": { \"defaultMessage\": \"Home\", \"description\": \"Nav: Index name\" },\n  \"lyiQWH\": { \"defaultMessage\": \"Home\", \"description\": \"Index Page: document title\" },\n  \"cart.count\": \"{count, plural, one {# item} other {# items}}\"\n}\n";

  #[test]
  fn messages_become_catalogs_and_each_use_reads_its_message_by_id() {
    let page = "import { FormattedMessage, FormattedNumber, IntlProvider, useIntl } from \"react-intl\";\nimport Layout from \"../components/Layout\";\n\nexport default function IndexPage({ count }) {\n  const intl = useIntl();\n  return (\n    <IntlProvider locale=\"en\" messages={{}}>\n      <Layout title={intl.formatMessage({ defaultMessage: \"Home\", description: \"Index Page: document title\" })}>\n        <p>\n          <FormattedMessage defaultMessage=\"Hello, World!\" description=\"Index Page: Content\" />\n        </p>\n        <p><FormattedMessage id=\"cart.count\" values={{ count }} /></p>\n        <p>\n          <FormattedNumber value={1000} />\n        </p>\n      </Layout>\n    </IntlProvider>\n  );\n}\n";
    let (tree, report) = run(&[("app/routes/page.tsx", page), ("app/src/lang/en.json", EN), ("app/src/lang/de.json", "{ \"I0B7AG\": { \"defaultMessage\": \"Hallo, Welt!\" } }\n")]);
    assert!(report.notes.is_empty(), "{:?}", report.notes);
    assert_eq!(tree.text("app/locales/en.yaml").unwrap(), "I0B7AG: \"Hello, World!\"\nMl7614: \"Home\"\nlyiQWH: \"Home\"\n\ncart:\n  count: \"{count, plural, one {# item} other {# items}}\"\n");
    assert_eq!(tree.text("app/locales/de.yaml").unwrap(), "I0B7AG: \"Hallo, Welt!\"\n");
    assert!(!tree.contains("app/src/lang/en.json"));
    assert_eq!(
      tree.text("app/routes/page.tsx").unwrap(),
      "import { t } from \"@snapfire/fsr/client\";\nimport { localeTag } from \"@snapfire/fsr/client/intl\";\nimport Layout from \"../components/Layout\";\n\nexport default function IndexPage({ count }) {\n  return (\n    <>\n      <Layout title={t(\"lyiQWH\")}>\n        <p>\n          {t(\"I0B7AG\")}\n        </p>\n        <p>{t(\"cart.count\", { count })}</p>\n        <p>\n          {new Intl.NumberFormat(localeTag()).format(1000)}\n        </p>\n      </Layout>\n    </>\n  );\n}\n"
    );
  }

  #[test]
  fn what_the_pass_cannot_write_is_left_with_a_note() {
    let page = "import { FormattedMessage, FormattedRelativeTime, useIntl } from \"react-intl\";\n\nexport default function Page() {\n  const intl = useIntl();\n  return (\n    <main>\n      <FormattedMessage defaultMessage=\"Nowhere\" />\n      <FormattedMessage id=\"terms\" values={{ a: (chunks) => <a href=\"/terms\">{chunks}</a> }} />\n      <FormattedRelativeTime value={0} />\n      {intl.formatPlural(2)}\n    </main>\n  );\n}\n";
    let (tree, report) = run(&[("app/routes/page.tsx", page)]);
    assert_eq!(tree.text("app/routes/page.tsx").unwrap(), page, "nothing in it could be written again");
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    for expected in ["app/routes/page.tsx:7: the message \"Nowhere\" carries no `id`", "app/routes/page.tsx:8: `<FormattedMessage>` hands its message a function", "app/routes/page.tsx:9: `<FormattedRelativeTime>` has no counterpart", "app/routes/page.tsx:10: `intl.formatPlural` has no counterpart"] {
      assert!(notes.iter().any(|note| note.starts_with(expected)), "no note starting `{expected}` among {notes:#?}");
    }
  }
  /// REQUESTS 11.141.
  #[test]
  fn what_a_hook_handed_the_provider_alone_goes_with_the_provider() {
    let shell = "import { IntlProvider } from \"react-intl\";\nimport { useRouter } from \"next/router\";\nimport { useTheme } from \"../theme\";\n\nexport default function Shell({ children, messages }) {\n  const { locale, defaultLocale } = useRouter();\n  const theme = useTheme();\n  return (\n    <IntlProvider locale={locale} defaultLocale={defaultLocale} messages={messages}>\n      <main className={theme}>{children}</main>\n    </IntlProvider>\n  );\n}\n";
    let (tree, _) = run(&[("app/routes/layout.tsx", shell)]);
    assert_eq!(
      tree.text("app/routes/layout.tsx").unwrap(),
      "import { useTheme } from \"../theme\";\n\nexport default function Shell({ children, messages }) {\n  const theme = useTheme();\n  return (\n    <>\n      <main className={theme}>{children}</main>\n    </>\n  );\n}\n"
    );
  }

}
