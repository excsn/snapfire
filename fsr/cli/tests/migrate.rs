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

/// REQUESTS 11.141.
#[test]
fn a_nuxt_application_translated_with_vue_i18n_serves_each_locale_from_fsrs_catalogs() {
  use http_body_util::BodyExt as _;
  snapfire_fsr_test_internal::use_tree_tools();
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
  let app = to.join("app");
  let built = snapfire_fsr_cli::build(&app, &snapfire_fsr_cli::Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  snapfire_fsr_cli::write(&app, &built).unwrap();
  let host = snapfire_fsr_host::Host::from_config(snapfire_fsr_host::config::Config::load(&to).unwrap()).unwrap().build().unwrap();
  let get = |path: &str| {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
      let response = host.handle(http::Request::get(path).body(bytes::Bytes::new()).unwrap()).await;
      (response.status().as_u16(), String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned())
    })
  };
  let (status, english) = get("/");
  assert_eq!(status, 200, "{english}");
  assert!(english.contains("<h1>The shelf</h1>") && english.contains("3 books") && english.contains("Kept by Ada"), "{}", &english[english.find("<body").unwrap_or(0)..]);
  let (status, french) = get("/fr");
  assert_eq!(status, 200, "{french}");
  assert!(french.contains("L&#39;étagère") || french.contains("L'étagère"), "{}", &french[french.find("<body").unwrap_or(0)..]);
  assert!(french.contains("3 livres") && french.contains("Tenue par Ada"), "{}", &french[french.find("<body").unwrap_or(0)..]);
  std::fs::remove_dir_all(&dir).unwrap();
}
