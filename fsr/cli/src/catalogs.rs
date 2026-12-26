//! The application's message catalogs as the build reads them: `locales/<tag>.yaml`, each message ICU MessageFormat under its dotted key. A message that does not parse and a key the default locale lacks stop the build; what another locale lacks is reported.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use snapfire_fsr_core::ext::tag_key;
use snapfire_fsr_core::message::{Category, Message, Part, PluralKey};

pub(crate) use snapfire_fsr_host::locale::CATALOGS_DIR as DIR;

/// The extension of a catalog.
pub(crate) const EXTENSION: &str = "yaml";

/// Every catalog of an application, read.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Catalogs {
  /// Each locale's messages by dotted key, under the tag its file is named with.
  pub locales: BTreeMap<String, BTreeMap<String, Message>>,
}

/// Why the catalogs stop a build: the file, the key when one message is at fault and what is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
  pub file: PathBuf,
  pub key: Option<String>,
  pub message: String,
}

impl std::fmt::Display for Refusal {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match &self.key {
      Some(key) => write!(f, "{}: `{key}`: {}", self.file.display(), self.message),
      None => write!(f, "{}: {}", self.file.display(), self.message),
    }
  }
}

/// Something the build reports about the catalogs and goes on from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Finding {
  pub locale: String,
  pub message: String,
}

