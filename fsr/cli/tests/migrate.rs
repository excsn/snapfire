use std::path::{Path, PathBuf};

use snapfire_fsr_cli::migrate::run;

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn scratch() -> PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-migrate-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

fn write(root: &Path, files: &[(&str, &str)]) {
  for (name, text) in files {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
}

#[test]
fn a_next_app_becomes_a_project_whose_routes_are_its_own() {
  let dir = scratch();
  let from = dir.join("next");
  write(
    &from,
    &[
      ("package.json", r#"{ "dependencies": { "next": "15", "react": "19", "clsx": "^2" } }"#),
      ("app/layout.tsx", "import { Inter } from \"next/font/google\";\n\nconst inter = Inter({ subsets: [\"latin\"] });\n\nexport default function RootLayout({ children }) {\n  return (\n    <html lang=\"en\">\n      <body className={inter.className}>{children}</body>\n    </html>\n  );\n}\n"),
      ("app/page.tsx", "import Link from \"next/link\";\nimport clsx from \"clsx\";\n\nexport const metadata = { title: \"Home\" };\n\nexport default function Page() {\n  return <Link className={clsx(\"nav\")} href=\"/about\">About</Link>;\n}\n"),
      ("node_modules/next/index.js", "module.exports = {};\n"),
      (".next/cache/x", "built\n"),
    ],
  );
  let to = dir.join("fsr");
  let migrated = run(&from, &to, false, None).unwrap();
  let mut routes: Vec<String> = std::fs::read_dir(to.join("app/routes")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
  routes.sort();
  assert_eq!(routes, ["layout.tsx", "page.loader.ts", "page.tsx"]);
  assert_eq!(std::fs::read_to_string(to.join("app/routes/page.loader.ts")).unwrap(), "export const meta = () => ({ title: \"Home\" });\n");
  assert!(std::fs::read_to_string(to.join("config/fsr.common.toml")).unwrap().contains("[fonts.inter]\nfamily = \"Inter\""));
  assert!(!to.join("app/src/node_modules").exists() && !to.join("app/src/.next").exists());
  assert_eq!(migrated.report.packages.keys().collect::<Vec<_>>(), ["clsx"]);
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_ink_big_text_font_comes_from_the_cfonts_package_installed_above_the_application() {
  let dir = scratch();
  let from = dir.join("packages/title");
  let font = r#"{ "name": "block", "colors": 1, "lines": 1, "buffer": [""], "letterspace": [""], "chars": { "A": ["a"] } }"#;
  write(&dir, &[("node_modules/cfonts/fonts/block.json", font), ("node_modules/cfonts/fonts/tiny.json", font)]);
  write(
    &from,
    &[
      ("package.json", r#"{ "type": "module", "dependencies": { "ink": "^5", "react": "^18", "ink-big-text": "^2" } }"#),
      ("src/cli.tsx", "import React from 'react';\nimport {render} from 'ink';\nimport BigText from 'ink-big-text';\n\nrender(<BigText text=\"hi\" />);\n"),
    ],
  );
  let to = dir.join("fsr");
  run(&from, &to, false, None).unwrap();
  assert!(std::fs::read_to_string(to.join("config/fsr.common.toml")).unwrap().contains("runs = \"terminal\""), "an Ink application is migrated to a terminal program");
  assert!(!to.join("app/routes/layout.tsx").exists() && !to.join("app/vendor").exists(), "no web scaffold and no vendored React");
  assert_eq!(std::fs::read_to_string(to.join("app/fonts/block.json")).unwrap(), font);
  assert!(!to.join("app/fonts/tiny.json").exists() && !to.join(".cfonts").exists());
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_application_no_package_json_names_a_framework_for_is_refused() {
  let dir = scratch();
  let from = dir.join("plain");
  write(&from, &[("package.json", r#"{ "dependencies": { "express": "4" } }"#), ("index.js", "\n")]);
  let to = dir.join("fsr");
  let error = run(&from, &to, false, None).unwrap_err().to_string();
  assert!(error.contains("names neither next, @sveltejs/kit, nuxt nor ink"), "{error}");
  assert!(!to.exists(), "nothing is written for a source migrate cannot read");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_shell_package_in_the_workspace_moves_in_and_its_map_applies_unless_one_is_named() {
  let dir = scratch();
  write(
    &dir,
    &[
      ("pnpm-workspace.yaml", "packages:\n  - apps/*\n  - packages/*\ncatalog:\n  react: 19\n"),
      ("apps/web/package.json", r#"{ "dependencies": { "next": "15", "@acme/shell": "workspace:*" } }"#),
      ("apps/web/app/page.tsx", "import { getLocale } from \"@acme/shell/i18n\";\n\nexport default async function Page() {\n  const locale = await getLocale();\n  return <p>{locale}</p>;\n}\n"),
      ("packages/shell/package.json", r#"{ "name": "@acme/shell", "exports": { "./i18n": "./src/i18n.ts" } }"#),
      ("packages/shell/src/i18n.ts", "export const getLocale = async () => \"en\";\n"),
      ("packages/shell/migrate.toml", "[map.\"@acme/shell/i18n#getLocale\"]\ncall = \"params.locale\"\n"),
    ],
  );
  let to = dir.join("fsr");
  run(&dir.join("apps/web"), &to, false, None).unwrap();
  let loader = std::fs::read_to_string(to.join("app/routes/page.loader.ts")).unwrap();
  assert!(loader.contains("const locale = params.locale;"), "the shell's own map applies: {loader}");
  let named = dir.join("other.toml");
  std::fs::write(&named, "[map.\"@acme/shell/i18n#getLocale\"]\nnote = \"by hand\"\n").unwrap();
  let to = dir.join("fsr-named");
  let migrated = run(&dir.join("apps/web"), &to, false, Some(&named)).unwrap();
  let loader = std::fs::read_to_string(to.join("app/routes/page.loader.ts")).unwrap();
  assert!(loader.contains("from \"@src/packages/@acme/shell/src/i18n\"") && loader.contains("await getLocale()"), "a named map wins over the shell's: {loader}");
  assert!(to.join("app/src/packages/@acme/shell/src/i18n.ts").is_file());
  assert!(migrated.report.notes.iter().any(|n| n.message.ends_with("by hand")), "{:?}", migrated.report.notes);
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_migration_writes_its_results_into_the_project() {
  let dir = scratch();
  let from = dir.join("tool");
  write(
    &from,
    &[
      ("package.json", r#"{ "name": "tool", "type": "module", "dependencies": { "ink": "^5", "react": "^18" } }"#),
      ("src/cli.tsx", "import React from 'react';\nimport {render} from 'ink';\nimport Ui from './ui.js';\n\nrender(<Ui />);\n"),
      ("src/ui.tsx", "import React from 'react';\nimport {Text} from 'ink';\nimport fs from 'node:fs';\n\nexport default function Ui() {\n  fs.watch('.', () => {});\n  return <Text>hi</Text>;\n}\n"),
    ],
  );
  let to = dir.join("fsr");
  let migrated = run(&from, &to, false, None).unwrap();
  let results = std::fs::read_to_string(to.join("migration_results.md")).unwrap();
  assert!(results.starts_with("# Migration results\n\nMigrated from Ink by `fsr migrate`."), "{results}");
  assert!(results.contains("### `app/src/ui.tsx`\n\n- Line 6: `fs.watch('.', () => {})`"), "{results}");
  assert!(results.contains(&format!("- `fsr check {}`", to.join("app").display())), "{results}");
  assert!(migrated.written.contains(&to.join("migration_results.md")));
  std::fs::remove_dir_all(&dir).unwrap();
}

/// Builds the migrated project at `to` and answers a path's status and body from its host.
fn served(to: &Path) -> impl Fn(&str) -> (u16, String) {
  use http_body_util::BodyExt as _;
  snapfire_fsr_test_internal::use_build_tools();
  let app = to.join("app");
  let built = snapfire_fsr_cli::build(&app, &snapfire_fsr_cli::Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  snapfire_fsr_cli::write(&app, &built).unwrap();
  let host = snapfire_fsr_host::Host::from_config(snapfire_fsr_host::config::Config::load(to).unwrap()).unwrap().build().unwrap();
  move |path: &str| {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
      let response = host.handle(http::Request::get(path).body(bytes::Bytes::new()).unwrap()).await;
      (response.status().as_u16(), String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned())
    })
  }
}

/// REQUESTS 11.141.
#[test]
fn a_nuxt_application_translated_with_vue_i18n_serves_each_locale_from_fsrs_catalogs() {
  let dir = scratch();
  let from = dir.join("nuxt");
  write(
    &from,
    &[
      ("package.json", r#"{ "dependencies": { "nuxt": "3", "vue": "3", "@nuxtjs/i18n": "9" } }"#),
      ("nuxt.config.ts", "export default defineNuxtConfig({\n  modules: [\"@nuxtjs/i18n\"],\n  i18n: { defaultLocale: \"en\", locales: [{ code: \"en\", file: \"en.json\" }, { code: \"fr\", file: \"fr.json\" }] },\n})\n"),
      ("i18n/locales/en.json", r#"{ "shelf": { "title": "The shelf", "books": "no books | one book | {count} books", "owner": "Kept by {name}" } }"#),
      ("i18n/locales/fr.json", r#"{ "shelf": { "title": "L'étagère", "books": "aucun livre | un livre | {count} livres", "owner": "Tenue par {name}" } }"#),
      ("pages/index.vue", "<script setup lang=\"ts\">\nconst { t } = useI18n()\nconst count = 3\nconst owner = t('shelf.owner', { name: 'Ada' })\n</script>\n\n<template>\n  <h1>{{ $t('shelf.title') }}</h1>\n  <p class=\"books\">{{ $t('shelf.books', count) }}</p>\n  <p class=\"owner\">{{ owner }}</p>\n</template>\n"),
    ],
  );
  let to = dir.join("fsr");
  let migrated = run(&from, &to, false, None).unwrap();
  let config = std::fs::read_to_string(to.join("config/fsr.common.toml")).unwrap();
  assert!(config.contains("[locales]\nsupported = [\"en\", \"fr\"]\ndefault = \"en\"\n"), "{config}");
  let page = std::fs::read_to_string(to.join("app/routes/page.vue")).unwrap();
  assert!(page.contains("import { t } from \"@snapfire/fsr/client\";") && page.contains("{{ t('shelf.books', { count: count }) }}") && !page.contains("useI18n"), "{page}");
  assert!(!migrated.report.notes.iter().any(|note| note.message.contains("i18n")), "{:?}", migrated.report.notes);
  let get = served(&to);
  let (status, english) = get("/");
  assert_eq!(status, 200, "{english}");
  assert!(english.contains("<h1>The shelf</h1>") && english.contains("3 books") && english.contains("Kept by Ada"), "{}", &english[english.find("<body").unwrap_or(0)..]);
  let (status, french) = get("/fr");
  assert_eq!(status, 200, "{french}");
  assert!(french.contains("L&#39;étagère") || french.contains("L'étagère"), "{}", &french[french.find("<body").unwrap_or(0)..]);
  assert!(french.contains("3 livres") && french.contains("Tenue par Ada"), "{}", &french[french.find("<body").unwrap_or(0)..]);
  std::fs::remove_dir_all(&dir).unwrap();
}

/// REQUESTS 11.141.
#[test]
fn a_sveltekit_application_translated_with_svelte_i18n_serves_each_locale_from_fsrs_catalogs() {
  let dir = scratch();
  let from = dir.join("kit");
  write(
    &from,
    &[
      ("package.json", r#"{ "dependencies": { "@sveltejs/kit": "2", "svelte": "5", "svelte-i18n": "4" } }"#),
      ("src/lib/i18n/locales/en.json", r#"{ "shelf": { "title": "The shelf", "books": "{n, plural, =0 {no books} one {# book} other {# books}}", "owner": "Kept by {name}" } }"#),
      ("src/lib/i18n/locales/sv.json", r#"{ "shelf": { "title": "Hyllan", "books": "{n, plural, =0 {inga böcker} one {# bok} other {# böcker}}", "owner": "Sköts av {name}" } }"#),
      ("src/routes/+page.svelte", "<script lang=\"ts\">\n  import { _ } from 'svelte-i18n';\n  const n = 3;\n</script>\n\n<h1>{$_('shelf.title')}</h1>\n<p class=\"books\">{$_('shelf.books', { values: { n } })}</p>\n<p class=\"owner\">{$_('shelf.owner', { values: { name: 'Ada' } })}</p>\n"),
    ],
  );
  let to = dir.join("fsr");
  let migrated = run(&from, &to, false, None).unwrap();
  let config = std::fs::read_to_string(to.join("config/fsr.common.toml")).unwrap();
  assert!(config.contains("[locales]\nsupported = [\"en\", \"sv\"]\ndefault = \"en\"\n"), "{config}");
  let page = std::fs::read_to_string(to.join("app/routes/page.svelte")).unwrap();
  assert!(page.contains("import { t } from \"@snapfire/fsr/client\";") && page.contains("{t('shelf.books', { n })}") && !page.contains("svelte-i18n"), "{page}");
  assert!(migrated.report.notes.is_empty(), "{:?}", migrated.report.notes);
  let get = served(&to);
  let (status, english) = get("/");
  assert_eq!(status, 200, "{english}");
  assert!(english.contains("<h1>The shelf</h1>") && english.contains("3 books") && english.contains("Kept by Ada"), "{}", &english[english.find("<body").unwrap_or(0)..]);
  let (status, swedish) = get("/sv");
  assert_eq!(status, 200, "{swedish}");
  assert!(swedish.contains("<h1>Hyllan</h1>") && swedish.contains("3 böcker") && swedish.contains("Sköts av Ada"), "{}", &swedish[swedish.find("<body").unwrap_or(0)..]);
  std::fs::remove_dir_all(&dir).unwrap();
}

/// REQUESTS 11.141.
#[test]
fn a_sveltekit_application_translated_with_paraglide_serves_each_locale_from_fsrs_catalogs() {
  let dir = scratch();
  let from = dir.join("kit");
  write(
    &from,
    &[
      ("package.json", r#"{ "dependencies": { "@sveltejs/kit": "2", "svelte": "5", "@inlang/paraglide-js": "2" } }"#),
      ("project.inlang/settings.json", r#"{ "baseLocale": "en", "locales": ["en", "de"], "plugin.inlang.messageFormat": { "pathPattern": "./messages/{locale}.json" } }"#),
      ("messages/en.json", r#"{ "$schema": "https://inlang.com/schema/inlang-message-format", "title": "The shelf", "greeting": "Hello {name}", "books": [{ "declarations": ["input count", "local countPlural = count: plural"], "selectors": ["countPlural"], "match": { "countPlural=one": "{count} book", "countPlural=other": "{count} books" } }] }"#),
      ("messages/de.json", r#"{ "title": "Das Regal", "greeting": "Hallo {name}", "books": [{ "declarations": ["input count", "local countPlural = count: plural"], "selectors": ["countPlural"], "match": { "countPlural=one": "{count} Buch", "countPlural=other": "{count} Bücher" } }] }"#),
      ("src/lib/paraglide/messages.js", "export const title = () => \"The shelf\";\n"),
      ("src/routes/+page.svelte", "<script lang=\"ts\">\n  import * as m from '$lib/paraglide/messages.js';\n  const count = 3;\n</script>\n\n<h1>{m.title()}</h1>\n<p class=\"books\">{m.books({ count })}</p>\n<p class=\"owner\">{m.greeting({ name: 'Ada' })}</p>\n"),
    ],
  );
  let to = dir.join("fsr");
  let migrated = run(&from, &to, false, None).unwrap();
  let config = std::fs::read_to_string(to.join("config/fsr.common.toml")).unwrap();
  assert!(config.contains("[locales]\nsupported = [\"en\", \"de\"]\ndefault = \"en\"\n"), "{config}");
  let page = std::fs::read_to_string(to.join("app/routes/page.svelte")).unwrap();
  assert!(page.contains("import { t } from \"@snapfire/fsr/client\";") && page.contains("{t(\"books\", { count })}") && !page.contains("paraglide"), "{page}");
  assert!(!to.join("app/src/lib/paraglide").exists());
  assert!(migrated.report.notes.is_empty(), "{:?}", migrated.report.notes);
  let get = served(&to);
  let (status, english) = get("/");
  assert_eq!(status, 200, "{english}");
  assert!(english.contains("<h1>The shelf</h1>") && english.contains("3 books") && english.contains("Hello Ada"), "{}", &english[english.find("<body").unwrap_or(0)..]);
  let (status, german) = get("/de");
  assert_eq!(status, 200, "{german}");
  assert!(german.contains("<h1>Das Regal</h1>") && german.contains("3 Bücher") && german.contains("Hallo Ada"), "{}", &german[german.find("<body").unwrap_or(0)..]);
  std::fs::remove_dir_all(&dir).unwrap();
}

/// REQUESTS 11.144.
#[test]
fn a_sveltekit_page_that_breaks_out_of_a_layout_is_served_without_it_at_the_same_address() {
  let dir = scratch();
  let from = dir.join("kit");
  let layout = |class: &str| format!("<script>\n\tlet {{ children }} = $props();\n</script>\n\n<div class=\"{class}\">{{@render children()}}</div>\n");
  let (root, frame) = (layout("root"), layout("item-frame"));
  write(
    &from,
    &[
      ("package.json", r#"{ "dependencies": { "@sveltejs/kit": "2", "svelte": "5" } }"#),
      ("src/routes/+layout.svelte", &root),
      ("src/routes/item/+layout.svelte", &frame),
      ("src/routes/item/+page.svelte", "<p class=\"item\">item</p>\n"),
      ("src/routes/item/embed/+page@.svelte", "<p class=\"embed\">embed</p>\n"),
    ],
  );
  let to = dir.join("fsr");
  let migrated = run(&from, &to, false, None).unwrap();
  assert!(to.join("app/routes/(reset)/item/embed/page.svelte").is_file());
  assert!(migrated.report.notes.is_empty(), "{:?}", migrated.report.notes);
  let get = served(&to);
  let (status, item) = get("/item");
  assert_eq!(status, 200, "{item}");
  assert!(item.contains("class=\"root\"") && item.contains("class=\"item-frame\"") && item.contains("class=\"item\""), "{}", &item[item.find("<body").unwrap_or(0)..]);
  let (status, embed) = get("/item/embed");
  assert_eq!(status, 200, "{embed}");
  assert!(embed.contains("class=\"root\"") && embed.contains("class=\"embed\"") && !embed.contains("item-frame"), "{}", &embed[embed.find("<body").unwrap_or(0)..]);
  std::fs::remove_dir_all(&dir).unwrap();
}

/// REQUESTS 11.144.
#[test]
fn a_nuxt_page_nested_under_another_keeps_that_pages_markup_under_the_layout_it_names() {
  let dir = scratch();
  let from = dir.join("nuxt");
  write(
    &from,
    &[
      ("package.json", r#"{ "dependencies": { "nuxt": "3", "vue": "3" } }"#),
      ("nuxt.config.ts", "export default defineNuxtConfig({})\n"),
      ("layouts/default.vue", "<template>\n  <div class=\"default\"><slot /></div>\n</template>\n"),
      ("layouts/wide.vue", "<template>\n  <div class=\"wide\"><slot /></div>\n</template>\n"),
      ("pages/parent.vue", "<template>\n  <section class=\"parent\"><NuxtPage /></section>\n</template>\n"),
      ("pages/parent/index.vue", "<template>\n  <p class=\"child\">child</p>\n</template>\n"),
      ("pages/parent/special.vue", "<script setup>\ndefinePageMeta({ layout: 'wide' })\n</script>\n\n<template>\n  <p class=\"special\">special</p>\n</template>\n"),
    ],
  );
  let to = dir.join("fsr");
  run(&from, &to, false, None).unwrap();
  let get = served(&to);
  let (status, child) = get("/parent");
  assert_eq!(status, 200, "{child}");
  assert!(child.contains("class=\"default\"") && child.contains("class=\"parent\"") && child.contains("class=\"child\"") && !child.contains("class=\"wide\""), "{}", &child[child.find("<body").unwrap_or(0)..]);
  let (status, special) = get("/parent/special");
  assert_eq!(status, 200, "{special}");
  assert!(special.contains("class=\"wide\"") && special.contains("class=\"parent\"") && special.contains("class=\"special\"") && !special.contains("class=\"default\""), "{}", &special[special.find("<body").unwrap_or(0)..]);
  std::fs::remove_dir_all(&dir).unwrap();
}

/// REQUESTS 11.148.
#[test]
fn a_next_application_with_its_pages_under_a_locale_directory_serves_each_locale_from_the_directory_above() {
  let dir = scratch();
  let from = dir.join("next");
  let page = |key: &str| format!("import useTranslation from \"next-translate/useTranslation\";\n\nexport async function generateStaticParams() {{\n  return [{{ lang: \"en\" }}, {{ lang: \"ca\" }}];\n}}\n\nexport default async function Page({{ params }}: {{ params: Promise<{{ lang: string }}> }}) {{\n  const {{ lang }} = await params;\n  const {{ t }} = useTranslation(\"common\");\n  return (\n    <main>\n      <h1>{{t(\"{key}\")}}</h1>\n      <p className=\"lang\">{{lang}}</p>\n    </main>\n  );\n}}\n");
  write(
    &from,
    &[
      ("package.json", r#"{ "dependencies": { "next": "15", "react": "19", "next-translate": "2" } }"#),
      ("i18n.json", r#"{ "locales": ["en", "ca"], "defaultLocale": "en", "pages": { "*": ["common"] } }"#),
      ("locales/en/common.json", r#"{ "title": "The shelf", "about": "About the shelf" }"#),
      ("locales/ca/common.json", r#"{ "title": "El prestatge", "about": "Sobre el prestatge" }"#),
      ("app/layout.tsx", "export default function RootLayout({ children }) {\n  return (\n    <html>\n      <body>{children}</body>\n    </html>\n  );\n}\n"),
      ("app/[lang]/page.tsx", &page("title")),
      ("app/[lang]/about/page.tsx", &page("about")),
    ],
  );
  let to = dir.join("fsr");
  let migrated = run(&from, &to, false, None).unwrap();
  assert!(!to.join("app/routes/[lang]").exists(), "{:?}", migrated.written);
  let loader = std::fs::read_to_string(to.join("app/routes/page.loader.ts")).unwrap();
  assert!(loader.contains("load({ locale }: Ctx<\"/\">)") && loader.contains("const lang = locale;") && !loader.contains("params"), "{loader}");
  let about = std::fs::read_to_string(to.join("app/routes/about/page.loader.ts")).unwrap();
  assert!(about.contains("load({ locale }: Ctx<\"/about\">)"), "{about}");
  let home = std::fs::read_to_string(to.join("app/routes/page.tsx")).unwrap();
  assert!(home.contains("RootProps") && !home.contains("LangProps") && !home.contains("generateStaticParams"), "{home}");
  let notes: Vec<String> = migrated.report.notes.iter().map(ToString::to_string).collect();
  assert_eq!(notes.len(), 1, "{notes:#?}");
  assert!(notes[0].starts_with("app/routes: `[lang]` held the locale in the path, which FSR reads from the front of the path itself, so its files moved up one directory."), "{notes:#?}");
  let get = served(&to);
  let body = |text: &str| text[text.find("<body").unwrap_or(0)..].to_owned();
  let (status, english) = get("/");
  assert_eq!(status, 200, "{english}");
  assert!(english.contains("<h1>The shelf</h1>") && english.contains("<p class=\"lang\">en</p>"), "{}", body(&english));
  let (status, catalan) = get("/ca");
  assert_eq!(status, 200, "{catalan}");
  assert!(catalan.contains("<h1>El prestatge</h1>") && catalan.contains("<p class=\"lang\">ca</p>"), "{}", body(&catalan));
  let (status, about) = get("/ca/about");
  assert_eq!(status, 200, "{about}");
  assert!(about.contains("<h1>Sobre el prestatge</h1>") && about.contains("<p class=\"lang\">ca</p>"), "{}", body(&about));
  std::fs::remove_dir_all(&dir).unwrap();
}

/// REQUESTS 11.148.
#[test]
fn a_sveltekit_application_with_its_pages_under_a_locale_directory_serves_each_locale_from_the_directory_above() {
  let dir = scratch();
  let from = dir.join("kit");
  write(
    &from,
    &[
      ("package.json", r#"{ "dependencies": { "@sveltejs/kit": "2", "svelte": "5", "svelte-i18n": "4" } }"#),
      ("src/lib/i18n/locales/en.json", r#"{ "shelf": { "title": "The shelf" } }"#),
      ("src/lib/i18n/locales/sv.json", r#"{ "shelf": { "title": "Hyllan" } }"#),
      ("src/routes/[lang]/+page.server.ts", "export function load({ params }) {\n  return { lang: params.lang };\n}\n"),
      ("src/routes/[lang]/+page.svelte", "<script lang=\"ts\">\n  import { _ } from 'svelte-i18n';\n  import { page } from '$app/state';\n  let { data } = $props();\n</script>\n\n<h1>{$_('shelf.title')}</h1>\n<p class=\"lang\">{data.lang}</p>\n<p class=\"address\">{page.params.lang}</p>\n"),
    ],
  );
  let to = dir.join("fsr");
  let migrated = run(&from, &to, false, None).unwrap();
  assert!(!to.join("app/routes/[lang]").exists(), "{:?}", migrated.written);
  let loader = std::fs::read_to_string(to.join("app/routes/page.loader.ts")).unwrap();
  assert!(loader.contains("load({ locale }: Ctx<\"/\">)") && loader.contains("lang: locale") && !loader.contains("params"), "{loader}");
  let page = std::fs::read_to_string(to.join("app/routes/page.svelte")).unwrap();
  assert!(page.contains("import { useLocale } from \"@snapfire/fsr/client/svelte\";") && page.contains("const locale = useLocale();") && page.contains("{$locale}") && !page.contains("params"), "{page}");
  let notes: Vec<String> = migrated.report.notes.iter().map(ToString::to_string).collect();
  assert_eq!(notes.len(), 1, "{notes:#?}");
  assert!(notes[0].starts_with("app/routes: `[lang]` held the locale in the path"), "{notes:#?}");
  let get = served(&to);
  let body = |text: &str| text[text.find("<body").unwrap_or(0)..].to_owned();
  let (status, english) = get("/");
  assert_eq!(status, 200, "{english}");
  assert!(english.contains("<h1>The shelf</h1>") && english.contains("<p class=\"lang\">en</p>") && english.contains("<p class=\"address\">en</p>"), "{}", body(&english));
  let (status, swedish) = get("/sv");
  assert_eq!(status, 200, "{swedish}");
  assert!(swedish.contains("<h1>Hyllan</h1>") && swedish.contains("<p class=\"lang\">sv</p>") && swedish.contains("<p class=\"address\">sv</p>"), "{}", body(&swedish));
  std::fs::remove_dir_all(&dir).unwrap();
}

/// REQUESTS 11.148.
#[test]
fn a_locale_directory_with_a_layout_of_its_own_under_the_root_layout_is_served_from_a_route_group() {
  let dir = scratch();
  let from = dir.join("next");
  write(
    &from,
    &[
      ("package.json", r#"{ "dependencies": { "next": "15", "react": "19", "next-translate": "2" } }"#),
      ("i18n.json", r#"{ "locales": ["en", "ca"], "defaultLocale": "en", "pages": { "*": ["common"] } }"#),
      ("locales/en/common.json", r#"{ "title": "The shelf" }"#),
      ("locales/ca/common.json", r#"{ "title": "El prestatge" }"#),
      ("app/layout.tsx", "export default function RootLayout({ children }) {\n  return (\n    <html>\n      <body>{children}</body>\n    </html>\n  );\n}\n"),
      ("app/[lang]/layout.tsx", "export default function Shelf({ children }) {\n  return <section className=\"shelf\">{children}</section>;\n}\n"),
      ("app/[lang]/page.tsx", "import useTranslation from \"next-translate/useTranslation\";\n\nexport default function Page() {\n  const { t } = useTranslation(\"common\");\n  return <h1>{t(\"title\")}</h1>;\n}\n"),
    ],
  );
  let to = dir.join("fsr");
  run(&from, &to, false, None).unwrap();
  assert!(to.join("app/routes/(lang)/layout.tsx").exists() && to.join("app/routes/(lang)/page.tsx").exists() && to.join("app/routes/layout.tsx").exists() && !to.join("app/routes/[lang]").exists());
  let get = served(&to);
  let (status, catalan) = get("/ca");
  assert_eq!(status, 200, "{catalan}");
  let shelf = catalan.find("<section class=\"shelf\">").unwrap_or_else(|| panic!("{}", &catalan[catalan.find("<body").unwrap_or(0)..]));
  assert!(catalan[shelf..].contains("<h1>El prestatge</h1>"), "{}", &catalan[shelf..]);
  let (status, english) = get("/");
  assert_eq!(status, 200, "{english}");
  assert!(english.contains("<h1>The shelf</h1>"), "{}", &english[english.find("<body").unwrap_or(0)..]);
  std::fs::remove_dir_all(&dir).unwrap();
}

/// Builds the migrated project at `to` and answers each request's status and body from its host.
fn hosted(to: &Path) -> impl Fn(http::Request<bytes::Bytes>) -> (u16, String) {
  use http_body_util::BodyExt as _;
  snapfire_fsr_test_internal::use_build_tools();
  let app = to.join("app");
  let built = snapfire_fsr_cli::build(&app, &snapfire_fsr_cli::Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  snapfire_fsr_cli::write(&app, &built).unwrap();
  let host = snapfire_fsr_host::Host::from_config(snapfire_fsr_host::config::Config::load(to).unwrap()).unwrap().build().unwrap();
  move |request: http::Request<bytes::Bytes>| {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
      let response = host.handle(request).await;
      (response.status().as_u16(), String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned())
    })
  }
}

/// DEFECTS 1.434.
#[test]
fn a_sveltekit_action_or_load_that_answers_a_failure_fails_the_same_way_after_the_migration() {
  let dir = scratch();
  let from = dir.join("kit");
  write(
    &from,
    &[
      ("package.json", r#"{ "dependencies": { "@sveltejs/kit": "2", "svelte": "5" } }"#),
      (
        "src/routes/+page.server.js",
        "import { error, fail, redirect } from '@sveltejs/kit';\n\nexport const actions = {\n\tsort: async ({ request }) => {\n\t\tconst data = await request.formData();\n\t\tif (!data.get('by')) return fail(422, 'sort by title or author');\n\t\tif (data.get('by') === 'price') throw error(400, 'no prices here');\n\t\tif (data.get('by') === 'shelf') throw redirect(303, '/shelf/top');\n\t\tconsole.log(data.get('by'));\n\t}\n};\n",
      ),
      ("src/routes/+page.svelte", "<form method=\"POST\" action=\"?/sort\">\n\t<input name=\"by\" />\n</form>\n"),
      ("src/routes/shelf/[name]/+page.server.js", "import { error } from '@sveltejs/kit';\n\nexport function load({ params }) {\n\tif (params.name === 'none') throw error(404, 'no such shelf');\n\treturn { name: params.name };\n}\n"),
      ("src/routes/shelf/[name]/+page.svelte", "<script>\n\tlet { data } = $props();\n</script>\n\n<h1>{data.name}</h1>\n"),
    ],
  );
  let to = dir.join("fsr");
  run(&from, &to, false, None).unwrap();
  let send = hosted(&to);
  let sort = |body: &'static str| send(http::Request::post("/_sf/action/$root.sort").header("content-type", "application/json").body(bytes::Bytes::from(body)).unwrap());

  let (status, missing) = sort("{}");
  assert_eq!(status, 422, "{missing}");
  assert!(missing.contains("unprocessable_content") && missing.contains("sort by title or author"), "{missing}");
  let (status, refused) = sort(r#"{"by":"price"}"#);
  assert_eq!(status, 400, "{refused}");
  assert!(refused.contains("\"invalid\"") && refused.contains("no prices here"), "{refused}");
  let (status, sent) = sort(r#"{"by":"shelf"}"#);
  assert!(status < 400, "a redirect is no failure: {status} {sent}");
  let (status, sorted) = sort(r#"{"by":"title"}"#);
  assert_eq!(status, 200, "{sorted}");

  let (status, shelf) = send(http::Request::get("/shelf/top").body(bytes::Bytes::new()).unwrap());
  assert_eq!(status, 200, "{shelf}");
  assert!(shelf.contains("<h1>top</h1>"), "{}", &shelf[shelf.find("<body").unwrap_or(0)..]);
  let (status, none) = send(http::Request::get("/shelf/none").body(bytes::Bytes::new()).unwrap());
  assert_eq!(status, 404, "{none}");
  std::fs::remove_dir_all(&dir).unwrap();
}

/// What the type check says of the migrated project at `to`.
fn diagnostics(to: &Path, checker: &Path) -> Vec<String> {
  use snapfire_fsr_cli::typecheck::Typecheck;
  snapfire_fsr_test_internal::use_build_tools();
  let app = to.join("app");
  let typecheck = Typecheck::beside(&app).checker(Some(checker.to_path_buf()));
  let (_, checked) = snapfire_fsr_cli::check(&app, &snapfire_fsr_cli::Options::beside(&app), &typecheck, |_| {}).unwrap_or_else(|e| panic!("builds: {e}"));
  checked.expect("the checker ran").diagnostics.iter().map(|d| d.to_string()).collect()
}

/// DEFECTS 1.435.
#[test]
fn a_loader_the_migration_writes_passes_the_type_check() {
  let name = "a_loader_the_migration_writes_passes_the_type_check";
  let checker = snapfire_fsr_test_internal::snapfiretc();
  if !checker.is_file() {
    snapfire_fsr_test_internal::skipped(name, &format!("no checker at {}", checker.display()));
    return;
  }
  let dir = scratch();

  let nuxt = dir.join("nuxt");
  write(
    &nuxt,
    &[
      ("package.json", r#"{ "dependencies": { "nuxt": "3", "vue": "3" } }"#),
      ("nuxt.config.ts", "export default defineNuxtConfig({})\n"),
      ("pages/index.vue", "<script setup lang=\"ts\">\nconst theme = useCookie('theme')\n</script>\n\n<template>\n  <p class=\"theme\">{{ theme }}</p>\n</template>\n"),
    ],
  );
  let to = dir.join("from-nuxt");
  run(&nuxt, &to, false, None).unwrap();
  let errors = diagnostics(&to, &checker);
  assert!(errors.is_empty(), "the loader of a Nuxt page that read a cookie: {errors:#?}");
  let get = served(&to);
  let (status, page) = get("/");
  assert_eq!(status, 200, "{page}");

  let kit = dir.join("kit");
  write(
    &kit,
    &[
      ("package.json", r#"{ "dependencies": { "@sveltejs/kit": "2", "svelte": "5" } }"#),
      ("src/routes/+page.server.js", "export function load({ cookies }) {\n\treturn { theme: cookies.get('theme') ?? 'light' };\n}\n"),
      ("src/routes/+page.svelte", "<script>\n\tlet { data } = $props();\n</script>\n\n<p class=\"theme\">{data.theme}</p>\n"),
      ("src/routes/+layout.server.js", "export function load({ url }) {\n\treturn { tab: url.searchParams.get('tab') };\n}\n"),
      ("src/routes/+layout.svelte", "<script>\n\tlet { children } = $props();\n</script>\n\n{@render children()}\n"),
      ("src/routes/item/[id]/+page.server.js", "export function load({ params }) {\n\treturn { id: params.id };\n}\n"),
      ("src/routes/item/[id]/+page.svelte", "<script>\n\tlet { data } = $props();\n</script>\n\n<p class=\"item\">{data.id}</p>\n"),
    ],
  );
  let to = dir.join("from-kit");
  run(&kit, &to, false, None).unwrap();
  let errors = diagnostics(&to, &checker);
  assert!(errors.is_empty(), "the loaders of a SvelteKit application: {errors:#?}");
  let get = served(&to);
  let (status, item) = get("/item/7");
  assert_eq!(status, 200, "{item}");
  assert!(item.contains("class=\"item\">7<"), "{}", &item[item.find("<body").unwrap_or(0)..]);
  std::fs::remove_dir_all(&dir).unwrap();
}

/// What Svelte's own declarations say of the names the tests use, which a migration with no fetching does not vendor.
const SVELTE_TYPES: &[(&str, &str)] = &[
  ("types/svelte/package.json", "{ \"name\": \"svelte\", \"version\": \"5.57.2\", \"types\": \"index.d.ts\" }\n"),
  (
    "types/svelte/index.d.ts",
    "export type Snippet<Parameters extends unknown[] = []> = (...args: Parameters) => { '{@render ...} must be called with a Snippet': string } & typeof Symbol;\nexport interface ComponentConstructorOptions<Props = Record<string, any>> { target: unknown; props?: Props }\nexport class SvelteComponent<Props = any, Events = any, Slots = any> { constructor(options: ComponentConstructorOptions<Props>); $$prop_def: Props; $$events_def: Events; $$slot_def: Slots }\nexport interface Component<Props = {}, Exports = {}, Bindings = string> { (internal: unknown, props: Props): Exports }\ndeclare global {\n  function $props(): any;\n}\n",
  ),
  ("types/svelte/elements.d.ts", "export interface HTMLAttributes<T = any> { [name: string]: any }\nexport interface SvelteHTMLElements {\n  'svelte:boundary': { onerror?: ((error: unknown, reset: () => void) => void) | null | undefined; failed?: import('svelte').Snippet<[error: unknown, reset: () => void]> | null | undefined; pending?: import('svelte').Snippet | null | undefined };\n  [name: string]: { [name: string]: any };\n}\n"),
];

/// DEFECTS 1.439 to 1.447.
#[test]
fn a_typescript_sveltekit_application_passes_the_type_check_and_serves_after_the_migration() {
  let name = "a_typescript_sveltekit_application_passes_the_type_check_and_serves_after_the_migration";
  let checker = snapfire_fsr_test_internal::snapfiretc();
  if !checker.is_file() {
    snapfire_fsr_test_internal::skipped(name, &format!("no checker at {}", checker.display()));
    return;
  }
  let dir = scratch();
  let kit = dir.join("kit");
  let show = "<script lang=\"ts\">\n\timport type { PageProps } from './$types';\n\tlet { data }: PageProps = $props();\n</script>\n\n<svelte:head>\n\t<title>{data.name} on the shelf</title>\n\t<meta name=\"description\" content={data.name} />\n</svelte:head>\n\n<p class=\"shown\">{data.name}</p>\n";
  write(
    &kit,
    &[
      ("package.json", r#"{ "dependencies": { "@sveltejs/kit": "2", "svelte": "5" } }"#),
      ("svelte.config.js", "import adapter from '@sveltejs/adapter-auto';\n\nexport default { kit: { adapter: adapter(), alias: { $things: 'src/things', '$names/*': './src/names/*' } } };\n"),
      ("vite.config.ts", "import { fileURLToPath } from 'node:url';\nimport { sveltekit } from '@sveltejs/kit/vite';\nimport { defineConfig } from 'vite';\n\nexport default defineConfig({ plugins: [sveltekit()], resolve: { alias: { '@src': fileURLToPath(new URL('./src/lib', import.meta.url)) } } });\n"),
      ("src/app.css", ".shown {\n\tcolor: rebeccapurple;\n}\n"),
      ("src/lib/shelf.ts", "export interface Book {\n\tid: string;\n\ttitle: string;\n}\n\nexport const books: Book[] = [{ id: '1', title: 'Piranesi' }];\n"),
      ("src/things/who.ts", "export const who = 'Ada';\n"),
      ("src/names/last.ts", "export const last = 'Lovelace';\n"),
      ("src/routes/+layout.server.ts", "import type { LayoutServerLoad } from './$types';\n\nexport const load: LayoutServerLoad = ({ cookies }) => {\n\treturn { theme: cookies.get('theme') ?? 'light' };\n};\n"),
      ("src/routes/+layout.svelte", "<script lang=\"ts\">\n\timport '../app.css';\n\timport type { LayoutProps } from './$types';\n\tlet { data, children }: LayoutProps = $props();\n</script>\n\n<svelte:head>\n\t<title>The shelf</title>\n\t<link rel=\"icon\" href=\"/icon.png\" />\n</svelte:head>\n\n<main class={data.theme}>{@render children()}</main>\n"),
      (
        "src/routes/+page.server.ts",
        "import { fail } from '@sveltejs/kit';\nimport type { Actions, PageServerLoad } from './$types';\n\nexport const load = (({ cookies }) => {\n\treturn { name: cookies.get('name') ?? 'Ada' };\n}) satisfies PageServerLoad;\n\nexport const actions = {\n\tsave: async ({ request, cookies }) => {\n\t\tconst data = await request.formData();\n\t\tconst name = data.get('name');\n\t\tif (!name) return fail(422, 'a name is needed');\n\t\tcookies.set('name', String(name), { path: '/' });\n\t}\n} satisfies Actions;\n",
      ),
      ("src/routes/+page.svelte", "<script lang=\"ts\">\n\timport type { PageData } from './$types';\n\tlet { data }: { data: PageData } = $props();\n</script>\n\n<p class=\"shown\">{data.name}</p>\n<form method=\"POST\" action=\"?/save\"><input name=\"name\" /></form>\n"),
      ("src/routes/annotated/+page.server.ts", "import type { Actions, PageServerLoad } from './$types';\nimport { who } from '$things/who';\nimport { last } from '$names/last';\n\nexport const load: PageServerLoad = async ({ url }) => {\n\treturn { name: url.searchParams.get('name') ?? `${who} ${last}` };\n};\n\nexport const actions: Actions = {\n\tsave: async ({ request }) => {\n\t\tconst data = await request.formData();\n\t\tconsole.log(data.get('photo'), data.get('note'));\n\t}\n};\n"),
      ("src/routes/annotated/+page.svelte", "<script lang=\"ts\">\n\timport type { PageProps } from './$types';\n\tlet { data }: PageProps = $props();\n</script>\n\n<p class=\"shown\">{data.name}</p>\n<form method=\"POST\" action=\"?/save\" enctype=\"multipart/form-data\">\n\t<input type=\"file\" name=\"photo\" />\n\t<input name=\"note\" />\n</form>\n"),
      ("src/routes/item/[id]/+page.ts", "import type { PageLoad } from './$types';\nimport { books } from '@src/shelf';\n\nexport const load: PageLoad = ({ params }) => ({ name: books.find((book) => book.id === params.id)?.title ?? 'none' });\n"),
      ("src/routes/item/[id]/+page.svelte", show),
      ("src/routes/event/+page.server.ts", "import type { PageServerLoadEvent } from './$types';\n\nexport async function load({ cookies }: PageServerLoadEvent) {\n\treturn { name: cookies.get('name') ?? 'Ada' };\n}\n"),
      ("src/routes/event/+page.svelte", show),
      ("src/routes/kit/+page.server.ts", "import type { ServerLoad } from '@sveltejs/kit';\n\nexport const load: ServerLoad = ({ cookies }) => {\n\treturn { name: cookies.get('name') ?? 'Ada' };\n};\n"),
      ("src/routes/kit/+page.svelte", show),
      ("src/routes/api/hello/[id]/+server.ts", "import { json } from '@sveltejs/kit';\nimport type { RequestHandler } from './$types';\n\nexport const GET: RequestHandler = ({ url, params }) => {\n\treturn json({ hello: url.searchParams.get('name') ?? 'reader', id: params.id });\n};\n\nexport const POST = (async ({ request }) => {\n\tconst { name } = await request.json();\n\treturn json({ hello: name });\n}) satisfies RequestHandler;\n"),
    ],
  );
  let to = dir.join("fsr");
  let migrated = run(&kit, &to, false, None).unwrap();
  let notes: Vec<String> = migrated.report.notes.iter().map(ToString::to_string).collect();
  assert!(!notes.iter().any(|note| note.contains("exports no `load`") || note.contains("not part of the migrated application") || note.contains("$types")), "{notes:#?}");
  assert!(std::fs::read_to_string(to.join("app/src/app.css")).unwrap().contains("rebeccapurple"), "the application's stylesheet moves with the layout that imports it");
  write(&to.join("app"), SVELTE_TYPES);
  let errors = diagnostics(&to, &checker);
  assert!(errors.is_empty(), "{errors:#?}");

  let send = hosted(&to);
  let get = |path: &str| send(http::Request::get(path).body(bytes::Bytes::new()).unwrap());
  for (path, shown) in [("/", "Ada"), ("/annotated", "Ada Lovelace"), ("/annotated?name=Bo", "Bo"), ("/item/1", "Piranesi"), ("/event", "Ada"), ("/kit", "Ada")] {
    let (status, page) = get(path);
    assert_eq!(status, 200, "{path}: {page}");
    let body = &page[page.find("<body").unwrap_or(0)..];
    assert!(body.contains(&format!("class=\"shown\">{shown}</p>")), "{path}: {body}");
    assert!(body.contains("<main class=\"light\""), "{path}: the layout reads its own data: {body}");
  }
  let (_, home) = get("/");
  assert!(home.contains("<title>The shelf</title>") && home.contains("href=\"/icon.png\""), "the layout's head is on the document: {home}");
  let (_, item) = get("/item/1");
  assert!(item.contains("<title>Piranesi on the shelf</title>") && item.contains("name=\"description\" content=\"Piranesi\""), "a page's head reads its data: {item}");
  let post = |path: &str, body: &'static str| send(http::Request::post(path).header("content-type", "application/json").body(bytes::Bytes::from(body)).unwrap());
  let (status, missing) = post("/_sf/action/$root.save", "{}");
  assert!(status == 422 && missing.contains("a name is needed"), "the action's own check answers a field that is not there: {status} {missing}");
  let (status, saved) = post("/_sf/action/$root.save", r#"{"name":"Bo"}"#);
  assert_eq!(status, 200, "{saved}");
  let (status, hello) = get("/api/hello/7");
  assert!(status == 200 && hello.contains("\"reader\"") && hello.contains("\"7\""), "{status} {hello}");
  let (status, hello) = get("/api/hello/7?name=Bo");
  assert!(status == 200 && hello.contains("\"Bo\""), "{status} {hello}");
  let (status, posted) = post("/api/hello/7", r#"{"name":"Cy"}"#);
  assert!(status == 200 && posted.contains("\"Cy\""), "{status} {posted}");
  std::fs::remove_dir_all(&dir).unwrap();
}

/// DEFECTS 1.441, 1.442 and 1.444.
#[test]
fn a_javascript_sveltekit_application_passes_the_type_check_after_the_migration() {
  let name = "a_javascript_sveltekit_application_passes_the_type_check_after_the_migration";
  let checker = snapfire_fsr_test_internal::snapfiretc();
  if !checker.is_file() {
    snapfire_fsr_test_internal::skipped(name, &format!("no checker at {}", checker.display()));
    return;
  }
  let dir = scratch();
  let kit = dir.join("kit");
  write(
    &kit,
    &[
      ("package.json", r#"{ "dependencies": { "@sveltejs/kit": "2", "svelte": "5" } }"#),
      ("src/lib/books.js", "export const books = [{ id: '1', title: 'Piranesi' }];\n\nexport function find(id) {\n\treturn books.find((book) => book.id === id);\n}\n\nexport function add(title) {\n\tconsole.log(title);\n}\n"),
      ("src/routes/+page.server.js", "import { add, find } from '$lib/books.js';\n\nexport function load() {\n\treturn { title: find('1')?.title };\n}\n\nexport const actions = {\n\tdefault: async ({ request }) => {\n\t\tconst data = await request.formData();\n\t\tadd(data.get('title'));\n\t}\n};\n"),
      ("src/routes/+page.svelte", "<script>\n\tlet { data } = $props();\n</script>\n\n<p class=\"shown\">{data.title}</p>\n<form method=\"POST\"><input name=\"title\" /></form>\n"),
      ("src/routes/api/+server.js", "import { json } from '@sveltejs/kit';\n\nexport async function POST({ request, url }) {\n\tconst body = await request.json();\n\treturn json({ hello: body.name, page: url.searchParams.get('page') || '1' });\n}\n"),
    ],
  );
  let to = dir.join("fsr");
  run(&kit, &to, false, None).unwrap();
  write(&to.join("app"), SVELTE_TYPES);
  let errors = diagnostics(&to, &checker);
  assert!(errors.is_empty(), "{errors:#?}");
  let send = hosted(&to);
  let (status, page) = send(http::Request::get("/").body(bytes::Bytes::new()).unwrap());
  assert!(status == 200 && page.contains("class=\"shown\">Piranesi</p>"), "{status} {page}");
  let (status, hello) = send(http::Request::post("/api").header("content-type", "application/json").body(bytes::Bytes::from(r#"{"name":"Cy"}"#)).unwrap());
  assert!(status == 200 && hello.contains("\"Cy\"") && hello.contains("\"1\""), "{status} {hello}");
  std::fs::remove_dir_all(&dir).unwrap();
}
