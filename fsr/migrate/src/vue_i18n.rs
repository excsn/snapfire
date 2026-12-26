//! vue-i18n, which Nuxt's i18n module wraps, rewritten onto FSR's catalogs and its `t`. It runs on the application as Nuxt lays it out, before its files move, since the locale files and `nuxt.config` do not move with them. The JSON locale files become `app/locales/<tag>.yaml` in ICU MessageFormat: a message written as `one | many` is one plural. `$t("key")` in a template and `t("key")` from `useI18n()` in a script both become FSR's `t`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use snapfire_fsr_core::message::Message;

use crate::catalogs::{yaml, Entry, Node};
use crate::edit::Edits;
use crate::relocate::script_blocks;
use crate::{Pass, Report, Tree};

const CLIENT: &str = "@snapfire/fsr/client";
const CATALOGS: &str = "app/locales";

/// The directories a vue-i18n application keeps its locale files under.
const LOCALE_DIRS: [&str; 5] = ["locales", "lang", "i18n", "translations", "messages"];

pub(crate) struct VueI18n;

pub(crate) fn is_tag(stem: &str) -> bool {
  let mut parts = stem.split(['-', '_']);
  let language = parts.next().unwrap_or_default();
  (2..=3).contains(&language.len()) && language.chars().all(|c| c.is_ascii_lowercase()) && parts.all(|part| (2..=8).contains(&part.len()) && part.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Each call of `name` in `text`: the range of the whole call and the text of each argument. A call whose parentheses do not close is left out.
pub(crate) fn calls(text: &str, name: &str) -> Vec<(Range<usize>, Vec<String>)> {
  let mut out = Vec::new();
  let mut from = 0;
  while let Some(found) = text[from..].find(name) {
    let start = from + found;
    let open = start + name.len();
    from = open;
    let before = text[..start].chars().next_back();
    let named = before.is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '$' | '.')));
    if !named || !text[open..].starts_with('(') {
      continue;
    }
    let Some((end, args)) = arguments(text, open) else { continue };
    out.push((start..end, args));
    from = end;
  }
  out
}

/// The arguments of the call whose `(` is at `open`: where the call ends and each argument's text.
pub(crate) fn arguments(text: &str, open: usize) -> Option<(usize, Vec<String>)> {
  let bytes = text.as_bytes();
  let mut args = Vec::new();
  let mut depth = 0usize;
  let mut quote: Option<u8> = None;
  let mut from = open + 1;
  let mut at = open;
  while at < bytes.len() {
    let c = bytes[at];
    match quote {
      Some(q) => {
        if c == b'\\' {
          at += 1;
        } else if c == q {
          quote = None;
        }
      }
      None => match c {
        b'\'' | b'"' | b'`' => quote = Some(c),
        b'(' | b'[' | b'{' => depth += 1,
        b')' | b']' | b'}' => {
          depth -= 1;
          if depth == 0 {
            let last = text[from..at].trim();
            if !last.is_empty() {
              args.push(last.to_owned());
            }
            return Some((at + 1, args));
          }
        }
        b',' if depth == 1 => {
          args.push(text[from..at].trim().to_owned());
          from = at + 1;
        }
        _ => {}
      },
    }
    at += 1;
  }
  None
}

