//! paraglide-js, rewritten onto FSR's catalogs and its `t`. Its message files, `messages/<tag>.json` in the inlang message format, become `app/locales/<tag>.yaml`: a message with variants is one ICU plural or select. `m.greeting({ name })` becomes `t("greeting", { name })`. It runs on the application as SvelteKit lays it out, before its files move, since the message files and the inlang project do not move with them.

use crate::catalogs::{from_json, is_tag, yaml, Read};
use crate::edit::Edits;
use crate::scan::{arguments, calls, imports, unquoted, Import};
use crate::{Pass, Report, Tree};

const CLIENT: &str = "@snapfire/fsr/client";
const CATALOGS: &str = "app/locales";
const SETTINGS: &str = "project.inlang/settings.json";

pub(crate) struct Paraglide;

fn is_messages(specifier: &str) -> bool {
  let specifier = specifier.strip_suffix(".js").unwrap_or(specifier);
  specifier.ends_with("paraglide/messages")
}

fn is_runtime(specifier: &str) -> bool {
  let specifier = specifier.strip_suffix(".js").unwrap_or(specifier);
  specifier.ends_with("paraglide/runtime")
}

/// What the inlang project says: the locale the messages were first written in and the pattern its message files are named by.
struct Project {
  base: Option<String>,
  pattern: String,
}

fn project(tree: &Tree) -> Project {
  let settings = tree.text(SETTINGS).and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok());
  let text = |name: &str| settings.as_ref().and_then(|held| held.get(name)).and_then(|value| value.as_str()).map(str::to_owned);
  let pattern = settings.as_ref().and_then(|held| held.get("plugin.inlang.messageFormat")).and_then(|plugin| plugin.get("pathPattern")).and_then(|pattern| match pattern {
    serde_json::Value::Array(all) => all.first().and_then(|first| first.as_str()),
    other => other.as_str(),
  });
  Project { base: text("baseLocale").or_else(|| text("sourceLanguageTag")), pattern: pattern.unwrap_or("./messages/{locale}.json").trim_start_matches("./").to_owned() }
}

/// Each message file the pattern names with its locale.
fn message_files(tree: &Tree, pattern: &str) -> Vec<(String, String)> {
  let Some((before, after)) = pattern.split_once("{locale}").or_else(|| pattern.split_once("{languageTag}")) else { return Vec::new() };
  tree.paths().filter_map(|path| path.strip_prefix(before)?.strip_suffix(after).filter(|tag| is_tag(tag)).map(|tag| (path.to_owned(), tag.to_owned()))).collect()
}

/// A message with variants as one ICU plural or select. `None` when it matches on more than one thing or has no variant for every other value.
fn variants(held: &serde_json::Value) -> Option<String> {
  let [selector] = held.get("selectors")?.as_array()?.as_slice() else { return None };
  let selector = selector.as_str()?;
  let declared = held.get("declarations").and_then(|all| all.as_array()).and_then(|all| {
    all.iter().filter_map(|one| one.as_str()).find_map(|one| {
      let (name, value) = one.strip_prefix("local ")?.split_once('=')?;
      let (input, function) = value.split_once(':')?;
      (name.trim() == selector).then(|| (input.trim().to_owned(), function.trim().to_owned()))
    })
  });
  let (input, kind) = match &declared {
    Some((input, function)) if function.starts_with("plural") && function.contains("ordinal") => (input.as_str(), "selectordinal"),
    Some((input, function)) if function.starts_with("plural") => (input.as_str(), "plural"),
    Some(_) => return None,
    None => (selector, "select"),
  };
  let mut cases = Vec::new();
  let mut other = false;
  for (pattern, text) in held.get("match")?.as_object()? {
    let value = pattern.strip_prefix(selector)?.strip_prefix('=')?;
    let case = match value {
      "*" | "other" => {
        other = true;
        "other".to_owned()
      }
      exact if kind != "select" && exact.chars().all(|c| c.is_ascii_digit()) => format!("={exact}"),
      named => named.to_owned(),
    };
    cases.push(format!("{case} {{{}}}", text.as_str()?));
  }
  other.then(|| format!("{{{input}, {kind}, {}}}", cases.join(" ")))
}

