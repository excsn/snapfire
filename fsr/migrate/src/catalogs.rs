//! A message catalog in FSR's first form rewritten as the one FSR reads now. The first form is TOML whose messages hold `{name}` placeholders and whose plurals are one key per category, `open.one` and `open.other`. The form read now is YAML whose messages are ICU MessageFormat.

use snapfire_fsr_core::message::Category;
use toml_edit::{DocumentMut, Item, TableLike, Value};

/// A converted catalog and what its reader should be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
  pub yaml: String,
  pub notes: Vec<String>,
}

/// One value of a catalog: a message as ICU MessageFormat or a namespace.
pub(crate) enum Node {
  Message(String),
  Table(Vec<Entry>),
}

/// One key of a catalog with the comments written above it.
pub(crate) struct Entry {
  pub(crate) key: String,
  pub(crate) comments: Vec<String>,
  pub(crate) node: Node,
}

/// `entries` as the text of a YAML catalog.
pub(crate) fn yaml(entries: &[Entry]) -> String {
  let mut out = String::new();
  write(entries, 0, &mut out);
  out
}

/// Whether `stem` is a locale tag as a message file is named: `en`, `pt-BR`, `zh_Hans_CN`.
pub(crate) fn is_tag(stem: &str) -> bool {
  let mut parts = stem.split(['-', '_']);
  let language = parts.next().unwrap_or_default();
  (2..=3).contains(&language.len()) && language.chars().all(|c| c.is_ascii_lowercase()) && parts.all(|part| (2..=8).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Each locale file with the locale it is named for: `<tag>.json` under a directory of `dirs` at any depth.
pub(crate) fn locale_files(tree: &crate::Tree, dirs: &[&str]) -> Vec<(String, String)> {
  tree
    .paths()
    .filter_map(|path| {
      let stem = path.rsplit('/').next()?.strip_suffix(".json")?;
      let under = path.split('/').rev().skip(1).any(|dir| dirs.contains(&dir));
      (is_tag(stem) && under).then(|| (path.to_owned(), stem.to_owned()))
    })
    .collect()
}

/// What a pass makes of one value of a JSON message file.
pub(crate) enum Read {
  /// A message as ICU MessageFormat, with what its reader should be told about it.
  Message(String, Vec<&'static str>),
  /// An object whose values are read in turn.
  Nested,
  /// Why the value is left out, as the rest of a sentence that starts with its key.
  Left(&'static str),
}

/// A JSON object of messages as catalog entries. `read` is handed each value with its whole key. A message FSR's reader refuses is written as it stood and noted.
pub(crate) fn from_json(prefix: &str, object: &serde_json::Map<String, serde_json::Value>, catalog: &str, read: &mut dyn FnMut(&str, &serde_json::Value) -> Read, report: &mut crate::Report) -> Vec<Entry> {
  let mut out = Vec::new();
  for (key, value) in object {
    let full = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
    let node = match (read(&full, value), value) {
      (Read::Nested, serde_json::Value::Object(inner)) => Node::Table(from_json(&full, inner, catalog, read, report)),
      (Read::Message(text, notes), _) => {
        for why in notes {
          report.note(catalog, 0, format!("`{full}`: {why}"));
        }
        if let Err(fault) = snapfire_fsr_core::message::Message::parse(&text) {
          report.note(catalog, 0, format!("`{full}` is not a message FSR reads: {fault}. It was written as it stood, so `fsr build` stops on it until it is rewritten"));
        }
        Node::Message(text)
      }
      (Read::Left(why), _) => {
        report.note(catalog, 0, format!("`{full}` {why}"));
        continue;
      }
      (Read::Nested, _) => continue,
    };
    out.push(Entry { key: key.clone(), comments: Vec::new(), node });
  }
  out
}

/// The string `key` is set to in `text`, a configuration file read as text: `key: "value"`.
pub(crate) fn setting<'t>(text: &'t str, key: &str) -> Option<&'t str> {
  let at = text.find(key)?;
  let after = text[at + key.len()..].trim_start().trim_start_matches(['"', '\'']).trim_start();
  let rest = after.strip_prefix(':')?.trim_start();
  let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
  rest[1..].split_once(quote).map(|(value, _)| value)
}

/// The default locale a pass declared in `[locales]`.
pub(crate) fn declared_default(report: &crate::Report) -> Option<String> {
  let table = report.config.iter().find(|table| table.starts_with("[locales]"))?;
  table.lines().find_map(|line| line.strip_prefix("default = \"")?.strip_suffix('"')).map(str::to_owned)
}

/// Declares every locale the tree holds a catalog for as `[locales]`: `default` when a catalog is named for it, else `en`, else the first. Nothing is declared when a pass already did or when one locale alone has a catalog. A route directory named for the locale, `[lang]`, is noted, since the host takes the locale off the path before it routes.
pub(crate) fn declare(tree: &crate::Tree, report: &mut crate::Report, default: Option<&str>) {
  if report.config.iter().any(|table| table.starts_with("[locales]")) {
    return;
  }
  let tags: Vec<&str> = tree.paths().filter_map(|path| path.strip_prefix("app/locales/")?.strip_suffix(".yaml")).filter(|tag| !tag.contains('/')).collect();
  if tags.len() < 2 {
    return;
  }
  let default = default.filter(|named| tags.contains(named)).or_else(|| tags.contains(&"en").then_some("en")).unwrap_or(tags[0]);
  let supported: Vec<String> = std::iter::once(default).chain(tags.iter().copied().filter(|tag| *tag != default)).map(|tag| format!("\"{tag}\"")).collect();
  report.config.push(format!("[locales]\nsupported = [{}]\ndefault = \"{default}\"\n", supported.join(", ")));
  let other = tags.iter().find(|tag| **tag != default).copied().unwrap_or(default);
  for name in ["locale", "lang", "lng", "language"] {
    let segment = format!("/[{name}]/");
    let Some(dir) = tree.paths().find_map(|path| path.find(&segment).filter(|_| path.contains("routes/")).map(|at| path[..at + segment.len() - 1].to_owned())) else { continue };
    report.note(&dir, 0, format!("`[{name}]` held the locale in the path. With `[locales]` declared FSR reads a supported locale from the front of the path itself and routes what follows, so `/{other}` asks for the page at `/` and no request for a locale reaches this directory. Move its files up one directory and read the locale with `useLocale()` in a component or `ctx.locale` in a loader"));
    break;
  }
}

/// `toml` as a YAML catalog of ICU messages that write what the first form wrote. A table whose keys are plural categories with an `other` among them becomes one plural over `count`. `called` says whether the application's code names a dotted key itself: a table one of whose category keys is called is a namespace and stays one.
pub fn icu_catalog(toml: &str, called: &dyn Fn(&str) -> bool) -> Result<Converted, String> {
  let document = toml.parse::<DocumentMut>().map_err(|e| e.to_string())?;
  let mut notes = Vec::new();
  let entries = table("", document.as_table(), called, &mut notes)?;
  Ok(Converted { yaml: yaml(&entries), notes })
}

fn table(prefix: &str, held: &dyn TableLike, called: &dyn Fn(&str) -> bool, notes: &mut Vec<String>) -> Result<Vec<Entry>, String> {
  let mut entries = Vec::new();
  for (key, item) in held.iter() {
    let full = if prefix.is_empty() { key.to_owned() } else { format!("{prefix}.{key}") };
    let mut comments = held.get_key_value(key).map(|(key, _)| comments_of(key.leaf_decor().prefix().and_then(|raw| raw.as_str()))).unwrap_or_default();
    if let Some(table) = item.as_table() {
      comments.extend(comments_of(table.decor().prefix().and_then(|raw| raw.as_str())));
    }
    let node = match item {
      Item::Value(Value::String(text)) => Node::Message(message(text.value(), Within::Message)),
      Item::Value(Value::Integer(number)) => Node::Message(number.value().to_string()),
      Item::Value(Value::Float(number)) => Node::Message(number.value().to_string()),
      Item::Value(Value::Boolean(flag)) => Node::Message(flag.value().to_string()),
      other => match other.as_table_like() {
        Some(inner) => match forms(inner) {
          Some(forms) if forms.iter().any(|(category, _)| called(&format!("{full}.{}", category.name()))) => {
            notes.push(format!("`{full}` holds one key per plural category and the code calls one of them by name, so it is kept as a namespace"));
            Node::Table(table(&full, inner, called, notes)?)
          }
          Some(forms) => {
            if !forms.iter().any(|(category, _)| *category == Category::Other) {
              notes.push(format!("`{full}` had no `other` form, so a count no form took wrote the key; its `other` case writes the key still. Give it the text it should have"));
            }
            // A comment above `key.one = ...` is held by the last key of that line.
            for (form, _) in inner.iter() {
              comments.extend(inner.get_key_value(form).map(|(key, _)| comments_of(key.leaf_decor().prefix().and_then(|raw| raw.as_str()))).unwrap_or_default());
            }
            Node::Message(plural(&full, &forms))
          }
          None => Node::Table(table(&full, inner, called, notes)?),
        },
        None => return Err(format!("`{full}` is {}; a message is a string", other.type_name())),
      },
    };
    entries.push(Entry { key: key.to_owned(), comments, node });
  }
  Ok(entries)
}

/// The text of each `#` line in what stands before a key or a table's header.
fn comments_of(decor: Option<&str>) -> Vec<String> {
  decor.unwrap_or_default().lines().filter_map(|line| line.trim().strip_prefix('#')).map(|text| text.trim().to_owned()).collect()
}

/// The plural forms a table holds, when every key is a plural category and every value a string. None for a namespace.
fn forms(held: &dyn TableLike) -> Option<Vec<(Category, String)>> {
  let forms: Vec<(Category, String)> = held.iter().map(|(key, item)| Some((Category::from_name(key)?, item.as_str()?.to_owned()))).collect::<Option<_>>()?;
  (!forms.is_empty()).then_some(forms)
}

/// One ICU plural over `count` whose cases write what each form wrote. `{count}` stays `{count}`, which writes the number bare as the first form did, where `#` would group its digits.
fn plural(key: &str, forms: &[(Category, String)]) -> String {
  let mut out = String::from("{count, plural,");
  for (category, text) in forms {
    out.push_str(&format!(" {} {{{}}}", category.name(), message(text, Within::Case)));
  }
  if !forms.iter().any(|(category, _)| *category == Category::Other) {
    out.push_str(&format!(" other {{{}}}", message(key, Within::Case)));
  }
  out.push('}');
  out
}

#[derive(Clone, Copy, PartialEq)]
enum Within {
  Message,
  /// A case of a plural, where `#` is the number and the text ends at a `}`.
  Case,
}

/// `text` of the first form as ICU MessageFormat that writes the same: a `{name}` placeholder stays one and every other character ICU reads as syntax is quoted.
fn message(text: &str, within: Within) -> String {
  let chars: Vec<char> = text.chars().collect();
  let placeholder = |at: usize| -> Option<usize> {
    let close = chars[at + 1..].iter().position(|c| *c == '}')? + at + 1;
    (close > at + 1 && chars[at + 1..close].iter().all(|c| c.is_alphanumeric() || *c == '_')).then_some(close)
  };
  let syntax = |at: usize| -> bool {
    match chars[at] {
      '{' | '}' => true,
      '#' => within == Within::Case,
      '<' => chars.get(at + 1).is_some_and(|next| next.is_ascii_alphabetic() || *next == '/'),
      _ => false,
    }
  };
  let mut out = String::new();
  let mut quoted = false;
  let mut at = 0;
  while at < chars.len() {
    let c = chars[at];
    if c == '{' {
      if let Some(close) = placeholder(at) {
        if quoted {
          out.push('\'');
          quoted = false;
        }
        out.extend(&chars[at..=close]);
        at = close + 1;
        continue;
      }
    }
    if c == '\'' {
      let next = chars.get(at + 1).copied().or((within == Within::Case).then_some('}'));
      let read_as_quote = next.is_some_and(|next| matches!(next, '\'' | '{' | '}' | '<' | '>') || (next == '#' && within == Within::Case));
      out.push_str(if quoted || read_as_quote { "''" } else { "'" });
    } else if syntax(at) {
      if !quoted {
        out.push('\'');
        quoted = true;
      }
      out.push(c);
    } else {
      if quoted {
        out.push('\'');
        quoted = false;
      }
      out.push(c);
    }
    at += 1;
  }
  if quoted {
    out.push('\'');
  }
  out
}

fn write(entries: &[Entry], depth: usize, out: &mut String) {
  let indent = "  ".repeat(depth);
  for (at, entry) in entries.iter().enumerate() {
    if depth == 0 && at > 0 && matches!(entry.node, Node::Table(_)) {
      out.push('\n');
    }
    for comment in &entry.comments {
      out.push_str(&format!("{indent}#{}{comment}\n", if comment.is_empty() { "" } else { " " }));
    }
    match &entry.node {
      Node::Message(text) => out.push_str(&format!("{indent}{}: {}\n", key(&entry.key), scalar(text))),
      Node::Table(inner) => {
        out.push_str(&format!("{indent}{}:\n", key(&entry.key)));
        write(inner, depth + 1, out);
      }
    }
  }
}

/// A mapping key, bare when YAML reads the bare word as that string.
fn key(name: &str) -> String {
  let bare = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
  let word = matches!(name.to_ascii_lowercase().as_str(), "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "y" | "n");
  if bare && !word { name.to_owned() } else { scalar(name) }
}

/// `text` as a YAML double-quoted scalar, which reads as a string whatever it holds.
fn scalar(text: &str) -> String {
  let mut out = String::with_capacity(text.len() + 2);
  out.push('"');
  for c in text.chars() {
    match c {
      '"' => out.push_str("\\\""),
      '\\' => out.push_str("\\\\"),
      '\n' => out.push_str("\\n"),
      '\r' => out.push_str("\\r"),
      '\t' => out.push_str("\\t"),
      '\u{85}' => out.push_str("\\N"),
      '\u{2028}' => out.push_str("\\L"),
      '\u{2029}' => out.push_str("\\P"),
      '\u{feff}' => out.push_str("\\uFEFF"),
      c if (c as u32) < 0x20 || c == '\u{7f}' => out.push_str(&format!("\\x{:02X}", c as u32)),
      c => out.push(c),
    }
  }
  out.push('"');
  out
}

#[cfg(test)]
mod tests {
  use super::*;
  use snapfire_fsr_core::message::Message;

  fn uncalled(_: &str) -> bool {
    false
  }

  #[test]
  fn tables_nest_and_plural_keys_fold_into_one_plural() {
    let converted = icu_catalog("# The header.\n[header]\nagents = \"Agents\"\n# How many are open.\nopen_label.one = \"{count} open alert\"\nopen_label.other = \"{count} open alerts\"\n\n[meta]\nagent = \"{name}\"\n", &uncalled).unwrap();
    assert_eq!(converted.yaml, "# The header.\nheader:\n  agents: \"Agents\"\n  # How many are open.\n  open_label: \"{count, plural, one {{count} open alert} other {{count} open alerts}}\"\n\nmeta:\n  agent: \"{name}\"\n");
    assert!(converted.notes.is_empty(), "{:?}", converted.notes);
  }

  #[test]
  fn a_table_of_categories_the_code_calls_by_name_stays_a_namespace() {
    let toml = "[size]\none = \"Single\"\nother = \"Other\"\n";
    let converted = icu_catalog(toml, &|key| key == "size.one").unwrap();
    assert_eq!(converted.yaml, "size:\n  one: \"Single\"\n  other: \"Other\"\n");
    assert!(converted.notes[0].contains("`size`"), "{:?}", converted.notes);
    assert_eq!(icu_catalog(toml, &uncalled).unwrap().yaml, "size: \"{count, plural, one {Single} other {Other}}\"\n");
  }

  #[test]
  fn a_plural_with_no_other_form_writes_the_key_as_it_did() {
    let converted = icu_catalog("[cart]\nitems.one = \"one item\"\n", &uncalled).unwrap();
    assert_eq!(converted.yaml, "cart:\n  items: \"{count, plural, one {one item} other {cart.items}}\"\n");
    assert!(converted.notes[0].contains("`cart.items` had no `other` form"), "{:?}", converted.notes);
  }

  #[test]
  fn what_icu_reads_as_syntax_is_quoted_and_the_message_writes_what_it_wrote() {
    for (first, icu, written) in [
      ("l'heure d'été", "l'heure d'été", "l'heure d'été"),
      ("it''s", "it'''s", "it''s"),
      ("a {b c} d", "a '{'b c'}' d", "a {b c} d"),
      ("{}", "'{}'", "{}"),
      ("l'{name}", "l''{name}", "l'{name}"),
      ("'{x y}'", "'''{'x y'}'''", "'{x y}'"),
      ("see <b>this</b>", "see '<'b>this'<'/b>", "see <b>this</b>"),
      ("1 < 2 # three", "1 < 2 # three", "1 < 2 # three"),
      ("{' {a}", "'{''' {a}", "{' {a}"),
    ] {
      assert_eq!(message(first, Within::Message), icu, "`{first}`");
      let read = Message::parse(icu).unwrap_or_else(|fault| panic!("`{icu}`: {fault}"));
      let text: String = read.0.iter().map(|part| match part {
        snapfire_fsr_core::message::Part::Text(text) => text.clone(),
        snapfire_fsr_core::message::Part::Arg(name) => format!("{{{name}}}"),
        other => panic!("`{icu}` holds {other:?}"),
      }).collect();
      assert_eq!(text, written, "`{icu}`");
    }
    assert_eq!(message("# of {count}'", Within::Case), "'#' of {count}''");
    assert!(Message::parse("{count, plural, other {'#' of {count}''}}").is_ok());
  }

  #[test]
  fn the_layout_pass_converts_each_catalog_and_takes_the_toml_file_out() {
    let mut tree = crate::Tree::new();
    tree.insert("app/locales/en.toml", "[cart]\nitems.one = \"{count} item\"\nitems.other = \"{count} items\"\n[size]\none = \"Single\"\nother = \"Other\"\n");
    tree.insert("app/routes/page.tsx", "import { t } from \"@snapfire/fsr/client\";\nexport default function Page() { return <p>{t(\"size.one\")}</p>; }\n");
    assert!(crate::is_old_layout(&tree));
    let (out, report) = crate::relayout(&tree, &[]);
    assert!(!out.contains("app/locales/en.toml"));
    assert_eq!(out.text("app/locales/en.yaml"), Some("cart:\n  items: \"{count, plural, one {{count} item} other {{count} items}}\"\n\nsize:\n  one: \"Single\"\n  other: \"Other\"\n"));
    assert!(report.notes.iter().any(|note| note.file == "app/locales/en.yaml" && note.message.contains("`size`")), "{:?}", report.notes);
  }

  #[test]
  fn a_value_is_always_a_quoted_string_and_a_key_is_quoted_when_yaml_would_read_it_otherwise() {
    let converted = icu_catalog("yes = \"Yes\"\n\"a.b\" = \"dotted\"\nline = \"one\\ntwo \\\"quoted\\\" \\\\\"\ncount = 3\n", &uncalled).unwrap();
    assert_eq!(converted.yaml, "\"yes\": \"Yes\"\n\"a.b\": \"dotted\"\nline: \"one\\ntwo \\\"quoted\\\" \\\\\"\ncount: \"3\"\n");
    assert!(icu_catalog("list = [1, 2]\n", &uncalled).unwrap_err().contains("`list` is array"));
  }
}