/// A vue-i18n message as ICU MessageFormat. `one | many` is one plural on `count`, a list argument, `{0}`, takes a name and a literal, `{'@'}`, is its text. The second answer says what the text held that has no ICU form.
fn message(text: &str) -> (String, bool, Vec<&'static str>) {
  let mut left = Vec::new();
  if text.contains("@:") || text.contains("@.") {
    left.push("it links to another message with `@:key`, which ICU has no form for; write that message's text here");
  }
  let mut cases: Vec<String> = vec![String::new()];
  let chars: Vec<char> = text.chars().collect();
  let mut at = 0;
  while at < chars.len() {
    let c = chars[at];
    match c {
      '{' => {
        let Some(end) = (at + 1..chars.len()).find(|i| chars[*i] == '}') else {
          cases.last_mut().expect("a case").push_str("'{'");
          at += 1;
          continue;
        };
        let inner: String = chars[at + 1..end].iter().collect();
        let inner = inner.trim();
        let held = cases.last_mut().expect("a case");
        match inner.strip_prefix('\'').and_then(|rest| rest.strip_suffix('\'')) {
          Some(literal) => held.push_str(&literal.replace('{', "'{'").replace('}', "'}'")),
          None if inner.chars().all(|c| c.is_ascii_digit()) && !inner.is_empty() => held.push_str(&format!("{{arg{inner}}}")),
          None => held.push_str(&format!("{{{inner}}}")),
        }
        at = end + 1;
      }
      '}' => {
        cases.last_mut().expect("a case").push_str("'}'");
        at += 1;
      }
      '|' => {
        cases.push(String::new());
        at += 1;
      }
      '\'' if chars.get(at + 1).is_some_and(|next| matches!(next, '{' | '}' | '<' | '>')) => {
        cases.last_mut().expect("a case").push_str("''");
        at += 1;
      }
      other => {
        cases.last_mut().expect("a case").push(other);
        at += 1;
      }
    }
  }
  if cases.len() == 1 {
    return (cases.pop().expect("one case"), false, left);
  }
  let counted = |case: &str| case.trim().replace("{count}", "#").replace("{n}", "#");
  let names: &[&str] = match cases.len() {
    2 => &["one", "other"],
    3 => &["=0", "one", "other"],
    _ => {
      left.push("it has more plural forms than `none | one | many`, which follow a rule of the application's own; write it as an ICU plural");
      return (text.to_owned(), false, left);
    }
  };
  let body: Vec<String> = names.iter().zip(&cases).map(|(name, case)| format!("{name} {{{}}}", counted(case))).collect();
  (format!("{{count, plural, {}}}", body.join(" ")), true, left)
}