fn read(_: &str, value: &serde_json::Value) -> Read {
  const LEFT: &str = "has variants the pass does not read, so it was left out; write it as an ICU plural or select";
  match value {
    serde_json::Value::String(text) => Read::Message(text.clone(), Vec::new()),
    serde_json::Value::Array(all) => match all.as_slice() {
      [only] => variants(only).map_or(Read::Left(LEFT), |message| Read::Message(message, Vec::new())),
      _ => Read::Left(LEFT),
    },
    serde_json::Value::Object(held) if held.contains_key("match") => variants(value).map_or(Read::Left(LEFT), |message| Read::Message(message, Vec::new())),
    serde_json::Value::Object(_) => Read::Nested,
    _ => Read::Left("is not a message, so it was left out"),
  }
}

/// FSR's `t` for a message function called with `args`. `Err` says why the call was left.
fn translated(key: &str, args: &[String]) -> Result<String, &'static str> {
  let key = format!("\"{}\"", key.replace('\\', "\\\\").replace('"', "\\\""));
  match args {
    [] => Ok(format!("t({key})")),
    [inputs] if inputs == "{}" => Ok(format!("t({key})")),
    [inputs] => Ok(format!("t({key}, {inputs})")),
    _ => Err("it names a locale of its own, which FSR's `t` does not take: a message is read in the locale of the request"),
  }
}

/// Every use of the messages object `local` in `text`: where it stands, the message it names and its arguments when it is called.
fn uses(text: &str, local: &str) -> Vec<(std::ops::Range<usize>, String, Option<Vec<String>>)> {
  let mut out = Vec::new();
  let mut from = 0;
  while let Some(found) = text[from..].find(local) {
    let start = from + found;
    from = start + local.len();
    let before = text[..start].chars().next_back();
    if before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.')) {
      continue;
    }
    let rest = &text[from..];
    let (key, name_end) = if let Some(member) = rest.strip_prefix('.') {
      let len = member.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '$')).map(char::len_utf8).sum::<usize>();
      if len == 0 {
        continue;
      }
      (member[..len].to_owned(), from + 1 + len)
    } else if rest.starts_with('[') {
      let Some(close) = rest.find(']') else { continue };
      let Some(key) = unquoted(rest[1..close].trim()) else { continue };
      (key.to_owned(), from + close + 1)
    } else {
      continue;
    };
    match text[name_end..].starts_with('(').then(|| arguments(text, name_end)).flatten() {
      Some((end, args)) => {
        out.push((start..end, key, Some(args)));
        from = end;
      }
      None => {
        out.push((start..name_end, key, None));
        from = name_end;
      }
    }
  }
  out
}