impl Catalogs {
  /// The catalogs under `app`. No directory is no catalogs.
  pub(crate) fn read(app: &Path) -> Result<Self, Vec<Refusal>> {
    let dir = app.join(DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else { return Ok(Self::default()) };
    let mut files: Vec<PathBuf> = entries.filter_map(|entry| entry.ok().map(|entry| entry.path())).filter(|path| path.extension().is_some_and(|ext| ext == EXTENSION)).collect();
    files.sort();
    let mut locales: BTreeMap<String, BTreeMap<String, Message>> = BTreeMap::new();
    let mut refused: Vec<Refusal> = Vec::new();
    for file in files {
      let tag = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
      if let Some(other) = locales.keys().find(|other| tag_key(other) == tag_key(&tag)) {
        refused.push(Refusal { file: file.clone(), key: None, message: format!("`{other}.{EXTENSION}` beside it is the same locale under another spelling; keep one") });
        continue;
      }
      let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) => {
          refused.push(Refusal { file: file.clone(), key: None, message: e.to_string() });
          continue;
        }
      };
      match Self::read_one(&file, &text) {
        Ok(messages) => {
          locales.insert(tag, messages);
        }
        Err(mut more) => refused.append(&mut more),
      }
    }
    match refused.is_empty() {
      true => Ok(Self { locales }),
      false => Err(refused),
    }
  }

  /// One catalog's messages by dotted key: a mapping nests a namespace and a string is a message.
  pub(crate) fn read_one(file: &Path, text: &str) -> Result<BTreeMap<String, Message>, Vec<Refusal>> {
    let refusal = |key: Option<&str>, message: String| Refusal { file: file.to_path_buf(), key: key.map(str::to_owned), message };
    let root: yaml_serde::Value = match yaml_serde::from_str(text) {
      Ok(root) => root,
      Err(e) => return Err(vec![refusal(None, e.to_string())]),
    };
    let mut strings: Vec<(String, String)> = Vec::new();
    let mut refused: Vec<Refusal> = Vec::new();
    match root {
      yaml_serde::Value::Null => {}
      yaml_serde::Value::Mapping(_) => flatten("", &root, &mut strings, &mut |key, message| refused.push(refusal(Some(key), message))),
      _ => refused.push(refusal(None, "a catalog is a mapping of keys to messages".to_owned())),
    }
    let mut messages = BTreeMap::new();
    for (key, source) in strings {
      match Message::parse(&source) {
        Ok(message) => {
          messages.insert(key, message);
        }
        Err(fault) => refused.push(refusal(Some(&key), fault.to_string())),
      }
    }
    match refused.is_empty() {
      true => Ok(messages),
      false => Err(refused),
    }
  }

  /// The tag of the catalog that is `locale`'s, whichever separator either is written with.
  pub(crate) fn tag_of(&self, locale: &str) -> Option<&str> {
    self.locales.keys().find(|tag| tag_key(tag) == tag_key(locale)).map(String::as_str)
  }

  /// What the catalogs lack against `default`, the locale every other falls back to: a key another locale does not have, a key only another locale has, an argument one locale's message reads that the default's does not and a plural with no case for a category `needs` says the locale has.
  pub(crate) fn findings(&self, default: &str, needs: &dyn Fn(&str, bool) -> Vec<Category>) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::new();
    let Some(base) = self.tag_of(default).and_then(|tag| self.locales.get(tag)) else { return out };
    for (tag, messages) in &self.locales {
      let other = tag_key(tag) != tag_key(default);
      if other {
        let missing: Vec<&str> = base.keys().filter(|key| !messages.contains_key(*key)).map(String::as_str).collect();
        if !missing.is_empty() {
          out.push(Finding { locale: tag.clone(), message: format!("has no {}, so it shows the default locale's", listed(&missing)) });
        }
        let extra: Vec<&str> = messages.keys().filter(|key| !base.contains_key(*key)).map(String::as_str).collect();
        if !extra.is_empty() {
          out.push(Finding { locale: tag.clone(), message: format!("holds {}, which the default locale does not", listed(&extra)) });
        }
      }
      for (key, message) in messages {
        if let (true, Some(held)) = (other, base.get(key)) {
          let known: Vec<String> = held.args().into_iter().map(|(name, _)| name).collect();
          let unknown: Vec<String> = message.args().into_iter().map(|(name, _)| name).filter(|name| !known.contains(name)).collect();
          if !unknown.is_empty() {
            out.push(Finding { locale: tag.clone(), message: format!("`{key}` reads {}, which the default locale's message does not take", listed(&unknown.iter().map(String::as_str).collect::<Vec<_>>())) });
          }
        }
        for (ordinal, cases) in plurals(message) {
          let lacking: Vec<&str> = needs(tag, ordinal).into_iter().filter(|category| !cases.contains(category)).map(Category::name).collect();
          if !lacking.is_empty() {
            out.push(Finding { locale: tag.clone(), message: format!("`{key}` has no case for {}, which this locale's numbers fall under, so they read `other`", listed(&lacking)) });
          }
        }
      }
    }
    out
  }

  /// The text of the file the host loads. `locales` holds each locale's tag with its own messages by dotted key, each in the form a message is sent in, which the host lays over the default's. `browser` lists the keys the browser's code names, null for every key. `pages` cuts those by page: `every` for the keys every page carries and `segments` for those each segment's module adds.
  pub(crate) fn file(&self, browser: Option<&std::collections::BTreeSet<String>>, pages: Option<&Pages>) -> String {
    let locales: serde_json::Map<String, serde_json::Value> = self.locales.iter().map(|(tag, messages)| (tag.clone(), serde_json::Value::Object(messages.iter().map(|(key, message)| (key.clone(), message.to_wire())).collect()))).collect();
    let mut whole = serde_json::Map::new();
    whole.insert("browser".to_owned(), serde_json::json!(browser));
    if let (Some(_), Some(pages)) = (browser, pages) {
      whole.insert("every".to_owned(), serde_json::json!(pages.every));
      whole.insert("segments".to_owned(), serde_json::json!(pages.segments));
    }
    whole.insert("locales".to_owned(), serde_json::Value::Object(locales));
    serde_json::to_string(&whole).expect("a message table serialises") + "\n"
  }
}

/// A call of `t` or `rich` found in the application's scripts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Use {
  /// The script, relative to the application.
  pub file: String,
  pub line: usize,
  /// `t` or `rich`.
  pub call: &'static str,
  /// The key when it is a string written out. None for one worked out as the program runs.
  pub key: Option<String>,
}

/// The directories of an application no script of its own is under.
const NOT_SOURCES: [&str; 8] = ["generated", "types", "vendor", "dist", ".fsr", "node_modules", "public", DIR];

