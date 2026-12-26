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

  /// The text of the file the host loads: each locale's tag to its own messages by dotted key, each in the form a message is sent in. The host lays each locale over the default's.
  pub(crate) fn file(&self) -> String {
    let whole: serde_json::Map<String, serde_json::Value> = self.locales.iter().map(|(tag, messages)| (tag.clone(), serde_json::Value::Object(messages.iter().map(|(key, message)| (key.clone(), message.to_wire())).collect()))).collect();
    serde_json::to_string(&whole).expect("a message table serialises") + "\n"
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

/// What a build does with the catalogs under `app`: the text of the file the host loads and of [`TYPES_FILE`], none when the application has no catalog, with what the build reports. `default` is the locale every other falls back to.
pub(crate) fn compiled(app: &Path, default: &str) -> Result<(Option<(String, String)>, Vec<String>), crate::BuildError> {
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
  let needs = |tag: &str, ordinal: bool| snapfire_fsr_ir::std::intl::plural_categories(tag, ordinal).unwrap_or_default().iter().filter_map(|name| Category::from_name(name)).collect::<Vec<_>>();
  let lines = catalogs.findings(default, &needs).into_iter().map(|finding| format!("{DIR}/{}.{EXTENSION} {}", finding.locale, finding.message)).collect();
  Ok((Some((catalogs.file(), catalogs.types(default))), lines))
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
    let file: serde_json::Value = serde_json::from_str(&catalogs.file()).unwrap();
    assert_eq!(file["uk-UA"]["extra"], serde_json::json!("Зайве"));
    assert_eq!(file["uk-UA"]["title"], serde_json::Value::Null, "the file holds each locale's own messages and the host lays them over the default's");
    assert_eq!(file["en"]["hello"], serde_json::json!(["Hello ", ["a", "name"]]));
  }
}