fn rewritten(path: &str, text: &str, report: &mut Report) -> Option<String> {
  let found: Vec<Import> = imports(text, &|specifier| is_messages(specifier) || is_runtime(specifier));
  if found.is_empty() {
    return None;
  }
  let line_of = |at: usize| text[..at].matches('\n').count() + 1;
  let mut edits = Edits::default();
  let (mut reads, mut tags) = (false, false);
  let mut kept: Vec<Option<String>> = Vec::new();
  for import in &found {
    let line = line_of(import.range.start);
    if is_runtime(&import.specifier) {
      let mut mine = Vec::new();
      for (imported, local) in &import.named {
        let written_as = if imported == local { imported.clone() } else { format!("{imported} as {local}") };
        match imported.as_str() {
          "getLocale" | "languageTag" => {
            for (range, _) in calls(text, local) {
              edits.replace(range, "localeTag()");
              tags = true;
            }
          }
          "setLocale" | "setLanguageTag" => {
            report.note(path, line, format!("`{local}` changes the language. In FSR that is a link to the page under the other locale"));
            mine.push(written_as);
          }
          "locales" | "baseLocale" | "availableLanguageTags" | "sourceLanguageTag" => {
            report.note(path, line, format!("`{local}` names the application's locales, which a loader reads as `ctx.locales` and hands the page"));
            mine.push(written_as);
          }
          _ => {
            report.note(path, line, format!("`{imported}` writes or reads a locale in a URL. A link in FSR is the path it names, so write the locale's prefix into it"));
            mine.push(written_as);
          }
        }
      }
      kept.push((!mine.is_empty()).then(|| format!("import {{ {} }} from \"{}\";", mine.join(", "), import.specifier)));
      continue;
    }
    let mut whole = true;
    let objects: Vec<&str> = import.namespace.as_deref().into_iter().chain(import.named.iter().filter(|(imported, _)| imported == "m").map(|(_, local)| local.as_str())).collect();
    for local in &objects {
      for (range, key, args) in uses(text, local) {
        if found.iter().any(|import| import.range.contains(&range.start)) {
          continue;
        }
        let Some(args) = args else {
          report.note(path, line_of(range.start), format!("`{local}.{key}` is handed on as a function; where it is called, call `t(\"{key}\", inputs)` from `{CLIENT}`"));
          whole = false;
          continue;
        };
        match translated(&key, &args) {
          Ok(call) => {
            edits.replace(range, call);
            reads = true;
          }
          Err(why) => {
            report.note(path, line_of(range.start), format!("`{local}.{key}` was left for you: {why}"));
            whole = false;
          }
        }
      }
    }
    let mut mine: Vec<String> = Vec::new();
    for (imported, local) in import.named.iter().filter(|(imported, _)| imported != "m") {
      let mut all = true;
      for (range, args) in calls(text, local) {
        match translated(imported, &args) {
          Ok(call) => {
            edits.replace(range, call);
            reads = true;
          }
          Err(why) => {
            report.note(path, line_of(range.start), format!("`{local}` was left for you: {why}"));
            all = false;
          }
        }
      }
      if !all {
        mine.push(if imported == local { imported.clone() } else { format!("{imported} as {local}") });
      }
    }
    kept.push(match (whole, mine.is_empty()) {
      (true, true) => None,
      (false, _) => Some(text[import.range.clone()].trim().to_owned()),
      (true, false) => Some(format!("import {{ {} }} from \"{}\";", mine.join(", "), import.specifier)),
    });
  }
  for (at, (import, mine)) in found.iter().zip(&kept).enumerate() {
    let indent = &import.indent;
    let mut lines = String::new();
    if let Some(mine) = mine {
      lines.push_str(&format!("{indent}{mine}\n"));
    }
    if at == 0 {
      let client: Vec<&str> = [(reads, "t"), (tags, "localeTag")].iter().filter(|(needed, _)| *needed).map(|(_, name)| *name).collect();
      if !client.is_empty() {
        lines.push_str(&format!("{indent}import {{ {} }} from \"{CLIENT}\";\n", client.join(", ")));
      }
    }
    edits.replace(import.range.clone(), lines);
  }
  let out = edits.apply(text);
  (out != text).then_some(out)
}

