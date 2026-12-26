//! svelte-i18n, rewritten onto FSR's catalogs and its `t`. Its messages are ICU MessageFormat already, so each JSON locale file becomes `app/locales/<tag>.yaml` as it stands. `$_("key", { values })` becomes `t("key", values)`. It runs on the application as SvelteKit lays it out, before its files move, since the locale files do not move with them.

use std::collections::BTreeMap;

use crate::catalogs::{from_json, locale_files, yaml, Entry, Read};
use crate::edit::Edits;
use crate::scan::{calls, imports, properties};
use crate::{Pass, Report, Tree};

const MODULE: &str = "svelte-i18n";
const CLIENT: &str = "@snapfire/fsr/client";
const ADAPTER: &str = "@snapfire/fsr/client/svelte";
const CATALOGS: &str = "app/locales";

/// The directories a svelte-i18n application keeps its locale files under.
const LOCALE_DIRS: [&str; 6] = ["locales", "lang", "langs", "i18n", "translations", "messages"];

/// What sets the library up, which FSR has no use for.
const SETUP: [&str; 6] = ["init", "register", "addMessages", "getLocaleFromNavigator", "getLocaleFromHostname", "dictionary"];

pub(crate) struct SvelteI18n;

/// FSR's `t` for a call of svelte-i18n's formatter: its `values` are the arguments and a `default` goes. `Err` says why the call was left.
fn translated(args: &[String]) -> Result<String, &'static str> {
  let (key, options) = match args {
    [] => return Err("it names no key"),
    [message] if message.starts_with('{') => {
      let held = properties(message).ok_or("its message is an object the pass does not read")?;
      let id = held.iter().find(|(name, _)| name == "id").map(|(_, value)| value.clone()).ok_or("its message has no `id`")?;
      (id, held.into_iter().filter(|(name, _)| name != "id").collect())
    }
    [key] => (key.clone(), Vec::new()),
    [key, options] => (key.clone(), properties(options).ok_or("its options are not an object written out")?),
    _ => return Err("it takes more than a key and its options"),
  };
  let mut values = None;
  for (name, value) in options {
    match name.as_str() {
      "values" => values = Some(value),
      "default" => {}
      "locale" => return Err("it names a locale of its own, which FSR's `t` does not take: a message is read in the locale of the request"),
      _ => return Err("it takes an option FSR's `t` has no place for"),
    }
  }
  Ok(match values {
    Some(values) => format!("t({key}, {values})"),
    None => format!("t({key})"),
  })
}

/// Whether `text` writes the store `name`: `name.set(`, `$name = ` or `bind:value={$name}`.
fn written(text: &str, name: &str) -> bool {
  let store = format!("${name}");
  let assigned = text.match_indices(&store).any(|(at, _)| {
    let after = text[at + store.len()..].trim_start();
    after.starts_with('=') && !after.starts_with("==")
  });
  let bound = text.match_indices(&format!("={{{store}}}")).any(|(at, _)| text[..at].rsplit(char::is_whitespace).next().is_some_and(|attribute| attribute.starts_with("bind:")));
  assigned || bound || text.contains(&format!("{name}.set(")) || text.contains(&format!("{name}.update("))
}

