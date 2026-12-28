//! A stylesheet imported for its effect: the plan names it under each route segment whose module reaches the importer and the bundle compiles it.

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn app(files: &[(&str, &str)]) -> std::path::PathBuf {
  snapfire_fsr_test_internal::use_build_tools();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-sheets-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(dir.join("vendor")).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d"}}"#).unwrap();
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"react":{"version":"18.3.1"},"react-dom":{"version":"18.3.1"}}}"#).unwrap();
  for (name, source) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

#[test]
fn each_route_segment_names_the_sheets_its_module_reaches_and_the_bundle_compiles_them() {
  let dir = app(&[
    ("routes/layout.tsx", "import \"./globals.css\";\n\nexport default function Layout({ children }: { children: React.ReactNode }) {\n  return <main>{children}</main>;\n}\n"),
    ("routes/globals.css", "body { margin: 0; }\n"),
    ("routes/page.tsx", "import { Card } from \"@src/ui/Card\";\n\nexport default function Page() {\n  return <Card title=\"hi\" />;\n}\n"),
    ("routes/plain/page.tsx", "export default function Plain() {\n  return <p>plain</p>;\n}\n"),
    ("src/ui/Card.tsx", "import \"./card.css\";\nimport Badge from \"./Badge.vue\";\n\nexport function Card({ title }: { title: string }) {\n  return <div className=\"card\">{title}<Badge /></div>;\n}\n"),
    ("src/ui/card.css", ".card { color: red; }\n"),
    ("src/ui/Badge.vue", "<template><b class=\"badge\">new</b></template>\n\n<style>\n.badge { color: green; }\n</style>\n"),
  ]);
  let built = snapfire_fsr_cli::build(&dir, &snapfire_fsr_cli::Options::default()).expect("builds");
  let sheets: Vec<(&str, Vec<&str>)> = built.manifest.sheets.iter().map(|row| (row.module.as_str(), row.sheets.iter().map(String::as_str).collect())).collect();
  assert_eq!(sheets, [("routes/layout.tsx#default", vec!["routes/globals.css"]), ("routes/page.tsx#default", vec!["src/ui/card.css", "src/ui/Badge.vue.css"])]);
  let tsconfig = built.files.iter().find(|(f, _)| f == "tsconfig.build.json").map(|(_, text)| text.as_str()).unwrap();
  assert!(tsconfig.contains("\"routes/globals.css\"") && tsconfig.contains("\"src/ui/card.css\""), "{tsconfig}");
  assert!(built.browser_files.iter().any(|f| f == "src/ui/card.css"), "fsr test compiles it with the modules: {:?}", built.browser_files);
  std::fs::remove_dir_all(&dir).unwrap();
}