impl Pass for Paraglide {
  fn name(&self) -> &'static str {
    "paraglide"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let files: Vec<String> = tree.paths().filter(|p| !p.contains("/paraglide/") && (p.ends_with(".svelte") || ((p.ends_with(".ts") || p.ends_with(".js")) && !p.ends_with(".d.ts")))).map(str::to_owned).collect();
    if !tree.contains(SETTINGS) && !files.iter().any(|path| tree.text(path).is_some_and(|text| text.contains("paraglide/messages"))) {
      return;
    }
    let project = project(tree);
    for (path, tag) in message_files(tree, &project.pattern) {
      let Some(serde_json::Value::Object(mut root)) = tree.text(&path).and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok()) else {
        report.note(&path, 0, "not read as a message file: it is not a JSON object of messages");
        continue;
      };
      root.remove("$schema");
      let catalog = format!("{CATALOGS}/{tag}.yaml");
      let entries = from_json("", &root, &catalog, &mut read, report);
      tree.insert(catalog, yaml(&entries).into_bytes());
      tree.remove(&path);
    }
    for path in files {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if let Some(moved) = rewritten(&path, &text, report) {
        tree.insert(path, moved);
      }
    }
    // What the paraglide compiler wrote, which nothing reads once every use is FSR's `t`.
    let reads = |tree: &Tree| tree.paths().filter(|p| !p.contains("/paraglide/")).any(|p| tree.text(p).is_some_and(|text| !imports(text, &|specifier| is_messages(specifier) || is_runtime(specifier)).is_empty()));
    if !reads(tree) {
      let compiled: Vec<String> = tree.paths().filter(|p| p.contains("/paraglide/")).map(str::to_owned).collect();
      for path in compiled {
        tree.remove(&path);
      }
    }
    crate::catalogs::declare(tree, report, project.base.as_deref());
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
    Paraglide.run(&mut tree, &mut report);
    (tree, report)
  }

  const PROJECT: &str = r#"{ "baseLocale": "en", "locales": ["en", "de"], "plugin.inlang.messageFormat": { "pathPattern": "./messages/{locale}.json" } }"#;
  const EN: &str = r#"{ "$schema": "https://inlang.com/schema/inlang-message-format", "greeting": "Hello {name}", "title": "The shelf", "books": [{ "declarations": ["input count", "local countPlural = count: plural"], "selectors": ["countPlural"], "match": { "countPlural=one": "{count} book", "countPlural=other": "{count} books" } }], "device": [{ "selectors": ["platform"], "match": { "platform=ios": "A phone", "platform=*": "A computer" } }] }"#;
  const DE: &str = r#"{ "greeting": "Hallo {name}", "title": "Das Regal", "books": [{ "declarations": ["input count", "local countPlural = count: plural"], "selectors": ["countPlural"], "match": { "countPlural=one": "{count} Buch", "countPlural=other": "{count} Bücher" } }], "device": [{ "selectors": ["platform"], "match": { "platform=ios": "Ein Telefon", "platform=*": "Ein Rechner" } }] }"#;

  #[test]
  fn message_files_become_catalogs_with_each_variant_message_one_plural_or_select() {
    let page = "<script>\n  import * as m from '$lib/paraglide/messages.js';\n</script>\n\n<h1>{m.title()}</h1>\n";
    let (tree, report) = run(&[("src/routes/+page.svelte", page), (SETTINGS, PROJECT), ("messages/en.json", EN), ("messages/de.json", DE), ("src/lib/paraglide/messages.js", "export const title = () => \"\";\n")]);
    assert_eq!(
      tree.text("app/locales/de.yaml").unwrap(),
      "greeting: \"Hallo {name}\"\ntitle: \"Das Regal\"\nbooks: \"{count, plural, one {{count} Buch} other {{count} Bücher}}\"\ndevice: \"{platform, select, ios {Ein Telefon} other {Ein Rechner}}\"\n"
    );
    assert!(!tree.contains("messages/de.json") && !tree.contains("src/lib/paraglide/messages.js"));
    assert_eq!(report.config, ["[locales]\nsupported = [\"en\", \"de\"]\ndefault = \"en\"\n"]);
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  #[test]
  fn each_message_function_is_fsrs_t() {
    let page = "<script lang=\"ts\">\n  import { m } from '$lib/paraglide/messages';\n  import { getLocale } from '$lib/paraglide/runtime';\n  let { count, name }: { count: number; name: string } = $props();\n</script>\n\n<h1 lang={getLocale()}>{m.title()}</h1>\n<p>{m.greeting({ name })} {m[\"books\"]({ count })}</p>\n";
    let (tree, report) = run(&[("src/routes/+page.svelte", page), (SETTINGS, PROJECT), ("messages/en.json", EN)]);
    assert_eq!(
      tree.text("src/routes/+page.svelte").unwrap(),
      "<script lang=\"ts\">\n  import { t, localeTag } from \"@snapfire/fsr/client\";\n  let { count, name }: { count: number; name: string } = $props();\n</script>\n\n<h1 lang={localeTag()}>{t(\"title\")}</h1>\n<p>{t(\"greeting\", { name })} {t(\"books\", { count })}</p>\n"
    );
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  #[test]
  fn what_the_pass_cannot_write_is_left_with_a_note() {
    let page = "<script>\n  import * as m from '$lib/paraglide/messages.js';\n  import { setLocale, localizeHref } from '$lib/paraglide/runtime';\n  const label = m.title;\n</script>\n\n<a href={localizeHref('/about')}>{m.greeting({ name: 'a' }, { locale: 'de' })}</a>\n<button onclick={() => setLocale('de')}>{label()}</button>\n";
    let (tree, report) = run(&[("src/routes/+page.svelte", page), (SETTINGS, PROJECT), ("messages/en.json", EN), ("src/lib/paraglide/messages.js", "export const title = () => \"\";\n")]);
    assert!(tree.text("src/routes/+page.svelte").unwrap().contains("import * as m from '$lib/paraglide/messages.js';"));
    assert!(tree.contains("src/lib/paraglide/messages.js"));
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    for expected in [
      "src/routes/+page.svelte:4: `m.title` is handed on as a function",
      "src/routes/+page.svelte:7: `m.greeting` was left for you: it names a locale of its own",
      "src/routes/+page.svelte:3: `setLocale` changes the language",
      "src/routes/+page.svelte:3: `localizeHref` writes or reads a locale in a URL",
    ] {
      assert!(notes.iter().any(|note| note.starts_with(expected)), "no note starting `{expected}` among {notes:#?}");
    }
  }
}