fn entries(prefix: &str, object: &serde_json::Map<String, serde_json::Value>, catalog: &str, plurals: &mut BTreeSet<String>, report: &mut Report) -> Vec<Entry> {
  let mut out = Vec::new();
  for (key, value) in object {
    let full = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
    let node = match value {
      serde_json::Value::Object(inner) => Node::Table(entries(&full, inner, catalog, plurals, report)),
      serde_json::Value::String(text) => {
        let (text, plural, left) = message(text);
        if plural {
          plurals.insert(full.clone());
        }
        for why in left {
          report.note(catalog, 0, format!("`{full}`: {why}"));
        }
        if let Err(fault) = Message::parse(&text) {
          report.note(catalog, 0, format!("`{full}` is not a message FSR reads: {fault}. It was written as it stood, so `fsr build` stops on it until it is rewritten"));
        }
        Node::Message(text)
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

/// Each locale file with the locale it is named for: `<tag>.json` under a directory of [`LOCALE_DIRS`] at any depth.
pub(crate) fn locale_files(tree: &Tree, dirs: &[&str]) -> Vec<(String, String)> {
  tree
    .paths()
    .filter_map(|path| {
      let stem = path.rsplit('/').next()?.strip_suffix(".json")?;
      let under = path.split('/').rev().skip(1).any(|dir| dirs.contains(&dir));
      (is_tag(stem) && under).then(|| (path.to_owned(), stem.to_owned()))
    })
    .collect()
}

/// Writes every locale file as a catalog and answers the keys whose messages are plurals.
fn catalogs(tree: &mut Tree, report: &mut Report) -> BTreeSet<String> {
  let mut plurals = BTreeSet::new();
  let mut merged: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
  for (path, tag) in locale_files(tree, &LOCALE_DIRS) {
    let Some(serde_json::Value::Object(root)) = tree.text(&path).and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok()) else {
      report.note(&path, 0, "not read as a locale file: it is not a JSON object of messages");
      continue;
    };
    let catalog = format!("{CATALOGS}/{tag}.yaml");
    merged.entry(tag).or_default().extend(entries("", &root, &catalog, &mut plurals, report));
    tree.remove(&path);
  }
  for (tag, entries) in merged {
    tree.insert(format!("{CATALOGS}/{tag}.yaml"), yaml(&entries).into_bytes());
  }
  plurals
}

/// A string argument's text without its quotes.
fn unquoted(arg: &str) -> Option<&str> {
  let quote = arg.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
  arg[1..].strip_suffix(quote).filter(|inner| !inner.contains(quote) && !inner.contains("${"))
}

/// The arguments of FSR's `t` for a call of vue-i18n's: a count becomes `{ count }`. `Err` says why the call was left.
fn translated(args: &[String], counts: bool, plurals: &BTreeSet<String>) -> Result<String, &'static str> {
  let [key, rest @ ..] = args else { return Err("it names no key") };
  let plural = counts || unquoted(key).is_some_and(|key| plurals.contains(key));
  match rest {
    [] => Ok(format!("t({key})")),
    [values] if values.starts_with('{') => Ok(format!("t({key}, {values})")),
    [default] if unquoted(default).is_some() => Ok(format!("t({key})")),
    [list] if list.starts_with('[') => Err("it hands the message a list, which FSR's `t` takes by name"),
    [count] if plural => Ok(format!("t({key}, {{ count: {count} }})")),
    [values] => Ok(format!("t({key}, {values})")),
    [count, values] if plural && values.starts_with('{') => {
      let inner = values[1..values.len() - 1].trim();
      Ok(if inner.is_empty() { format!("t({key}, {{ count: {count} }})") } else { format!("t({key}, {{ count: {count}, {inner} }})") })
    }
    [count, values] if plural => Ok(format!("t({key}, {{ count: {count}, ...{values} }})")),
    _ => Err("it takes options FSR's `t` has no place for"),
  }
}

/// `text`, a component or a script, with every use of vue-i18n's translator written as FSR's `t`. Answers the text and whether `t` is now read. `script` is where a bare `t(` is the translator, the whole text for a script file.
fn rewritten(path: &str, text: &str, scripts: &[Range<usize>], plurals: &BTreeSet<String>, report: &mut Report) -> Option<(String, bool)> {
  let line_of = |at: usize| text[..at].matches('\n').count() + 1;
  let mut edits = Edits::default();
  let mut reads = false;
  for (name, counts) in [("this.$t", false), ("this.$tc", true), ("$t", false), ("$tc", true)] {
    for (range, args) in calls(text, name) {
      match translated(&args, counts, plurals) {
        Ok(call) => {
          edits.replace(range, call);
          reads = true;
        }
        Err(why) => {
          report.note(path, line_of(range.start), format!("`{name}` was left for you: {why}"));
        }
      }
    }
  }
  for name in ["$te", "$n", "$d", "$rt", "$tm"] {
    if let Some((range, _)) = calls(text, name).into_iter().next() {
      let instead = match name {
        "$n" => "a number is formatted with `new Intl.NumberFormat(localeTag(), options).format(value)`, `localeTag` from `@snapfire/fsr/client`",
        "$d" => "a date is formatted with `new Intl.DateTimeFormat(localeTag(), options).format(value)`, `localeTag` from `@snapfire/fsr/client`",
        _ => "a catalog's keys are checked when the application is built, so a key that is missing stops the build",
      };
      report.note(path, line_of(range.start), format!("`{name}` has no counterpart this pass writes; {instead}"));
    }
  }
  for block in scripts {
    let script = &text[block.clone()];
    let Some(hook) = script.find("useI18n(") else { continue };
    let line_start = script[..hook].rfind('\n').map_or(0, |at| at + 1);
    let line_end = script[hook..].find('\n').map_or(script.len(), |at| hook + at + 1);
    let declaration = &script[line_start..line_end];
    let names: Vec<&str> = declaration.split_once('{').and_then(|(_, rest)| rest.split_once('}')).map(|(names, _)| names.split(',').map(str::trim).filter(|name| !name.is_empty()).collect()).unwrap_or_default();
    let translator = names.iter().find_map(|name| match name.split_once(':') {
      Some(("t", local)) => Some(local.trim()),
      None if *name == "t" => Some("t"),
      _ => None,
    });
    let others: Vec<&str> = names.iter().copied().filter(|name| *name != "t" && !name.starts_with("t:")).collect();
    if translator != Some("t") || names.is_empty() {
      report.note(path, line_of(block.start + hook), "`useI18n()` is read in a way the pass does not follow, so it was left for you; FSR's `t` is imported from `@snapfire/fsr/client`");
      continue;
    }
    for (range, args) in calls(script, "t") {
      let within = block.start + range.start..block.start + range.end;
      match translated(&args, false, plurals) {
        Ok(call) => edits.replace(within, call),
        Err(why) => {
          report.note(path, line_of(within.start), format!("`t` was left for you: {why}"));
        }
      }
    }
    reads = true;
    if others.is_empty() {
      edits.replace(block.start + line_start..block.start + line_end, "");
    } else {
      report.note(path, line_of(block.start + hook), format!("`useI18n()` still hands this file {}; the locale is `useLocale()` from `@snapfire/fsr/client/vue` and a change of language is a link to the page under the other locale", others.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")));
      let indent: String = declaration.chars().take_while(|c| c.is_whitespace() && *c != '\n').collect();
      edits.replace(block.start + line_start..block.start + line_end, format!("{indent}const {{ {} }} = useI18n()\n", others.join(", ")));
    }
  }
  if text.contains("<i18n>") || text.contains("<i18n ") {
    report.note(path, 0, "its `<i18n>` block holds messages of this component alone, which the pass does not read; move them into `app/locales/<tag>.yaml` under a key of their own");
  }
  for name in ["useLocalePath", "useSwitchLocalePath", "NuxtLinkLocale", "localePath(", "switchLocalePath("] {
    if let Some(at) = text.find(name) {
      report.note(path, line_of(at), format!("`{}` writes a link's locale for you, which FSR does not: a link is the path it names, so write the locale's prefix into it, `useLocale()` from `@snapfire/fsr/client/vue` being the locale of the request", name.trim_end_matches('(')));
      break;
    }
  }
  if text.contains("<i18n-t") || text.contains("<I18nT") {
    report.note(path, 0, "`<i18n-t>` fills a message's places with elements. FSR's `rich(key, args, tags)` does that in a script; write the element with it");
  }
  let out = edits.apply(text);
  (out != text).then_some((out, reads))
}

/// `text` with `import { t } from "@snapfire/fsr/client"` in its setup script. A script file gets it at its top.
fn with_t(path: &str, text: &str) -> String {
  let line = format!("import {{ t }} from \"{CLIENT}\";");
  if text.contains(&line) {
    return text.to_owned();
  }
  if !path.ends_with(".vue") {
    return format!("{line}\n{text}");
  }
  let setup = text.match_indices("<script").find(|(at, _)| text[*at..].find('>').is_some_and(|end| text[*at..*at + end].contains("setup")));
  match setup {
    Some((at, _)) => {
      let start = at + text[at..].find('>').expect("checked") + 1;
      format!("{}\n{line}{}", &text[..start], &text[start..])
    }
    None => format!("<script setup lang=\"ts\">\n{line}\n</script>\n\n{text}"),
  }
}

impl Pass for VueI18n {
  fn name(&self) -> &'static str {
    "vue-i18n"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let files: Vec<String> = tree.paths().filter(|p| p.ends_with(".vue") || ((p.ends_with(".ts") || p.ends_with(".js")) && !p.ends_with(".d.ts"))).map(str::to_owned).collect();
    let uses = |text: &str| text.contains("$t(") || text.contains("$tc(") || text.contains("useI18n(");
    if !files.iter().any(|path| tree.text(path).is_some_and(uses)) {
      return;
    }
    let plurals = catalogs(tree, report);
    for path in files {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if !uses(&text) {
        continue;
      }
      let scripts = if path.ends_with(".vue") { script_blocks(&text) } else { vec![0..text.len()] };
      if let Some((moved, reads)) = rewritten(&path, &text, &scripts, &plurals, report) {
        tree.insert(path.clone(), if reads { with_t(&path, &moved) } else { moved });
      }
    }
    let default = tree.paths().filter(|path| path.rsplit('/').next().is_some_and(|name| name.starts_with("nuxt.config.") || name.starts_with("i18n.config."))).find_map(|path| crate::catalogs::setting(tree.text(path)?, "defaultLocale")).map(str::to_owned);
    crate::catalogs::declare(tree, report, default.as_deref());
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
    VueI18n.run(&mut tree, &mut report);
    (tree, report)
  }

  const EN: &str = r#"{ "nav": { "home": "Home", "hello": "Hello {name}", "pair": "{0} and {1}" }, "apples": "no apples | one apple | {count} apples", "cars": "car | cars", "mail": "write to us {'@'} support", "linked": "@:nav.home again" }"#;

  #[test]
  fn locale_files_become_icu_catalogs_with_each_pipe_plural_folded() {
    let page = "<template>\n  <p>{{ $t('nav.home') }}</p>\n</template>\n";
    let (tree, report) = run(&[("pages/index.vue", page), ("i18n/locales/en.json", EN)]);
    assert_eq!(
      tree.text("app/locales/en.yaml").unwrap(),
      "nav:\n  home: \"Home\"\n  hello: \"Hello {name}\"\n  pair: \"{arg0} and {arg1}\"\napples: \"{count, plural, =0 {no apples} one {one apple} other {# apples}}\"\ncars: \"{count, plural, one {car} other {cars}}\"\nmail: \"write to us @ support\"\nlinked: \"@:nav.home again\"\n"
    );
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(notes[0].starts_with("app/locales/en.yaml: `linked`: it links to another message with `@:key`"), "{notes:#?}");
  }

  #[test]
  fn each_use_in_a_template_and_a_script_is_fsrs_t() {
    let page = "<script setup lang=\"ts\">\nconst { t } = useI18n()\nconst props = defineProps<{ count: number; name: string }>()\nconst title = computed(() => t('nav.hello', { name: props.name }))\n</script>\n\n<template>\n  <h1 :title=\"$t('nav.home')\">{{ title }}</h1>\n  <p>{{ $t('apples', count) }} {{ $tc('cars', count, { name }) }} {{ $t('nav.home', 'Home') }}</p>\n</template>\n";
    let (tree, report) = run(&[("pages/index.vue", page), ("locales/en.json", EN)]);
    assert_eq!(
      tree.text("pages/index.vue").unwrap(),
      "<script setup lang=\"ts\">\nimport { t } from \"@snapfire/fsr/client\";\nconst props = defineProps<{ count: number; name: string }>()\nconst title = computed(() => t('nav.hello', { name: props.name }))\n</script>\n\n<template>\n  <h1 :title=\"t('nav.home')\">{{ title }}</h1>\n  <p>{{ t('apples', { count: count }) }} {{ t('cars', { count: count, name }) }} {{ t('nav.home') }}</p>\n</template>\n"
    );
    assert!(report.notes.iter().all(|note| note.message.contains("`linked`")), "{:?}", report.notes);
  }

  #[test]
  fn what_the_pass_cannot_write_is_left_with_a_note() {
    let page = "<script setup>\nconst { t, locale } = useI18n()\n</script>\n\n<template>\n  <p :lang=\"locale\">{{ $t('nav.pair', ['a', 'b']) }} {{ $n(total, 'currency') }}</p>\n  <i18n-t keypath=\"nav.hello\" tag=\"p\"><template #name><b>x</b></template></i18n-t>\n</template>\n";
    let (tree, report) = run(&[("pages/index.vue", page), ("locales/en.json", "{}")]);
    let moved = tree.text("pages/index.vue").unwrap();
    assert!(moved.contains("const { locale } = useI18n()\n") && moved.contains("$t('nav.pair', ['a', 'b'])"), "{moved}");
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    for expected in [
      "pages/index.vue:6: `$t` was left for you: it hands the message a list",
      "pages/index.vue:6: `$n` has no counterpart this pass writes",
      "pages/index.vue:2: `useI18n()` still hands this file `locale`",
      "pages/index.vue: `<i18n-t>` fills a message's places with elements",
    ] {
      assert!(notes.iter().any(|note| note.starts_with(expected)), "no note starting `{expected}` among {notes:#?}");
    }
  }
}