fn rewritten(path: &str, text: &str, report: &mut Report) -> Option<String> {
  let found = imports(text, &|specifier| specifier == MODULE);
  if found.is_empty() {
    return None;
  }
  let line_of = |at: usize| text[..at].matches('\n').count() + 1;
  let component = path.ends_with(".svelte");
  let mut edits = Edits::default();
  let (mut reads, mut locale, mut setup) = (false, None, false);
  let mut kept: Vec<Vec<String>> = Vec::new();
  for import in &found {
    let mut mine = Vec::new();
    for (imported, local) in &import.named {
      let written_as = if imported == local { imported.clone() } else { format!("{imported} as {local}") };
      let line = line_of(import.range.start);
      match imported.as_str() {
        "_" | "t" | "format" => {
          let store = format!("${local}");
          let mut whole = !text.contains(&format!("get({local})")) && !text.contains(&format!("unwrapFunctionStore({local})"));
          if !whole {
            report.note(path, line, format!("`{local}` is read outside a component here, with `get` or `unwrapFunctionStore`; FSR's `t` from `{CLIENT}` is a function to call as it is, so call it in their place"));
          }
          for (range, args) in calls(text, &store) {
            match translated(&args) {
              Ok(call) => {
                edits.replace(range, call);
                reads = true;
              }
              Err(why) => {
                report.note(path, line_of(range.start), format!("`{store}` was left for you: {why}"));
                whole = false;
              }
            }
          }
          if !whole {
            mine.push(written_as);
          }
        }
        "locale" if component && !written(text, local) => locale = Some(local.clone()),
        "locale" => {
          report.note(path, line, format!("`{local}` is set here. A change of language in FSR is a link to the page under the other locale. `useLocale()` from `{ADAPTER}` is a store of the request's locale"));
          mine.push(written_as);
        }
        "locales" => {
          report.note(path, line, format!("`{local}` lists the locales, which a loader reads as `ctx.locales` and hands the page"));
          mine.push(written_as);
        }
        "number" | "date" | "time" => {
          report.note(path, line, format!("`${local}` has no counterpart this pass writes; a number or a date is formatted with `Intl` and `localeTag()` from `{CLIENT}`"));
          mine.push(written_as);
        }
        "isLoading" | "waitLocale" => {
          report.note(path, line, format!("`{local}` waits for a locale's messages. FSR's catalogs are read before a page renders, so what waits for them can go"));
          mine.push(written_as);
        }
        name if SETUP.contains(&name) => {
          setup = true;
          mine.push(written_as);
        }
        _ => {
          report.note(path, line, format!("`{imported}` from svelte-i18n has no counterpart this pass writes, so it was left for you"));
          mine.push(written_as);
        }
      }
    }
    kept.push(mine);
  }
  if setup {
    report.note(path, 0, "it sets svelte-i18n up. FSR reads `app/locales/<tag>.yaml` itself and takes its locales from `[locales]` in the configuration, so the file and each import of it can go");
  }
  for (at, (import, mine)) in found.iter().zip(&kept).enumerate() {
    let indent = &import.indent;
    let mut lines = String::new();
    if !mine.is_empty() {
      lines.push_str(&format!("{indent}import {{ {} }} from \"{MODULE}\";\n", mine.join(", ")));
    }
    if at == 0 {
      if reads {
        lines.push_str(&format!("{indent}import {{ t }} from \"{CLIENT}\";\n"));
      }
      if let Some(local) = &locale {
        lines.push_str(&format!("{indent}import {{ useLocale }} from \"{ADAPTER}\";\n{indent}const {local} = useLocale();\n"));
      }
    }
    edits.replace(import.range.clone(), lines);
  }
  let out = edits.apply(text);
  (out != text).then_some(out)
}

/// Writes every locale file as a catalog. The messages are ICU MessageFormat as they stand.
fn catalogs(tree: &mut Tree, report: &mut Report) {
  let mut merged: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
  for (path, tag) in locale_files(tree, &LOCALE_DIRS) {
    let Some(serde_json::Value::Object(root)) = tree.text(&path).and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok()) else {
      report.note(&path, 0, "not read as a locale file: it is not a JSON object of messages");
      continue;
    };
    let catalog = format!("{CATALOGS}/{tag}.yaml");
    let mut read = |_: &str, value: &serde_json::Value| match value {
      serde_json::Value::Object(_) => Read::Nested,
      serde_json::Value::String(text) => Read::Message(text.clone(), Vec::new()),
      serde_json::Value::Number(number) => Read::Message(number.to_string(), Vec::new()),
      serde_json::Value::Bool(flag) => Read::Message(flag.to_string(), Vec::new()),
      serde_json::Value::Array(_) | serde_json::Value::Null => Read::Left("is a list or null, which a catalog does not hold, so it was left out; give each item a key of its own"),
    };
    merged.entry(tag).or_default().extend(from_json("", &root, &catalog, &mut read, report));
    tree.remove(&path);
  }
  for (tag, entries) in merged {
    tree.insert(format!("{CATALOGS}/{tag}.yaml"), yaml(&entries).into_bytes());
  }
}