/// Every call of `t` and `rich` in the scripts under `app`, read from each file's imports of the client and the host modules. A call is found by the function's own name, by another name it was imported under and as a member of `i18n`.
pub(crate) fn uses(app: &Path) -> Vec<Use> {
  let mut files = Vec::new();
  scripts(app, &mut files);
  files.sort();
  let mut out = Vec::new();
  for file in files {
    let Ok(text) = std::fs::read_to_string(&file) else { continue };
    if !text.contains("@snapfire/fsr") {
      continue;
    }
    let Ok(source) = oxc_span::SourceType::from_path(&file) else { continue };
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, &text, source).parse();
    let mut found = Calls { functions: Vec::new(), namespaces: Vec::new(), found: Vec::new() };
    oxc_ast_visit::Visit::visit_program(&mut found, &parsed.program);
    let rel = file.strip_prefix(app).unwrap_or(&file).to_string_lossy().replace('\\', "/");
    out.extend(found.found.into_iter().map(|(call, at, key)| Use { file: rel.clone(), line: text[..at as usize].matches('\n').count() + 1, call, key }));
  }
  out
}

fn scripts(dir: &Path, out: &mut Vec<PathBuf>) {
  for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
    let path = entry.path();
    let name = entry.file_name().to_string_lossy().into_owned();
    match path.is_dir() {
      true if !NOT_SOURCES.contains(&name.as_str()) => scripts(&path, out),
      false if matches!(path.extension().and_then(|ext| ext.to_str()), Some("ts" | "tsx" | "js" | "jsx" | "mts" | "mjs")) && !name.ends_with(".d.ts") => out.push(path),
      _ => {}
    }
  }
}

struct Calls {
  /// The local name of each imported `t` and `rich` with which it is.
  functions: Vec<(String, &'static str)>,
  /// The local name of each `i18n` namespace.
  namespaces: Vec<String>,
  found: Vec<(&'static str, u32, Option<String>)>,
}

fn message_call(name: &str) -> Option<&'static str> {
  ["t", "rich"].into_iter().find(|call| *call == name)
}

impl<'a> oxc_ast_visit::Visit<'a> for Calls {
  fn visit_import_declaration(&mut self, import: &oxc_ast::ast::ImportDeclaration<'a>) {
    use oxc_ast::ast::{ImportDeclarationSpecifier, ModuleExportName};
    use snapfire_fsr_lower::meaning::{CLIENT_ROOT, HOST_ROOT};
    let Some(module) = import.source.value.as_str() else { return };
    let root = module == CLIENT_ROOT || module == HOST_ROOT;
    let i18n = module.strip_prefix(CLIENT_ROOT).or_else(|| module.strip_prefix(HOST_ROOT)) == Some("/i18n");
    if !(root || i18n) {
      return;
    }
    for specifier in import.specifiers.iter().flatten() {
      match specifier {
        ImportDeclarationSpecifier::ImportSpecifier(named) => {
          let imported = match &named.imported {
            ModuleExportName::IdentifierName(name) => name.name.to_string(),
            ModuleExportName::IdentifierReference(name) => name.name.to_string(),
            ModuleExportName::StringLiteral(name) => name.value.as_str().unwrap_or_default().to_owned(),
          };
          match message_call(&imported) {
            Some(call) => self.functions.push((named.local.name.to_string(), call)),
            None if root && imported == "i18n" => self.namespaces.push(named.local.name.to_string()),
            None => {}
          }
        }
        ImportDeclarationSpecifier::ImportNamespaceSpecifier(all) if i18n => self.namespaces.push(all.local.name.to_string()),
        _ => {}
      }
    }
  }

  fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
    use oxc_ast::ast::{Argument, Expression};
    let named = match &call.callee {
      Expression::Identifier(callee) => self.functions.iter().find(|(local, _)| local == callee.name.as_str()).map(|(_, call)| *call),
      Expression::StaticMemberExpression(member) => match &member.object {
        Expression::Identifier(object) if self.namespaces.iter().any(|local| local == object.name.as_str()) => message_call(member.property.name.as_str()),
        _ => None,
      },
      _ => None,
    };
    if let Some(named) = named {
      let key = match call.arguments.first() {
        Some(Argument::StringLiteral(text)) => text.value.as_str().map(str::to_owned),
        Some(Argument::TemplateLiteral(template)) if template.expressions.is_empty() => template.quasis.first().and_then(|quasi| quasi.value.cooked.as_ref()).and_then(|text| text.as_str()).map(str::to_owned),
        _ => None,
      };
      self.found.push((named, call.span.start, key));
    }
    oxc_ast_visit::walk::walk_call_expression(self, call);
  }
}

