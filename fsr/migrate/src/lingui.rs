//! Lingui, rewritten onto FSR's catalogs and its `t`. Lingui names a message by its text and keeps each locale's translations in a PO file. The pass gives every message a key, writes `app/locales/<tag>.yaml` from the PO files and rewrites `<Trans>`, the `t` template and `<Plural>` to read the key.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Argument, Expression, ImportDeclarationSpecifier, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild, ModuleExportName, Statement};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
use snapfire_fsr_core::message::Message;

use crate::catalogs::{yaml, Entry, Node};
use crate::edit::Edits;
use crate::items::line_range;
use crate::syntax::{import_specifiers, is_script, jsx_ident, key_value, lossy, parse, Parsed};
use crate::{Pass, Report, Tree};

const MODULES: [&str; 5] = ["@lingui/macro", "@lingui/core/macro", "@lingui/react/macro", "@lingui/react", "@lingui/core"];
const CLIENT: &str = "@snapfire/fsr/client";
const CATALOGS: &str = "app/locales";

/// The attributes of `<Plural>` that are cases, as ICU names each.
const CASES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

pub(crate) struct Lingui;

fn is_tag(stem: &str) -> bool {
  let mut parts = stem.split(['-', '_']);
  let language = parts.next().unwrap_or_default();
  (2..=3).contains(&language.len()) && language.chars().all(|c| c.is_ascii_lowercase()) && parts.all(|part| (2..=8).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// One message of a PO file: what names it, its translation and whether the name is an id the application wrote.
struct PoEntry {
  id: String,
  text: String,
  explicit: bool,
}

/// A PO string as its text: the quotes off and each escape read.
fn po_text(quoted: &str) -> String {
  let inner = quoted.trim().strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).unwrap_or_default();
  let mut out = String::with_capacity(inner.len());
  let mut chars = inner.chars();
  while let Some(c) = chars.next() {
    match c {
      '\\' => match chars.next() {
        Some('n') => out.push('\n'),
        Some('t') => out.push('\t'),
        Some(other) => out.push(other),
        None => {}
      },
      other => out.push(other),
    }
  }
  out
}

/// The messages of a PO file. The header, whose id is empty, is left out.
fn po_entries(text: &str) -> Vec<PoEntry> {
  let mut out = Vec::new();
  let (mut id, mut translated, mut explicit) = (String::new(), String::new(), false);
  let mut field = 0u8;
  let mut flush = |id: &mut String, translated: &mut String, explicit: &mut bool| {
    if !id.is_empty() {
      out.push(PoEntry { id: std::mem::take(id), text: std::mem::take(translated), explicit: *explicit });
    }
    id.clear();
    translated.clear();
    *explicit = false;
  };
  for line in text.lines() {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix("msgid ") {
      if field == 2 {
        flush(&mut id, &mut translated, &mut explicit);
      }
      id = po_text(rest);
      field = 1;
    } else if let Some(rest) = line.strip_prefix("msgstr ") {
      translated = po_text(rest);
      field = 2;
    } else if line.starts_with('"') {
      match field {
        1 => id.push_str(&po_text(line)),
        2 => translated.push_str(&po_text(line)),
        _ => {}
      }
    } else if line.starts_with("#.") {
      if field == 2 {
        flush(&mut id, &mut translated, &mut explicit);
        field = 0;
      }
      explicit |= line.contains("js-lingui-explicit-id");
    } else if line.is_empty() && field == 2 {
      flush(&mut id, &mut translated, &mut explicit);
      field = 0;
    }
  }
  flush(&mut id, &mut translated, &mut explicit);
  out
}

/// A Lingui message as FSR reads one: a numbered argument, `{0}`, is `{arg0}` and a numbered tag, `<0>`, is `<t0>`.
fn named(text: &str) -> String {
  let chars: Vec<char> = text.chars().collect();
  let mut out = String::with_capacity(text.len() + 8);
  let mut at = 0;
  while at < chars.len() {
    let c = chars[at];
    out.push(c);
    at += 1;
    let closing = c == '<' && chars.get(at) == Some(&'/');
    if closing {
      out.push('/');
      at += 1;
    }
    if matches!(c, '{' | '<') && chars.get(at).is_some_and(char::is_ascii_digit) {
      let digits = chars[at..].iter().take_while(|c| c.is_ascii_digit()).count();
      let ends = chars.get(at + digits);
      let numbered = match c {
        '{' => matches!(ends, Some('}' | ',')),
        _ => matches!(ends, Some('>' | '/')),
      };
      if numbered {
        out.push_str(if c == '{' { "arg" } else { "t" });
      }
    }
  }
  out
}

/// `text` with every run of white space one space, which is how a message in the source is matched to one in a catalog.
fn squeezed(text: &str) -> String {
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A key for a message with no id of its own: its first words in lower case, joined by `_`, with a number after it when another message took the same. The words are the message's own text. One that is a plural alone takes the words of its cases.
fn key_for(source: &str, taken: &BTreeSet<String>) -> String {
  let (mut outer, mut inner): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
  let mut word = String::new();
  let mut depth = 0usize;
  for c in source.chars().chain(std::iter::once(' ')) {
    if c.is_alphanumeric() && depth != 1 {
      word.extend(c.to_lowercase());
      continue;
    }
    if !word.is_empty() {
      match depth {
        0 => outer.push(std::mem::take(&mut word)),
        _ => inner.push(std::mem::take(&mut word)),
      }
    }
    match c {
      '{' | '<' => depth += 1,
      '}' | '>' => depth = depth.saturating_sub(1),
      _ => {}
    }
  }
  let mut words = if outer.is_empty() { inner } else { outer };
  words.truncate(5);
  let base = if words.is_empty() { "message".to_owned() } else { words.join("_") };
  let base = if base.starts_with(|c: char| c.is_ascii_digit()) { format!("m_{base}") } else { base };
  let mut key = base.clone();
  let mut n = 2;
  while taken.contains(&key) {
    key = format!("{base}_{n}");
    n += 1;
  }
  key
}

/// What the PO files hold: each namespace's messages by their squeezed source text, with the key each was given, and each locale's catalog.
#[derive(Default)]
struct Catalogs {
  /// `(namespace, squeezed source)` to the key under the namespace.
  keys: BTreeMap<(String, String), String>,
  taken: BTreeMap<String, BTreeSet<String>>,
  locales: BTreeMap<String, Vec<Entry>>,
  /// The namespace a message the files do not hold is added under.
  namespace: String,
}

impl Catalogs {
  fn key(&mut self, namespace: &str, source: &str, explicit: bool) -> String {
    let squeezed = squeezed(source);
    if let Some(key) = self.keys.get(&(namespace.to_owned(), squeezed.clone())) {
      return key.clone();
    }
    let taken = self.taken.entry(namespace.to_owned()).or_default();
    let key = if explicit { source.to_owned() } else { key_for(source, taken) };
    taken.insert(key.clone());
    self.keys.insert((namespace.to_owned(), squeezed), key.clone());
    key
  }

  fn place(&mut self, tag: &str, namespace: &str, key: &str, text: String) {
    let entries = self.locales.entry(tag.to_owned()).or_default();
    let table = match entries.iter().position(|held| held.key == namespace) {
      Some(at) => at,
      None => {
        entries.push(Entry { key: namespace.to_owned(), comments: Vec::new(), node: Node::Table(Vec::new()) });
        entries.len() - 1
      }
    };
    let Node::Table(inner) = &mut entries[table].node else { return };
    let mut path: Vec<&str> = if key.split('.').all(|part| !part.is_empty()) { key.split('.').collect() } else { vec![key] };
    let last = path.pop().unwrap_or(key);
    let mut at = inner;
    for step in path {
      let index = match at.iter().position(|held| held.key == step) {
        Some(index) => index,
        None => {
          at.push(Entry { key: step.to_owned(), comments: Vec::new(), node: Node::Table(Vec::new()) });
          at.len() - 1
        }
      };
      if !matches!(at[index].node, Node::Table(_)) {
        at[index].node = Node::Table(Vec::new());
      }
      let Node::Table(deeper) = &mut at[index].node else { return };
      at = deeper;
    }
    match at.iter_mut().find(|held| held.key == last) {
      Some(held) => held.node = Node::Message(text),
      None => at.push(Entry { key: last.to_owned(), comments: Vec::new(), node: Node::Message(text) }),
    }
  }
}

/// Reads every PO file into `Catalogs`, the source locale first so each key comes from the text the application wrote.
fn catalogs(tree: &mut Tree, source_locale: &str, report: &mut Report) -> Catalogs {
  let mut files: Vec<(String, String, String)> = tree
    .paths()
    .filter_map(|path| {
      let mut parts = path.rsplit('/');
      let stem = parts.next()?.strip_suffix(".po")?;
      let above = parts.next().unwrap_or_default();
      if is_tag(above) {
        return Some((path.to_owned(), above.to_owned(), stem.to_owned()));
      }
      is_tag(stem).then(|| (path.to_owned(), stem.to_owned(), "messages".to_owned()))
    })
    .collect();
  files.sort_by_key(|(_, tag, _)| tag != source_locale);
  let mut catalogs = Catalogs { namespace: files.first().map_or("messages".to_owned(), |(_, _, namespace)| namespace.clone()), ..Catalogs::default() };
  for (path, tag, namespace) in files {
    let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
    let catalog = format!("{CATALOGS}/{tag}.yaml");
    for entry in po_entries(&text) {
      let key = catalogs.key(&namespace, &named(&entry.id), entry.explicit);
      let translated = named(if entry.text.is_empty() { &entry.id } else { &entry.text });
      if entry.text.is_empty() && entry.explicit {
        continue;
      }
      if let Err(fault) = Message::parse(&translated) {
        report.note(&catalog, 0, format!("`{namespace}.{key}` is not a message FSR reads: {fault}. It was written as it stood, so `fsr build` stops on it until it is rewritten"));
      }
      catalogs.place(&tag, &namespace, &key, translated);
    }
    tree.remove(&path);
  }
  catalogs
}

/// A message the source writes, as Lingui's macro reads it: its text, the arguments it takes and, for one with markup, each tag with the element it stands for.
#[derive(Default)]
struct Written {
  text: String,
  /// Each argument's name with the source of its value, none when the name is the value.
  args: Vec<(String, Option<Span>)>,
  tags: Vec<(String, Span)>,
  /// Why the pass cannot write it.
  refused: Option<&'static str>,
}

impl Written {
  fn argument(&mut self, expr: &Expression) -> String {
    match expr {
      Expression::Identifier(id) => {
        let name = id.name.to_string();
        if !self.args.iter().any(|(held, _)| *held == name) {
          self.args.push((name.clone(), None));
        }
        name
      }
      other => {
        let name = format!("arg{}", self.args.iter().filter(|(_, span)| span.is_some()).count());
        self.args.push((name.clone(), Some(other.span())));
        name
      }
    }
  }

  fn children(&mut self, children: &[JSXChild]) {
    for child in children {
      match child {
        JSXChild::Text(text) => {
          let raw = text.value.as_str();
          let lines: Vec<&str> = raw.split('\n').collect();
          let last = lines.len() - 1;
          let mut kept: Vec<&str> = Vec::new();
          for (at, line) in lines.iter().enumerate() {
            let mut line = *line;
            if at != 0 {
              line = line.trim_start();
            }
            if at != last {
              line = line.trim_end();
            }
            if !line.is_empty() {
              kept.push(line);
            }
          }
          self.text.push_str(&kept.join(" "));
        }
        JSXChild::ExpressionContainer(container) => match container.expression.as_expression() {
          Some(Expression::StringLiteral(text)) => self.text.push_str(&lossy(text.value)),
          Some(expr) => {
            let name = self.argument(expr);
            self.text.push_str(&format!("{{{name}}}"));
          }
          None => {}
        },
        JSXChild::Element(element) => {
          if element.children.is_empty() {
            self.refused = Some("it holds an element with nothing inside, which a message's tag cannot be");
            continue;
          }
          let name = format!("t{}", self.tags.len());
          self.tags.push((name.clone(), element.opening_element.span));
          self.text.push_str(&format!("<{name}>"));
          self.children(&element.children);
          self.text.push_str(&format!("</{name}>"));
        }
        JSXChild::Fragment(fragment) => self.children(&fragment.children),
        JSXChild::Spread(_) => self.refused = Some("it spreads its children"),
      }
    }
  }
}

/// A use the pass found, with where it stands.
struct Use {
  span: Span,
  as_child: bool,
  /// The message's own id, when the source writes one.
  id: Option<String>,
  written: Written,
}

struct Found<'i> {
  trans: Option<&'i str>,
  plural: Option<&'i str>,
  tagged: Option<&'i str>,
  provider: Option<&'i str>,
  children: Vec<Span>,
  uses: Vec<Use>,
  /// Each provider element: its opening tag and its closing tag.
  providers: Vec<(Span, Option<Span>)>,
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

impl<'i> Found<'i> {
  fn element(&mut self, element: &js::JSXElement, as_child: bool) {
    let Some((name, _)) = jsx_ident(&element.opening_element.name) else { return };
    let attributes: Vec<(&str, &js::JSXAttribute)> = element
      .opening_element
      .attributes
      .iter()
      .filter_map(|item| match item {
        JSXAttributeItem::Attribute(attribute) => match &attribute.name {
          JSXAttributeName::Identifier(id) => Some((id.name.as_str(), &**attribute)),
          _ => None,
        },
        _ => None,
      })
      .collect();
    let find = |wanted: &str| attributes.iter().find(|(name, _)| *name == wanted).map(|(_, attribute)| *attribute);
    if Some(name) == self.trans {
      let mut written = Written::default();
      written.children(&element.children);
      if let Some(message) = find("message").and_then(attribute_text) {
        written.text = message;
      }
      written.text = written.text.trim().to_owned();
      self.uses.push(Use { span: element.span, as_child, id: find("id").and_then(attribute_text), written });
    } else if Some(name) == self.plural {
      let mut written = Written::default();
      let value = find("value").and_then(|attribute| match attribute.value.as_ref()? {
        JSXAttributeValue::ExpressionContainer(container) => container.expression.as_expression(),
        _ => None,
      });
      let Some(value) = value else {
        written.refused = Some("its `value` is not written out");
        self.uses.push(Use { span: element.span, as_child, id: None, written });
        return;
      };
      let name = written.argument(value);
      let mut cases = Vec::new();
      for (attribute, held) in &attributes {
        let case = match attribute.strip_prefix('_') {
          Some(exact) if exact.chars().all(|c| c.is_ascii_digit()) => format!("={exact}"),
          _ if CASES.contains(attribute) => (*attribute).to_owned(),
          _ => continue,
        };
        match attribute_text(held) {
          Some(text) => cases.push(format!("{case} {{{text}}}")),
          None => written.refused = Some("a case of it is not a string written out"),
        }
      }
      written.text = format!("{{{name}, plural, {}}}", cases.join(" "));
      self.uses.push(Use { span: element.span, as_child, id: find("id").and_then(attribute_text), written });
    } else if Some(name) == self.provider {
      self.providers.push((element.opening_element.span, element.closing_element.as_ref().map(|closing| closing.span)));
    }
  }
}

impl<'a, 'i> Visit<'a> for Found<'i> {
  fn visit_jsx_child(&mut self, child: &JSXChild<'a>) {
    if let JSXChild::Element(element) = child {
      let name = jsx_ident(&element.opening_element.name).map(|(name, _)| name);
      if name.is_some() && (name == self.trans || name == self.plural) {
        self.children.push(element.span);
        self.element(element, true);
        return;
      }
    }
    walk::walk_jsx_child(self, child);
  }

  fn visit_jsx_element(&mut self, element: &js::JSXElement<'a>) {
    if !self.children.contains(&element.span) {
      let before = self.uses.len();
      self.element(element, false);
      if self.uses.len() != before {
        return;
      }
    }
    walk::walk_jsx_element(self, element);
  }

  fn visit_tagged_template_expression(&mut self, tagged: &js::TaggedTemplateExpression<'a>) {
    if let (Expression::Identifier(tag), Some(local)) = (&tagged.tag, self.tagged) {
      if tag.name == local {
        let mut written = Written::default();
        for (at, quasi) in tagged.quasi.quasis.iter().enumerate() {
          written.text.push_str(&quasi.value.cooked.map(lossy).unwrap_or_default());
          if let Some(expr) = tagged.quasi.expressions.get(at) {
            let name = written.argument(expr);
            written.text.push_str(&format!("{{{name}}}"));
          }
        }
        self.uses.push(Use { span: tagged.span, as_child: false, id: None, written });
        return;
      }
    }
    walk::walk_tagged_template_expression(self, tagged);
  }

  fn visit_call_expression(&mut self, call: &js::CallExpression<'a>) {
    if let (Expression::Identifier(callee), Some(local), [Argument::ObjectExpression(descriptor)]) = (&call.callee, self.tagged, call.arguments.as_slice()) {
      if callee.name == local {
        let text = |wanted: &str| {
          descriptor.properties.iter().find_map(|property| match key_value(property) {
            Some((name, Expression::StringLiteral(text))) if name == wanted => Some(lossy(text.value)),
            _ => None,
          })
        };
        let mut written = Written { text: text("message").unwrap_or_default(), ..Written::default() };
        if descriptor.properties.iter().any(|property| matches!(key_value(property), Some(("values", _)))) {
          written.refused = Some("it is handed `values`, which the pass does not read from a descriptor");
        }
        self.uses.push(Use { span: call.span, as_child: false, id: text("id"), written });
        return;
      }
    }
    walk::walk_call_expression(self, call);
  }
}

fn quoted(namespace: &str, key: &str) -> String {
  format!("\"{}\"", format!("{namespace}.{key}").replace('\\', "\\\\").replace('"', "\\\""))
}

fn rewritten(path: &str, text: &str, parsed: &Parsed, catalogs: &mut Catalogs, source_locale: &str, report: &mut Report) -> Option<String> {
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
  let (trans, plural, tagged, provider) = (local_of("Trans"), local_of("Plural"), local_of("t"), local_of("I18nProvider"));
  let mut found = Found { trans: trans.as_deref(), plural: plural.as_deref(), tagged: tagged.as_deref(), provider: provider.as_deref(), children: Vec::new(), uses: Vec::new(), providers: Vec::new() };
  found.visit_program(&parsed.program);

  let mut edits = Edits::default();
  let (mut needs_t, mut needs_rich) = (false, false);
  let mut left: Vec<&str> = Vec::new();
  let namespace = catalogs.namespace.clone();
  for used in &found.uses {
    if let Some(why) = used.written.refused {
      report.note(path, parsed.line(used.span), format!("a Lingui message the pass did not move: {why}"));
      left.push("Trans");
      left.push("Plural");
      left.push("t");
      continue;
    }
    let key = match &used.id {
      Some(id) => {
        if !catalogs.keys.values().any(|key| key == id) {
          catalogs.taken.entry(namespace.clone()).or_default().insert(id.clone());
          catalogs.keys.insert((namespace.clone(), format!("\u{0}{id}")), id.clone());
          if !used.written.text.is_empty() {
            catalogs.place(source_locale, &namespace, id, used.written.text.clone());
          }
        }
        id.clone()
      }
      None => {
        let known = catalogs.keys.contains_key(&(namespace.clone(), squeezed(&used.written.text)));
        let key = catalogs.key(&namespace, &used.written.text, false);
        if !known {
          report.note(path, parsed.line(used.span), format!("the message `{}` is in no PO file, so it was added to the `{source_locale}` catalog as `{namespace}.{key}`; the other locales show that text until they have their own", used.written.text));
          catalogs.place(source_locale, &namespace, &key, used.written.text.clone());
        }
        key
      }
    };
    let args: Vec<String> = used.written.args.iter().map(|(name, value)| match value {
      Some(span) => format!("{name}: {}", &text[parsed.range(*span)]),
      None => name.clone(),
    }).collect();
    let args = (!args.is_empty()).then(|| format!("{{ {} }}", args.join(", ")));
    let call = match used.written.tags.is_empty() {
      true => {
        needs_t = true;
        match args {
          Some(args) => format!("t({}, {args})", quoted(&namespace, &key)),
          None => format!("t({})", quoted(&namespace, &key)),
        }
      }
      false => {
        needs_rich = true;
        let tags: Vec<String> = used.written.tags.iter().map(|(name, opening)| {
          let open = text[parsed.range(*opening)].trim_end().trim_end_matches('>');
          let tag = open.trim_start_matches('<').split(|c: char| c.is_whitespace()).next().unwrap_or_default();
          format!("{name}: (children) => {open}>{{children}}</{tag}>")
        }).collect();
        format!("rich({}, {}, {{ {} }})", quoted(&namespace, &key), args.as_deref().unwrap_or("null"), tags.join(", "))
      }
    };
    edits.replace(parsed.range(used.span), if used.as_child { format!("{{{call}}}") } else { call });
  }
  for (opening, closing) in &found.providers {
    edits.replace(parsed.range(*opening), "<>");
    if let Some(closing) = closing {
      edits.replace(parsed.range(*closing), "</>");
    }
  }

  let mut kept: Vec<String> = Vec::new();
  for (_, module, named) in &imports {
    for (imported, _, written) in named {
      match imported.as_str() {
        "Trans" | "Plural" | "t" if !left.contains(&imported.as_str()) && module != "@lingui/core" => {}
        "I18nProvider" => {}
        "i18n" | "useLingui" | "setupI18n" => {
          report.note(path, 0, format!("`{imported}` from Lingui is left for you. FSR reads `app/locales/<tag>.yaml` itself and takes its locales from `[locales]` in the configuration, so what loads and activates a catalog can go"));
          kept.push(written.clone());
        }
        other => {
          report.note(path, 0, format!("`{other}` from Lingui has no counterpart this pass writes, so it was left for you"));
          kept.push(written.clone());
        }
      }
    }
  }
  for (at, (range, module, named)) in imports.iter().enumerate() {
    let mine: Vec<&str> = named.iter().map(|(_, _, written)| written.as_str()).filter(|written| kept.iter().any(|held| held == written)).collect();
    let mut lines = String::new();
    if !mine.is_empty() {
      lines.push_str(&format!("import {{ {} }} from \"{module}\";\n", mine.join(", ")));
    }
    if at == 0 {
      let client: Vec<&str> = [(needs_t, "t"), (needs_rich, "rich")].iter().filter(|(needed, _)| *needed).map(|(_, name)| *name).collect();
      if !client.is_empty() {
        lines.push_str(&format!("import {{ {} }} from \"{CLIENT}\";\n", client.join(", ")));
      }
    }
    edits.replace(range.clone(), lines);
  }
  let out = edits.apply(text);
  (out != text).then_some(out)
}

/// The locale the application's own text is written in: what `lingui.config` names as `sourceLocale`, else `en`.
fn source_locale(tree: &Tree) -> String {
  for path in tree.paths().filter(|path| path.rsplit('/').next().is_some_and(|name| name.starts_with("lingui.config."))) {
    let Some(text) = tree.text(path) else { continue };
    let Some(at) = text.find("sourceLocale") else { continue };
    let after = text[at + "sourceLocale".len()..].trim_start().trim_start_matches(['"', '\'']).trim_start();
    let named = after.strip_prefix(':').map(str::trim_start).and_then(|rest| {
      let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
      rest[1..].split_once(quote).map(|(name, _)| name)
    });
    if let Some(name) = named {
      return name.to_owned();
    }
  }
  "en".to_owned()
}

impl Pass for Lingui {
  fn name(&self) -> &'static str {
    "lingui"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let scripts: Vec<String> = tree.paths().filter(|p| p.starts_with("app/") && is_script(p)).map(str::to_owned).collect();
    if !scripts.iter().any(|path| tree.text(path).is_some_and(|text| text.contains("@lingui/"))) {
      return;
    }
    let source = source_locale(tree);
    let mut catalogs = catalogs(tree, &source, report);
    for path in scripts {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !text.contains("@lingui/") {
        continue;
      }
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      if let Some(moved) = rewritten(&path, &text, &parsed, &mut catalogs, &source, report) {
        tree.insert(path, moved);
      }
    }
    for (tag, entries) in &catalogs.locales {
      tree.insert(format!("{CATALOGS}/{tag}.yaml"), yaml(entries).into_bytes());
    }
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
    Lingui.run(&mut tree, &mut report);
    (tree, report)
  }

  const EN: &str = "msgid \"\"\nmsgstr \"\"\n\"Language: en\\n\"\n\n#: pages/index.js:6\nmsgid \"Hello World.\"\nmsgstr \"\"\n\n#: pages/index.js:8\nmsgid \"Go to page 2\"\nmsgstr \"\"\n\n#: pages/cart.js:4\nmsgid \"{count, plural, one {# book} other {# books}}\"\nmsgstr \"\"\n\n#: pages/cart.js:5\nmsgid \"Hello {name}, read <0>the terms</0>\"\nmsgstr \"\"\n";
  const SV: &str = "msgid \"\"\nmsgstr \"\"\n\"Language: sv\\n\"\n\n#: pages/index.js:6\nmsgid \"Hello World.\"\nmsgstr \"Hej Världen.\"\n\n#: pages/index.js:8\nmsgid \"Go to page 2\"\nmsgstr \"Gå till \"\n\"sida 2\"\n\nmsgid \"{count, plural, one {# book} other {# books}}\"\nmsgstr \"{count, plural, one {# bok} other {# böcker}}\"\n\nmsgid \"Hello {name}, read <0>the terms</0>\"\nmsgstr \"Hej {name}, läs <0>villkoren</0>\"\n";

  #[test]
  fn po_files_become_catalogs_with_a_key_for_each_message() {
    let page = "import { Trans } from \"@lingui/macro\";\n\nexport default function Index() {\n  return <p><Trans>Hello World.</Trans></p>;\n}\n";
    let (tree, report) = run(&[("app/routes/page.js", page), ("app/src/locale/en/messages.po", EN), ("app/src/locale/sv/messages.po", SV)]);
    assert_eq!(
      tree.text("app/locales/sv.yaml").unwrap(),
      "messages:\n  hello_world: \"Hej Världen.\"\n  go_to_page_2: \"Gå till sida 2\"\n  book_books: \"{count, plural, one {# bok} other {# böcker}}\"\n  hello_read_the_terms: \"Hej {name}, läs <t0>villkoren</t0>\"\n"
    );
    assert!(tree.text("app/locales/en.yaml").unwrap().contains("  hello_read_the_terms: \"Hello {name}, read <t0>the terms</t0>\"\n"));
    assert!(!tree.contains("app/src/locale/sv/messages.po"));
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  #[test]
  fn each_use_reads_the_key_its_text_was_given() {
    let page = "import Link from \"next/link\";\nimport { Plural, Trans, t } from \"@lingui/macro\";\n\nconst title = t`Go to page 2`;\n\nexport default function Cart({ count, name }) {\n  return (\n    <main title={title}>\n      <Trans>Hello World.</Trans>\n      <Plural value={count} one=\"# book\" other=\"# books\" />\n      <p>\n        <Trans>\n          Hello {name}, read <Link href=\"/terms\">the terms</Link>\n        </Trans>\n      </p>\n    </main>\n  );\n}\n";
    let (tree, report) = run(&[("app/routes/page.js", page), ("app/src/locale/en/messages.po", EN), ("app/src/locale/sv/messages.po", SV)]);
    assert_eq!(
      tree.text("app/routes/page.js").unwrap(),
      "import Link from \"next/link\";\nimport { t, rich } from \"@snapfire/fsr/client\";\n\nconst title = t(\"messages.go_to_page_2\");\n\nexport default function Cart({ count, name }) {\n  return (\n    <main title={title}>\n      {t(\"messages.hello_world\")}\n      {t(\"messages.book_books\", { count })}\n      <p>\n        {rich(\"messages.hello_read_the_terms\", { name }, { t0: (children) => <Link href=\"/terms\">{children}</Link> })}\n      </p>\n    </main>\n  );\n}\n"
    );
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  #[test]
  fn a_message_no_file_holds_joins_the_source_catalog_and_the_provider_goes() {
    let layout = "import { I18nProvider } from \"@lingui/react\";\nimport { i18n } from \"@lingui/core\";\nimport { Trans } from \"@lingui/macro\";\n\nexport default function Layout({ children }) {\n  return (\n    <I18nProvider i18n={i18n}>\n      <Trans>Brand new</Trans>\n      {children}\n    </I18nProvider>\n  );\n}\n";
    let (tree, report) = run(&[("app/routes/layout.js", layout), ("app/src/locale/en/messages.po", EN), ("lingui.config.js", "module.exports = { sourceLocale: \"en\" };\n")]);
    let moved = tree.text("app/routes/layout.js").unwrap();
    assert!(moved.contains("    <>\n      {t(\"messages.brand_new\")}\n      {children}\n    </>\n"), "{moved}");
    assert!(moved.contains("import { i18n } from \"@lingui/core\";") && !moved.contains("@lingui/react"), "{moved}");
    assert!(tree.text("app/locales/en.yaml").unwrap().contains("  brand_new: \"Brand new\"\n"));
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert!(notes.iter().any(|note| note.starts_with("app/routes/layout.js:8: the message `Brand new` is in no PO file")), "{notes:#?}");
    assert!(notes.iter().any(|note| note.starts_with("app/routes/layout.js: `i18n` from Lingui is left for you")), "{notes:#?}");
  }
}