/// REQUESTS 11.152.
#[test]
fn a_css_module_scopes_its_classes_in_the_markup_and_in_the_sheets_the_page_links() {
  use http_body_util::BodyExt as _;
  use snapfire_compiler_wire::css_modules::scoped;
  snapfire_fsr_test_internal::use_build_tools();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-css-modules-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  snapfire_fsr_cli::new::create(&root, snapfire_fsr_cli::new::NewOptions::default().fetch(false)).unwrap();
  let app = root.join("app");
  std::fs::remove_dir_all(app.join("routes")).unwrap();
  for (name, source) in [
    ("routes/page.tsx", "import styles from \"./page.module.css\";\nimport { Note } from \"@src/ui/Note\";\n\nexport default function Page() {\n  return (\n    <main className={styles.card}>\n      <h1 className={`${styles.title} wide`}>Shelf</h1>\n      <Note />\n    </main>\n  );\n}\n"),
    ("routes/page.module.css", ".card {\n  padding: 1rem;\n}\n\n.title {\n  composes: card;\n  color: red;\n}\n"),
    ("src/ui/Note.tsx", "import styles from \"./note.module.css\";\n\nexport function Note() {\n  return <p className={styles.card}>note</p>;\n}\n"),
    ("src/ui/note.module.css", ".card {\n  composes: base from \"../shared.module.css\";\n  color: blue;\n}\n"),
    ("src/shared.module.css", ".base {\n  margin: 0;\n}\n"),
  ] {
    let path = app.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  snapfire_fsr_cli::dev::emit(&app, snapfire_fsr_cli::dev::DevOptions::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  let host = snapfire_fsr_host::Host::from_config(snapfire_fsr_host::config::Config::load(&root).unwrap()).unwrap().build().unwrap();
  let body = tokio::runtime::Runtime::new().unwrap().block_on(async {
    let response = host.handle(http::Request::get("/").body(bytes::Bytes::new()).unwrap()).await;
    assert_eq!(response.status().as_u16(), 200);
    String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned()
  });
  let (page, note, shared) = ("routes/page.module.css", "src/ui/note.module.css", "src/shared.module.css");
  let markup = &body[body.find("<body").unwrap_or(0)..];
  assert!(markup.contains(&format!("<main class=\"{}\">", scoped(page, "card"))), "{markup}");
  assert!(markup.contains(&format!("<h1 class=\"{} {} wide\">", scoped(page, "title"), scoped(page, "card"))), "a class answers what it composes: {markup}");
  assert!(markup.contains(&format!("<p class=\"{} {}\">note</p>", scoped(note, "card"), scoped(shared, "base"))), "two modules may both write `.card`: {markup}");
  for sheet in [page, note, shared] {
    let stem = sheet.trim_end_matches(".css");
    assert!(body.contains("<link") && body.contains(stem), "the document links {sheet}: {}", &body[..body.find("<body").unwrap_or(body.len())]);
    let compiled = std::fs::read_to_string(app.join("dist").join(sheet)).unwrap_or_else(|e| panic!("dist/{sheet}: {e}"));
    let class = if sheet == shared { "base" } else { "card" };
    assert!(compiled.contains(&format!(".{}", scoped(sheet, class))), "{sheet} compiled to the names the markup carries: {compiled}");
  }
  std::fs::remove_dir_all(&root).unwrap();
}

/// REQUESTS 11.152.
#[test]
fn a_sites_css_module_is_named_under_the_sites_name_in_the_plan_and_in_the_sheet() {
  use snapfire_compiler_wire::css_modules::{key, scoped};
  use snapfire_fsr_cli::new::{create, NewOptions};
  snapfire_fsr_test_internal::use_build_tools();
  let base = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-css-modules-site-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&base);
  let (shell, site) = (base.join("shell"), base.join("handbook"));
  create(&shell, NewOptions::default().fetch(false)).unwrap();
  create(&site, NewOptions::default().fetch(false)).unwrap();
  snapfire_fsr_cli::sites::link(&shell, &site, "/handbook", None).unwrap();
  let emit = |app: &std::path::Path| snapfire_fsr_cli::dev::emit(app, snapfire_fsr_cli::dev::DevOptions::beside(app)).unwrap_or_else(|e| panic!("{} builds: {e}", app.display()));
  emit(&shell.join("app"));
  let app = site.join("app");
  std::fs::write(app.join("routes/page.tsx"), "import styles from \"./page.module.css\";\n\nexport default function Page() {\n  return <main className={styles.card}>handbook</main>;\n}\n").unwrap();
  std::fs::write(app.join("routes/page.module.css"), ".card {\n  padding: 1rem;\n}\n").unwrap();
  emit(&app);
  let named = scoped(&key(Some("handbook"), "routes/page.module.css"), "card");
  assert_ne!(named, scoped("routes/page.module.css", "card"), "the shell's module at the same path has another name");
  let plan = std::fs::read_to_string(app.join("generated/plan.sexp")).unwrap();
  assert!(plan.contains(&named), "the plan carries {named}: {}", plan.lines().filter(|line| line.contains("page_card")).collect::<Vec<_>>().join("\n"));
  let sheet = std::fs::read_to_string(app.join("dist/routes/page.module.css")).unwrap();
  assert!(sheet.contains(&format!(".{named}")), "{sheet}");
  std::fs::remove_dir_all(&base).unwrap();
}

/// REQUESTS 11.152.
#[test]
fn a_svelte_and_a_vue_page_read_a_css_module_from_their_script() {
  use http_body_util::BodyExt as _;
  use snapfire_compiler_wire::css_modules::scoped;
  snapfire_fsr_test_internal::use_build_tools();
  for (name, file, page) in [
    ("svelte", "routes/page.svelte", "<script lang=\"ts\">\n  import styles from \"./page.module.css\";\n</script>\n\n<main class={styles.card}>shelf</main>\n"),
    ("vue", "routes/page.vue", "<script setup lang=\"ts\">\nimport styles from \"./page.module.css\";\n</script>\n\n<template>\n  <main :class=\"styles.card\">shelf</main>\n</template>\n"),
  ] {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-css-modules-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    snapfire_fsr_cli::new::create(&root, snapfire_fsr_cli::new::NewOptions::default().fetch(false)).unwrap();
    let app = root.join("app");
    std::fs::remove_dir_all(app.join("routes")).unwrap();
    std::fs::create_dir_all(app.join("routes")).unwrap();
    std::fs::write(app.join(file), page).unwrap();
    std::fs::write(app.join("routes/page.module.css"), ".card {\n  padding: 1rem;\n}\n").unwrap();
    snapfire_fsr_cli::dev::emit(&app, snapfire_fsr_cli::dev::DevOptions::beside(&app)).unwrap_or_else(|e| panic!("{name} builds: {e}"));
    let host = snapfire_fsr_host::Host::from_config(snapfire_fsr_host::config::Config::load(&root).unwrap()).unwrap().build().unwrap();
    let body = tokio::runtime::Runtime::new().unwrap().block_on(async {
      let response = host.handle(http::Request::get("/").body(bytes::Bytes::new()).unwrap()).await;
      String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned()
    });
    let named = scoped("routes/page.module.css", "card");
    assert!(body.contains(&format!("<main class=\"{named}\">shelf</main>")), "{name}: {}", &body[body.find("<body").unwrap_or(0)..]);
    assert!(body.contains("routes/page.module"), "{name} links the sheet: {}", &body[..body.find("<body").unwrap_or(body.len())]);
    assert!(std::fs::read_to_string(app.join("dist/routes/page.module.css")).unwrap().contains(&format!(".{named}")));
    std::fs::remove_dir_all(&root).unwrap();
  }
}