/// The keys a document carries: each key a call in a file the browser loads names. None when the browser may name any key, which is when one of those calls works its key out as the program runs or the browser loads a Vue or a Svelte component, whose calls [`uses`] does not read. A part of a page the build moved into a file of its own, `page.island0.tsx`, counts as the page it came from.
pub(crate) fn carried(uses: &[Use], browser_files: &[String]) -> Option<std::collections::BTreeSet<String>> {
  if browser_files.iter().any(|file| file.ends_with(".vue") || file.ends_with(".svelte")) {
    return None;
  }
  let loaded: std::collections::BTreeSet<String> = browser_files.iter().map(|file| origin(file)).collect();
  let mut keys = std::collections::BTreeSet::new();
  for used in uses.iter().filter(|used| loaded.contains(&used.file)) {
    keys.insert(used.key.clone()?);
  }
  Some(keys)
}

/// The keys the browser's code names, by the page that needs them.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Pages {
  /// The keys named by a file no segment reaches, which every page carries.
  pub(crate) every: std::collections::BTreeSet<String>,
  /// The keys named by the browser's files a segment's module reaches, by module. A segment that names none is left out.
  pub(crate) segments: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
}

/// The keys of [`carried`] by page. `reach` is each segment's module with the files it imports, its own among them.
pub(crate) fn pages(uses: &[Use], browser_files: &[String], reach: &[(String, Vec<String>)]) -> Pages {
  let loaded: std::collections::BTreeSet<String> = browser_files.iter().map(|file| origin(file)).collect();
  let mut reached: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
  let mut segments = std::collections::BTreeMap::new();
  for (module, files) in reach {
    let files: std::collections::BTreeSet<String> = files.iter().map(|file| origin(file)).filter(|file| loaded.contains(file)).collect();
    let keys: std::collections::BTreeSet<String> = uses.iter().filter(|used| files.contains(&used.file)).filter_map(|used| used.key.clone()).collect();
    reached.extend(files);
    if !keys.is_empty() {
      segments.insert(module.clone(), keys);
    }
  }
  let every = uses.iter().filter(|used| loaded.contains(&used.file) && !reached.contains(&used.file)).filter_map(|used| used.key.clone()).collect();
  Pages { every, segments }
}

/// `file` without the `.island<n>` the build names a part of it with: `routes/page.tsx` for `routes/page.island0.tsx`.
fn origin(file: &str) -> String {
  let Some((stem, extension)) = file.rsplit_once('.') else { return file.to_owned() };
  match stem.rsplit_once(".island") {
    Some((page, number)) if !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()) => format!("{page}.{extension}"),
    _ => file.to_owned(),
  }
}

/// How many single-character edits turn `a` into `b`.
fn distance(a: &str, b: &str) -> usize {
  let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
  let mut row: Vec<usize> = (0..=b.len()).collect();
  for (i, ca) in a.iter().enumerate() {
    let mut last = row[0];
    row[0] = i + 1;
    for (j, cb) in b.iter().enumerate() {
      let next = (last + usize::from(ca != cb)).min(row[j] + 1).min(row[j + 1] + 1);
      last = row[j + 1];
      row[j + 1] = next;
    }
  }
  row[b.len()]
}

impl Catalogs {
  /// What `uses` get wrong against `default`'s catalog, one line each with the file and the line. One is a key written out that the catalog lacks, named with the nearest key it has. The other is `t` reading a message that holds a tag.
  pub(crate) fn misused(&self, default: &str, uses: &[Use]) -> Vec<String> {
    let Some(messages) = self.tag_of(default).and_then(|tag| self.locales.get(tag)) else { return Vec::new() };
    let mut out = Vec::new();
    for used in uses {
      let Some(key) = &used.key else { continue };
      let at = format!("{}:{}: `{}(\"{key}\")`", used.file, used.line, used.call);
      match messages.get(key) {
        None => {
          let nearest = messages.keys().map(|held| (distance(key, held), held)).min().filter(|(far, _)| *far <= key.chars().count() / 3 + 1);
          out.push(match nearest {
            Some((_, held)) => format!("{at} names a key no catalog has; the nearest is `{held}`"),
            None => format!("{at} names a key no catalog has; the default locale's catalog is `{DIR}/{}.{EXTENSION}`", self.tag_of(default).unwrap_or(default)),
          });
        }
        Some(message) if used.call == "t" && !message.tags().is_empty() => out.push(format!("{at} reads a message that holds the tag `<{}>`, which `t` has no element for; read it with `rich`, which takes what each tag becomes", message.tags()[0])),
        Some(_) => {}
      }
    }
    out
  }