impl Pass for SvelteI18n {
  fn name(&self) -> &'static str {
    "svelte-i18n"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    let files: Vec<String> = tree.paths().filter(|p| p.ends_with(".svelte") || ((p.ends_with(".ts") || p.ends_with(".js")) && !p.ends_with(".d.ts"))).map(str::to_owned).collect();
    if !files.iter().any(|path| tree.text(path).is_some_and(|text| text.contains(MODULE))) {
      return;
    }
    let fallback = files.iter().find_map(|path| crate::catalogs::setting(tree.text(path)?, "fallbackLocale")).map(str::to_owned);
    catalogs(tree, report);
    for path in files {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      if let Some(moved) = rewritten(&path, &text, report) {
        tree.insert(path, moved);
      }
    }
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
    SvelteI18n.run(&mut tree, &mut report);
    (tree, report)
  }

  const EN: &str = r#"{ "shelf": { "title": "The shelf", "books": "{n, plural, =0 {no books} one {# book} other {# books}}", "owner": "Kept by {name}" } }"#;
  const SV: &str = r#"{ "shelf": { "title": "Hyllan", "books": "{n, plural, =0 {inga böcker} one {# bok} other {# böcker}}", "owner": "Sköts av {name}" } }"#;
  const SETUP_FILE: &str = "import { init, register } from 'svelte-i18n';\n\nregister('en', () => import('./locales/en.json'));\nregister('sv', () => import('./locales/sv.json'));\ninit({ fallbackLocale: 'sv', initialLocale: 'en' });\n";

  #[test]
  fn locale_files_become_catalogs_and_their_locales_are_declared() {
    let page = "<script>\n  import { _ } from 'svelte-i18n';\n</script>\n\n<h1>{$_('shelf.title')}</h1>\n";
    let (tree, report) = run(&[("src/routes/+page.svelte", page), ("src/lib/i18n/index.js", SETUP_FILE), ("src/lib/i18n/locales/en.json", EN), ("src/lib/i18n/locales/sv.json", SV)]);
    assert_eq!(tree.text("app/locales/sv.yaml").unwrap(), "shelf:\n  title: \"Hyllan\"\n  books: \"{n, plural, =0 {inga böcker} one {# bok} other {# böcker}}\"\n  owner: \"Sköts av {name}\"\n");
    assert!(!tree.contains("src/lib/i18n/locales/sv.json"));
    assert_eq!(report.config, ["[locales]\nsupported = [\"sv\", \"en\"]\ndefault = \"sv\"\n"]);
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(notes[0].starts_with("src/lib/i18n/index.js: it sets svelte-i18n up"), "{notes:#?}");
  }

  #[test]
  fn each_use_in_a_component_is_fsrs_t() {
    let page = "<script lang=\"ts\">\n  import { _, locale } from 'svelte-i18n';\n  let { n, name }: { n: number; name: string } = $props();\n</script>\n\n<h1 lang={$locale}>{$_('shelf.title')}</h1>\n<p>{$_('shelf.books', { values: { n } })} {$_({ id: 'shelf.owner', values: { name }, default: 'Kept' })}</p>\n";
    let (tree, report) = run(&[("src/routes/+page.svelte", page), ("src/lib/locales/en.json", EN)]);
    assert_eq!(
      tree.text("src/routes/+page.svelte").unwrap(),
      "<script lang=\"ts\">\n  import { t } from \"@snapfire/fsr/client\";\n  import { useLocale } from \"@snapfire/fsr/client/svelte\";\n  const locale = useLocale();\n  let { n, name }: { n: number; name: string } = $props();\n</script>\n\n<h1 lang={$locale}>{t('shelf.title')}</h1>\n<p>{t('shelf.books', { n })} {t('shelf.owner', { name })}</p>\n"
    );
    assert!(report.notes.is_empty(), "{:?}", report.notes);
  }

  #[test]
  fn what_the_pass_cannot_write_is_left_with_a_note() {
    let page = "<script>\n  import { t, locale, number } from 'svelte-i18n';\n</script>\n\n<select bind:value={$locale}></select>\n<p>{$t('shelf.title', { locale: 'sv' })} {$number(3)}</p>\n";
    let (tree, report) = run(&[("src/routes/+page.svelte", page), ("src/lib/locales/en.json", EN)]);
    let moved = tree.text("src/routes/+page.svelte");
    assert!(moved.is_none_or(|text| text.contains("import { t, locale, number } from \"svelte-i18n\";") && text.contains("$t('shelf.title', { locale: 'sv' })")), "{moved:?}");
    let notes: Vec<String> = report.notes.iter().map(ToString::to_string).collect();
    for expected in ["src/routes/+page.svelte:6: `$t` was left for you: it names a locale of its own", "src/routes/+page.svelte:2: `locale` is set here", "src/routes/+page.svelte:2: `$number` has no counterpart this pass writes"] {
      assert!(notes.iter().any(|note| note.starts_with(expected)), "no note starting `{expected}` among {notes:#?}");
    }
  }
}