  /// The keys of `default`'s catalog no use names. None when a use works its key out as the program runs, since that key may be any of them.
  pub(crate) fn unused(&self, default: &str, uses: &[Use], kept: &[String]) -> Option<Vec<String>> {
    if uses.iter().any(|used| used.key.is_none()) {
      return None;
    }
    let messages = self.tag_of(default).and_then(|tag| self.locales.get(tag))?;
    Some(messages.keys().filter(|key| !kept.contains(key) && !uses.iter().any(|used| used.key.as_ref() == Some(key))).cloned().collect())
  }
}

/// Where the build declares the application's messages for the type checker, relative to the application.
pub(crate) const TYPES_FILE: &str = "generated/messages.d.ts";

/// The module of the client that declares `Messages`, which [`TYPES_FILE`] adds the application's to.
const TYPES_MODULE: &str = "@snapfire/fsr/client/std";

impl Catalogs {
  /// The text of [`TYPES_FILE`]: each message of `default`'s catalog with the arguments it reads and the tags it holds, so `t` and `rich` are checked against the catalog. An argument read as text takes a string, a number, a boolean or a bigint, one read as a number takes a number or a bigint and one read as a date takes milliseconds, an ISO 8601 string or a `Date`.
  pub(crate) fn types(&self, default: &str) -> String {
    use snapfire_fsr_core::message::Reads;
    let mut out = format!("// Generated by fsr build from `{DIR}/`. Do not edit.\nexport {{}};\n\ndeclare module \"{TYPES_MODULE}\" {{\n  interface Messages {{\n");
    for (key, message) in self.tag_of(default).and_then(|tag| self.locales.get(tag)).into_iter().flatten() {
      let args: Vec<String> = message
        .args()
        .into_iter()
        .map(|(name, reads)| {
          let ty = match reads {
            Reads::Text => "string | number | boolean | bigint",
            Reads::Number => "number | bigint",
            Reads::Date => "number | string | Date",
          };
          format!("{}: {ty}", quoted_unless_identifier(&name))
        })
        .collect();
      let tags: Vec<String> = message.tags().iter().map(|tag| quoted(tag)).collect();
      out.push_str(&format!("    {}: {{ args: {{{}}}; tags: {} }};\n", quoted(key), if args.is_empty() { String::new() } else { format!(" {} ", args.join("; ")) }, if tags.is_empty() { "never".to_owned() } else { tags.join(" | ") }));
    }
    out.push_str("  }\n}\n");
    out
  }
}

/// `text` as a TypeScript string literal.
fn quoted(text: &str) -> String {
  format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn quoted_unless_identifier(name: &str) -> String {
  let identifier = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
  if identifier { name.to_owned() } else { quoted(name) }
}

/// Whether `app` holds a Vue or a Svelte component, whose calls [`uses`] does not read.
fn has_components(app: &Path) -> bool {
  fn any(dir: &Path) -> bool {
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|entry| {
      let path = entry.path();
      let name = entry.file_name().to_string_lossy().into_owned();
      match path.is_dir() {
        true => !NOT_SOURCES.contains(&name.as_str()) && any(&path),
        false => matches!(path.extension().and_then(|ext| ext.to_str()), Some("vue" | "svelte")),
      }
    })
  }
  any(app)
}

/// What a build does with the catalogs under `app`: the text of the file the host loads and of [`TYPES_FILE`], none when the application has no catalog, with what the build reports. `default` is the locale every other falls back to. `kept` are the keys the configuration reads, which no script names. `browser_files` are the files the browser loads, whose calls decide what a document carries.
pub(crate) fn compiled(app: &Path, default: &str, kept: &[String], browser_files: &[String], reach: &[(String, Vec<String>)]) -> Result<(Option<(String, String)>, Vec<String>), crate::BuildError> {
  let refuse = |lines: Vec<String>| crate::BuildError::Catalogs(lines.join("\n"));
  let dir = app.join(DIR);
  let mut first_form: Vec<PathBuf> = std::fs::read_dir(&dir).map(|entries| entries.filter_map(|entry| entry.ok().map(|entry| entry.path())).filter(|path| path.extension().is_some_and(|ext| ext == "toml")).collect()).unwrap_or_default();
  first_form.sort();
  if !first_form.is_empty() {
    return Err(refuse(first_form.iter().map(|file| format!("{}: a catalog is `<tag>.{EXTENSION}` holding ICU MessageFormat; `fsr migrate` rewrites this one", file.display())).collect()));
  }
  let catalogs = Catalogs::read(app).map_err(|refused| refuse(refused.iter().map(Refusal::to_string).collect()))?;
  if catalogs.locales.is_empty() {
    return Ok((None, Vec::new()));
  }
  if catalogs.tag_of(default).is_none() {
    return Err(refuse(vec![format!("{} has no catalog for `{default}`, the default locale, which every other locale falls back to; its file is `{default}.{EXTENSION}`", dir.display())]));
  }
  let uses = uses(app);
  let misused = catalogs.misused(default, &uses);
  if !misused.is_empty() {
    return Err(refuse(misused));
  }
  let needs = |tag: &str, ordinal: bool| snapfire_fsr_ir::std::intl::plural_categories(tag, ordinal).unwrap_or_default().iter().filter_map(|name| Category::from_name(name)).collect::<Vec<_>>();
  let mut lines: Vec<String> = catalogs.findings(default, &needs).into_iter().map(|finding| format!("{DIR}/{}.{EXTENSION} {}", finding.locale, finding.message)).collect();
  // A component in a language this scan does not read may name any key, so nothing is called unused beside one.
  let unread = has_components(app);
  if let (false, Some(unused)) = (unread, catalogs.unused(default, &uses, kept)) {
    if !unused.is_empty() {
      lines.push(format!("{DIR}/{}.{EXTENSION} holds {}, which no code names", catalogs.tag_of(default).unwrap_or(default), listed(&unused.iter().map(String::as_str).collect::<Vec<_>>())));
    }
  }
  let browser = carried(&uses, browser_files);
  let pages = pages(&uses, browser_files, reach);
  Ok((Some((catalogs.file(browser.as_ref(), Some(&pages)), catalogs.types(default))), lines))
}

/// Each plural a message holds at any depth: whether it is ordinal and the categories its cases name.
fn plurals(message: &Message) -> Vec<(bool, Vec<Category>)> {
  let mut out = Vec::new();
  let mut waiting = vec![message];
  while let Some(held) = waiting.pop() {
    for part in &held.0 {
      match part {
        Part::Plural { ordinal, cases, .. } => {
          out.push((*ordinal, cases.iter().filter_map(|(key, _)| match key {
            PluralKey::Category(category) => Some(*category),
            PluralKey::Exact(_) => None,
          }).collect()));
          waiting.extend(cases.iter().map(|(_, message)| message));
        }
        Part::Select { cases, .. } => waiting.extend(cases.iter().map(|(_, message)| message)),
        Part::Tag { children, .. } => waiting.push(children),
        Part::Text(_) | Part::Arg(_) | Part::Formatted { .. } | Part::Pound => {}
      }
    }
  }
  out
}

/// The strings under `value` by dotted key. Anything that is neither a mapping nor a string is handed to `refuse` under its key.
fn flatten(prefix: &str, value: &yaml_serde::Value, out: &mut Vec<(String, String)>, refuse: &mut dyn FnMut(&str, String)) {
  match value {
    yaml_serde::Value::Mapping(map) => {
      for (key, inner) in map {
        let yaml_serde::Value::String(key) = key else {
          refuse(prefix, format!("holds a key that is not a string, {}; quote it", written(key)));
          continue;
        };
        let full = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
        flatten(&full, inner, out, refuse);
      }
    }
    yaml_serde::Value::String(message) => out.push((prefix.to_owned(), message.clone())),
    yaml_serde::Value::Null => refuse(prefix, "is empty; a message is a string. A message that starts with `{` goes in quotes, since YAML reads a bare `{` as the start of a mapping".to_owned()),
    other => refuse(prefix, format!("is {}; a message is a string, so put it in quotes", written(other))),
  }
}

/// What a value that is not a message is, for a refusal.
fn written(value: &yaml_serde::Value) -> String {
  match value {
    yaml_serde::Value::Null => "empty".to_owned(),
    yaml_serde::Value::Bool(flag) => format!("the boolean `{flag}`"),
    yaml_serde::Value::Number(number) => format!("the number `{number}`"),
    yaml_serde::Value::Sequence(_) => "a list".to_owned(),
    yaml_serde::Value::Mapping(_) => "a mapping".to_owned(),
    yaml_serde::Value::String(_) => "a string".to_owned(),
    yaml_serde::Value::Tagged(_) => "a tagged value".to_owned(),
  }
}

/// `names` as a reader takes a list: each in backticks, the first six and how many more.
fn listed(names: &[&str]) -> String {
  let shown: Vec<String> = names.iter().take(6).map(|name| format!("`{name}`")).collect();
  match names.len() > shown.len() {
    true => format!("{} and {} more", shown.join(", "), names.len() - shown.len()),
    false => shown.join(", "),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn one(text: &str) -> Result<BTreeMap<String, Message>, Vec<Refusal>> {
    Catalogs::read_one(Path::new("locales/en.yaml"), text)
  }

  #[test]
  fn a_catalog_nests_namespaces_and_each_string_is_a_message() {
    let read = one("# The cart.\ncart:\n  empty: Your cart is empty\n  count: \"{count, plural, one {# item} other {# items}}\"\nhello: \"Hello {name}\"\n").unwrap();
    assert_eq!(read.keys().map(String::as_str).collect::<Vec<_>>(), ["cart.count", "cart.empty", "hello"]);
    assert!(read["cart.empty"].is_text());
    assert_eq!(read["hello"].args().len(), 1);
    assert!(one("").unwrap().is_empty());
  }

  #[test]
  fn what_is_not_a_message_is_refused_with_its_key() {
    let refused = one("ok: fine\nanswer: true\ncount: {n, plural}\nbad: \"{n, plural, one {a}}\"\nlist: [a, b]\n").unwrap_err();
    let said: Vec<String> = refused.iter().map(|refusal| refusal.to_string()).collect();
    assert!(said.iter().any(|line| line.contains("`answer`") && line.contains("the boolean `true`") && line.contains("put it in quotes")), "{said:#?}");
    assert!(said.iter().any(|line| line.contains("`count.n`") && line.contains("A message that starts with `{` goes in quotes")), "{said:#?}");
    assert!(said.iter().any(|line| line.contains("`bad`") && line.contains("hold no `other`")), "{said:#?}");
    assert!(said.iter().any(|line| line.contains("`list`") && line.contains("a list")), "{said:#?}");
    assert!(said.iter().all(|line| line.starts_with("locales/en.yaml: ")), "{said:#?}");
  }

  #[test]
  fn a_document_carries_the_keys_the_files_the_browser_loads_name() {
    let used = |file: &str, key: Option<&str>| Use { file: file.to_owned(), line: 1, call: "t", key: key.map(str::to_owned) };
    let uses = vec![used("routes/page.tsx", Some("page.save")), used("src/Cart.tsx", Some("cart.count")), used("routes/page.loader.ts", Some("server.only")), used("src/Pick.tsx", None)];
    let browser = |files: &[&str]| carried(&uses, &files.iter().map(|file| (*file).to_owned()).collect::<Vec<_>>());
    assert_eq!(browser(&["routes/page.island0.tsx", "src/Cart.tsx", "generated/islands.ts"]), Some(std::collections::BTreeSet::from(["cart.count".to_owned(), "page.save".to_owned()])));
    assert_eq!(browser(&["generated/islands.ts"]), Some(std::collections::BTreeSet::new()), "no browser code names a message");
    assert_eq!(browser(&["src/Pick.tsx"]), None, "a key worked out as the program runs may be any");
    assert_eq!(browser(&["src/Cart.tsx", "src/Card.svelte"]), None, "a Svelte component's calls are not read");
  }

  #[test]
  fn the_keys_are_cut_by_the_segment_whose_files_name_them() {
    let used = |file: &str, key: &str| Use { file: file.to_owned(), line: 1, call: "t", key: Some(key.to_owned()) };
    let uses = vec![used("routes/page.tsx", "page.save"), used("src/Cart.tsx", "cart.count"), used("src/Nav.tsx", "nav.home"), used("src/entry.ts", "entry.ready"), used("routes/page.loader.ts", "server.only")];
    let files: Vec<String> = ["routes/page.island0.tsx", "src/Cart.tsx", "src/Nav.tsx", "src/entry.ts"].iter().map(|file| (*file).to_owned()).collect();
    let reach = vec![
      ("routes/layout.tsx#default".to_owned(), vec!["routes/layout.tsx".to_owned(), "src/Nav.tsx".to_owned()]),
      ("routes/page.tsx#default".to_owned(), vec!["routes/page.tsx".to_owned(), "src/Cart.tsx".to_owned(), "src/server.ts".to_owned()]),
      ("routes/about/page.tsx#default".to_owned(), vec!["routes/about/page.tsx".to_owned()]),
    ];
    let cut = pages(&uses, &files, &reach);
    let set = |keys: &[&str]| keys.iter().map(|key| (*key).to_owned()).collect::<std::collections::BTreeSet<String>>();
    assert_eq!(cut.every, set(&["entry.ready"]), "a file no segment reaches is loaded by every page");
    assert_eq!(cut.segments, std::collections::BTreeMap::from([("routes/layout.tsx#default".to_owned(), set(&["nav.home"])), ("routes/page.tsx#default".to_owned(), set(&["cart.count", "page.save"]))]));
  }

  #[test]
  fn another_locale_is_held_against_the_default() {
    let mut catalogs = Catalogs::default();
    catalogs.locales.insert("en".to_owned(), one("title: Title\ncount: \"{count, plural, one {# item} other {# items}}\"\nhello: \"Hello {name}\"\n").unwrap());
    catalogs.locales.insert("uk-UA".to_owned(), one("count: \"{count, plural, one {# річ} other {# речей}}\"\nhello: \"Привіт {user}\"\nextra: Зайве\n").unwrap());
    let needs = |tag: &str, _ordinal: bool| match tag {
      "uk-UA" => vec![Category::One, Category::Few, Category::Many, Category::Other],
      _ => vec![Category::One, Category::Other],
    };
    let found: Vec<String> = catalogs.findings("en", &needs).into_iter().map(|finding| format!("{}: {}", finding.locale, finding.message)).collect();
    assert!(found.contains(&"uk-UA: has no `title`, so it shows the default locale's".to_owned()), "{found:#?}");
    assert!(found.contains(&"uk-UA: holds `extra`, which the default locale does not".to_owned()), "{found:#?}");
    assert!(found.iter().any(|line| line.starts_with("uk-UA: `hello` reads `user`")), "{found:#?}");
    assert!(found.iter().any(|line| line.starts_with("uk-UA: `count` has no case for `few`, `many`")), "{found:#?}");
    assert!(!found.iter().any(|line| line.starts_with("en:")), "{found:#?}");
    let file: serde_json::Value = serde_json::from_str(&catalogs.file(None, None)).unwrap();
    assert_eq!(file["locales"]["uk-UA"]["extra"], serde_json::json!("Зайве"));
    assert_eq!(file["locales"]["uk-UA"]["title"], serde_json::Value::Null, "the file holds each locale's own messages and the host lays them over the default's");
    assert_eq!(file["locales"]["en"]["hello"], serde_json::json!(["Hello ", ["a", "name"]]));
    assert_eq!(file["browser"], serde_json::Value::Null);
    let keys = std::collections::BTreeSet::from(["hello".to_owned()]);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&catalogs.file(Some(&keys), None)).unwrap()["browser"], serde_json::json!(["hello"]));
  }
}
