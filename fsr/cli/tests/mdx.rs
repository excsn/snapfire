//! `.mdx` and `.md` in a build: a page route and its `meta`, the component
//! map, the collections module, the browser's copy of each file, highlight
//! classes kept out of Tailwind and what a markdown file leaves out.

use std::path::{Path, PathBuf};

use snapfire_fsr_cli::{build, BuildError, Options};

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// A project with `config/fsr.common.toml` naming `app/`, React in the import map
/// and `files` under the app.
fn project(config: &str, files: &[(&str, &str)]) -> PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-mdx-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  let app = root.join("app");
  std::fs::create_dir_all(app.join("routes")).unwrap();
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::write(root.join("config/fsr.common.toml"), format!("[app]\ndir = \"app\"\n\n{config}")).unwrap();
  std::fs::write(app.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d"}}"#).unwrap();
  std::fs::create_dir_all(app.join("vendor")).unwrap();
  std::fs::write(app.join("vendor/.fsr-vendor.json"), r#"{"packages":{"react":{"version":"19.3.1"},"react-dom":{"version":"19.3.1"}}}"#).unwrap();
  for (name, source) in files {
    let path = app.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  app
}

fn file<'a>(built: &'a snapfire_fsr_cli::Built, rel: &str) -> &'a str {
  built.files.iter().find(|(f, _)| f == rel).map(|(_, text)| text.as_str()).unwrap_or_else(|| panic!("{rel} not written; wrote {:?}", built.files.iter().map(|(f, _)| f).collect::<Vec<_>>()))
}

fn modules(built: &snapfire_fsr_cli::Built) -> Vec<String> {
  built.manifest.components.iter().map(|c| c.module.clone()).collect()
}

fn cleanup(app: &Path) {
  let _ = std::fs::remove_dir_all(app.parent().unwrap());
}

const NOTES: &str = "export const meta = { title: \"Notes\" }\n\n# Notes\n\nSome **text** and {1 + 1}.\n";

#[test]
fn a_page_mdx_is_a_route_whose_meta_is_its_export() {
  let app = project("", &[("routes/notes/page.mdx", NOTES), ("routes/plain/page.md", "# Plain\n\nNo meta here.\n")]);
  let built = build(&app, &Options::default()).expect("builds");
  assert!(built.report.routes.iter().any(|(pattern, _)| pattern == "/notes"), "{:?}", built.report.routes);
  assert!(built.report.routes.iter().any(|(pattern, _)| pattern == "/plain"), "{:?}", built.report.routes);
  assert!(modules(&built).contains(&"routes/notes/page.mdx#default".to_owned()), "{:?}", modules(&built));
  let source = built.manifest.sources.iter().find(|s| s.module.as_deref() == Some("routes/notes/page.mdx")).expect("a source row for the page's meta");
  assert!(source.meta.is_some());
  assert!(!built.manifest.sources.iter().any(|s| s.module.as_deref() == Some("routes/plain/page.md")), "a page with no meta has no source row");
  cleanup(&app);
}

#[test]
fn a_loader_and_an_mdx_page_both_setting_meta_is_refused() {
  let loader = "export async function load() {\n  return {};\n}\nexport const meta = () => ({ title: \"From the loader\" });\n";
  let app = project("", &[("routes/notes/page.mdx", NOTES), ("routes/notes/page.loader.ts", loader)]);
  match build(&app, &Options::default()) {
    Err(BuildError::MetaTwice { module, page }) => {
      assert_eq!(module, "routes/notes/page.loader.ts");
      assert_eq!(page, "routes/notes/page.mdx");
    }
    Err(other) => panic!("{other}"),
    Ok(_) => panic!("built"),
  }
  cleanup(&app);
}

#[test]
fn mdx_components_places_its_components_for_markdown_elements() {
  let components = "function Heading({ id, children }: { id?: string; children?: any }) {\n  return <h2 className=\"heading\" id={id}>{children}</h2>;\n}\nexport function useMDXComponents(components?: Record<string, unknown>) {\n  return { h2: Heading, blockquote: ({ children }: { children?: any }) => <aside>{children}</aside>, ...components };\n}\n";
  let app = project("", &[("routes/page.mdx", "## Mapped\n\n> quoted\n"), ("mdx-components.tsx", components)]);
  let built = build(&app, &Options::default()).expect("builds");
  let modules = modules(&built);
  assert!(modules.contains(&"mdx-components.tsx#Heading".to_owned()), "{modules:?}");
  assert!(modules.contains(&"mdx-components.tsx#__mdx_blockquote".to_owned()), "{modules:?}");
  let copy = file(&built, ".fsr/bundle/routes/page.mdx");
  assert!(copy.contains("import { useMDXComponents as _provideComponents } from \"@app/mdx-components\";"), "{copy}");
  assert!(copy.contains("<_components.h2 id={\"mapped\"}>"), "{copy}");
  cleanup(&app);
}

#[test]
fn a_mdx_components_without_use_mdx_components_is_refused() {
  let app = project("", &[("routes/page.mdx", "# x\n"), ("mdx-components.tsx", "export const components = {};\n")]);
  let error = build(&app, &Options::default()).err().expect("refused").to_string();
  assert!(error.contains("useMDXComponents"), "{error}");
  cleanup(&app);
}

#[test]
fn collections_list_every_content_file_with_its_meta_and_toc() {
  let loader = "import { posts } from \"@generated/content\";\nexport async function load() {\n  return { titles: posts.map((p) => p.meta.title), slugs: posts.map((p) => p.slug) };\n}\n";
  let page = "import type { RootProps } from \"@generated/client\";\nexport default function Index({ titles }: RootProps) {\n  return <ul>{titles.map((t) => <li key={t}>{t}</li>)}</ul>;\n}\n";
  let files = [
    ("routes/page.tsx", page),
    ("routes/page.loader.ts", loader),
    ("content/posts/b-second.mdx", "export const meta = { title: \"Second\" }\n\n## Part\n\nThe second\none, in *short*.\n\nMore.\n"),
    ("content/posts/a-first.md", "# First\n"),
    ("content/posts/notes.txt", "not content"),
  ];
  let app = project("[mdx.collections]\nposts = \"content/posts\"\n", &files);
  let built = build(&app, &Options::default()).expect("builds");
  let content = file(&built, "generated/content.ts");
  assert!(content.contains("import { toc as toc0 } from \"../content/posts/a-first.md\";"), "{content}");
  assert!(content.contains("import { meta as meta1, toc as toc1 } from \"../content/posts/b-second.mdx\";"), "{content}");
  let first = content.find("slug: \"a-first\"").expect("the first entry");
  let second = content.find("slug: \"b-second\"").expect("the second entry");
  assert!(first < second, "{content}");
  assert!(content.contains("{ slug: \"a-first\", file: \"a-first.md\", meta: {}, toc: toc0, excerpt: null }"), "{content}");
  assert!(content.contains("toc: toc1, excerpt: \"The second one, in short.\" }"), "the first paragraph is the excerpt: {content}");
  assert!(!content.contains("notes"), "{content}");
  assert!(built.manifest.sources.iter().any(|s| s.module.as_deref() == Some("routes/page.loader.ts") && s.body.is_some()), "the loader reading the collection lowered");
  assert!(file(&built, "generated/mdx.d.ts").contains("declare module \"*.mdx\""));
  cleanup(&app);
}

#[test]
fn a_collection_lists_the_files_in_its_subdirectories_by_their_path() {
  let files = [
    ("content/plaza/tutorials/1-foundations/010-join.md", "# Join\n"),
    ("content/plaza/tutorials/2-rooms/010-rooms.mdx", "export const meta = { title: \"Rooms\" }\n\nText.\n"),
    ("content/intro.md", "# Intro\n"),
    ("content/.drafts/hidden.md", "# Hidden\n"),
  ];
  let app = project("[mdx.collections]\ntutorials = \"content\"\n", &files);
  let built = build(&app, &Options::default()).expect("builds");
  let content = file(&built, "generated/content.ts");
  assert!(content.contains("{ slug: \"intro\", file: \"intro.md\","), "{content}");
  assert!(content.contains("{ slug: \"plaza/tutorials/1-foundations/010-join\", file: \"plaza/tutorials/1-foundations/010-join.md\","), "{content}");
  assert!(content.contains("from \"../content/plaza/tutorials/2-rooms/010-rooms.mdx\";"), "{content}");
  let join = content.find("1-foundations/010-join\"").expect("the join entry");
  let rooms = content.find("slug: \"plaza/tutorials/2-rooms/010-rooms\"").expect("the rooms entry");
  assert!(join < rooms, "{content}");
  assert!(!content.contains("hidden"), "a dot directory is left out: {content}");
  cleanup(&app);
}

#[test]
fn a_template_import_page_builds_with_one_component_per_file() {
  let loader = "import { posts } from \"@generated/content\";\nimport type { Ctx } from \"@snapfire/fsr/host\";\nexport async function load({ params }: Ctx<\"/post/{slug}\">) {\n  return { slug: params.slug };\n}\nexport const paths = () => posts.map((p) => ({ slug: p.slug }));\n";
  let page = "import type { PostSlugProps } from \"@generated/client\";\nexport default async function Post({ slug }: PostSlugProps) {\n  const { default: Body, meta } = await import(`../../../content/posts/${slug}.mdx`);\n  return <article><h1>{meta.title}</h1><Body /></article>;\n}\n";
  let files = [
    ("routes/post/[slug]/page.tsx", page),
    ("routes/post/[slug]/page.loader.ts", loader),
    ("content/posts/one.mdx", "export const meta = { title: \"One\" }\n\nFirst.\n"),
    ("content/posts/two.mdx", "export const meta = { title: \"Two\" }\n\nSecond.\n"),
  ];
  let app = project("[mdx.collections]\nposts = \"content/posts\"\n", &files);
  let built = build(&app, &Options::default()).expect("builds");
  let modules = modules(&built);
  for module in ["routes/post/[slug]/page.tsx#default", "content/posts/one.mdx#default", "content/posts/two.mdx#default"] {
    assert!(modules.contains(&module.to_owned()), "{module} in {modules:?}");
  }
  cleanup(&app);
}

/// DEFECTS 1.331.
#[test]
fn a_root_page_that_imports_markdown_builds() {
  let page = "import Faq from \"../content/faq.md\";\nexport default function Home() {\n  return <main><Faq /></main>;\n}\n";
  let app = project("", &[("routes/page.tsx", page), ("content/faq.md", "# Questions\n\nAn answer.\n")]);
  let built = build(&app, &Options::default()).expect("builds");
  let modules = modules(&built);
  for module in ["routes/page.tsx#default", "content/faq.md#default"] {
    assert!(modules.contains(&module.to_owned()), "{module} in {modules:?}");
  }
  cleanup(&app);
}

#[test]
fn highlight_classes_stay_out_of_the_tailwind_list() {
  let page = "# Code\n\n```ts\nconst a = 1;\n```\n\n<p className=\"mt-4\">tail</p>\n";
  let app = project("", &[("routes/page.mdx", page), ("styles/app.css", "@import \"tailwindcss\";\n")]);
  let built = build(&app, &Options::default()).expect("builds");
  let classes = file(&built, "generated/tailwind.classes");
  assert!(classes.contains("mt-4\t"), "{classes}");
  assert!(!classes.contains("hl-"), "{classes}");
  assert!(built.manifest.to_sexpr().contains("hl-storage"), "the highlighted spans are in the plan");
  cleanup(&app);
}

#[test]
fn turning_highlighting_off_writes_plain_code() {
  let app = project("[mdx]\nhighlight = false\n", &[("routes/page.mdx", "```ts\nconst a = 1;\n```\n")]);
  let built = build(&app, &Options::default()).expect("builds");
  let plan = built.manifest.to_sexpr();
  assert!(plan.contains("language-ts") && !plan.contains("hl-storage"), "{plan}");
  cleanup(&app);
}

#[test]
fn frontmatter_is_read_only_when_configured() {
  let page = "---\ntitle: From frontmatter\n---\n\n# Body\n";
  let app = project("[mdx]\nfrontmatter = true\n", &[("routes/page.md", page)]);
  let built = build(&app, &Options::default()).expect("builds");
  assert!(built.manifest.sources.iter().any(|s| s.module.as_deref() == Some("routes/page.md") && s.meta.is_some()));
  cleanup(&app);
  let app = project("", &[("routes/page.md", page)]);
  let built = build(&app, &Options::default()).expect("builds");
  assert!(!built.manifest.sources.iter().any(|s| s.module.as_deref() == Some("routes/page.md")), "without the setting the dashes are a rule");
  cleanup(&app);
}

#[test]
fn raw_html_in_markdown_is_reported() {
  let app = project("", &[("routes/page.md", "# A\n\n<div>raw</div>\n")]);
  let built = build(&app, &Options::default()).expect("builds");
  let report = built.report.to_string();
  assert!(report.contains("warning   routes/page.md:3:1: raw HTML in markdown is not rendered"), "{report}");
  cleanup(&app);
}

#[test]
fn an_unknown_mdx_key_is_refused() {
  let app = project("[mdx]\nplugins = [\"remark-gfm\"]\n", &[("routes/page.mdx", "# x\n")]);
  let error = build(&app, &Options::default()).err().expect("refused").to_string();
  assert!(error.contains("mdx: unknown field `plugins`"), "{error}");
  cleanup(&app);
}

#[test]
fn a_residue_in_an_mdx_page_names_its_line() {
  let app = project("[build]\nstrict = true\n", &[("routes/page.mdx", "# Title\n\nNow {window.location.href}.\n")]);
  let error = build(&app, &Options::beside(&app)).err().expect("refused").to_string();
  assert!(error.contains("routes/page.mdx:3:6"), "{error}");
  cleanup(&app);
}

#[test]
fn fsr_use_mdx_writes_the_component_map_and_the_code_sheet() {
  let app = project("", &[("routes/page.tsx", "export default function Page() {\n  return <p>x</p>;\n}\n")]);
  let adopted = snapfire_fsr_cli::direction::adopt(&app, &["mdx".to_owned()], snapfire_fsr_cli::direction::UseOptions::default().fetch(false).example(true)).expect("adopts");
  let written: Vec<String> = adopted.written.iter().map(|p| p.strip_prefix(&app).unwrap().display().to_string()).collect();
  assert!(written.contains(&"mdx-components.tsx".to_owned()), "{written:?}");
  assert!(written.contains(&"styles/code.css".to_owned()), "{written:?}");
  assert!(written.contains(&"routes/notes/page.mdx".to_owned()), "{written:?}");
  let css = std::fs::read_to_string(app.join("styles/code.css")).unwrap();
  assert!(css.contains("[data-sf-scheme=\"dark\"] .hl-code"), "{css}");
  assert!(css.contains(":root:not([data-sf-scheme]) .hl-code"), "{css}");
  assert!(css.contains(".hl-code code { background: none;"), "an application's own code style stops at a highlighted block: {css}");
  assert!(css.contains(".hl-code .hl-meta.hl-output {") && css.contains("hl-prompt { opacity: 0.6; user-select: none; }"), "a session's output and prompts: {css}");
  let built = build(&app, &Options::default()).expect("the example builds");
  assert!(built.report.routes.iter().any(|(pattern, _)| pattern == "/notes"));
  let again = snapfire_fsr_cli::direction::adopt(&app, &["mdx".to_owned()], snapfire_fsr_cli::direction::UseOptions::default().fetch(false).example(false)).expect("adopts again");
  assert!(again.written.is_empty(), "{:?}", again.written);
  assert!(again.present.contains(&"mdx-components.tsx".to_owned()));
  cleanup(&app);
}

#[test]
fn every_coloured_rule_in_the_code_sheet_names_its_scheme() {
  let mut css = snapfire_fsr_cli::direction::code_sheet().expect("built with mdx-highlight");
  while let Some(start) = css.find("/*") {
    let end = css[start..].find("*/").map(|e| start + e + 2).unwrap_or(css.len());
    css.replace_range(start..end, "");
  }
  let scoped = ["[data-sf-scheme=\"light\"] ", "[data-sf-scheme=\"dark\"] ", ":root:not([data-sf-scheme]) "];
  let mut checked = 0;
  for block in css.split('}') {
    let Some((selectors, body)) = block.split_once('{') else { continue };
    if !body.replace("color: inherit", "").contains("color:") || !selectors.contains(".hl-") {
      continue;
    }
    for selector in selectors.split(',') {
      let selector = selector.trim();
      assert!(scoped.iter().any(|s| selector.starts_with(s)), "`{selector}` colours code in every scheme");
      checked += 1;
    }
  }
  assert!(checked > 100, "{checked} selectors checked");
}

/// A shell and a `news` site scaffolded side by side and linked at `/news`. The site lists `content/posts` as `posts`.
fn shell_and_news(tag: &str, shell_files: &[(&str, &str)], posts: &[(&str, &str)]) -> (PathBuf, PathBuf) {
  use snapfire_fsr_cli::new::{create, NewOptions};
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let base = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-mdx-{}-{n}-{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&base);
  let (shell, site) = (base.join("shell"), base.join("news"));
  create(&shell, NewOptions::default().fetch(false)).unwrap();
  create(&site, NewOptions::default().fetch(false)).unwrap();
  snapfire_fsr_cli::sites::link(&shell, &site, "/news", None).unwrap();
  let config = site.join("config/fsr.common.toml");
  std::fs::write(&config, format!("{}\n[mdx]\nfrontmatter = true\n\n[mdx.collections]\nposts = \"content/posts\"\n", std::fs::read_to_string(&config).unwrap())).unwrap();
  for (root, files) in [(&shell, shell_files), (&site, posts)] {
    for (name, source) in files {
      let path = root.join("app").join(name);
      std::fs::create_dir_all(path.parent().unwrap()).unwrap();
      std::fs::write(path, source).unwrap();
    }
  }
  (shell, site)
}

/// Builds the project at `root` as its own configuration says and writes what the build made.
fn built(root: &Path) -> snapfire_fsr_cli::Built {
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("{} builds: {e}", root.display()));
  snapfire_fsr_cli::write(&app, &built).unwrap();
  built
}

fn answer(host: &snapfire_fsr_host::Host, path: &str) -> (u16, String) {
  let req = http::Request::get(path).header("accept", "text/html").body(bytes::Bytes::new()).unwrap();
  tokio::runtime::Runtime::new().unwrap().block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(req).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned())
  })
}

const LATEST_LOADER: &str = "import { content } from \"@snapfire/fsr/host\";\nexport async function load() {\n  const posts = content.collection<{ title?: string }>(\"news:posts\");\n  return { latest: posts.map((p) => ({ slug: p.slug, title: p.meta.title ?? p.slug, excerpt: p.excerpt ?? \"\", parts: p.toc.length })) };\n}\n";

const LATEST_PAGE: &str = "export default function Latest({ latest }: { latest: { slug: string; title: string; excerpt: string; parts: number }[] }) {\n  return <ul>{latest.map((p) => <li key={p.slug}>{p.slug}|{p.title}|{p.excerpt}|{p.parts}</li>)}</ul>;\n}\n";

const SECOND_POST: &str = "export const meta = { title: \"Second\" }\n\n## Part\n\nThe second one.\n";

#[test]
fn a_site_s_build_writes_its_collections_as_data_and_an_app_that_is_no_site_writes_none() {
  let (shell, site) = shell_and_news("data", &[], &[("content/posts/b-second.mdx", SECOND_POST), ("content/posts/a-first.md", "# First\n")]);
  let from_shell = built(&shell);
  assert!(!from_shell.files.iter().any(|(name, _)| name == "generated/collections.json"));
  let from_site = built(&site);
  assert!(!from_site.files.iter().any(|(name, _)| name.contains("published")), "the loader the build read the collections through is not written");
  let written: serde_json::Value = serde_json::from_str(file(&from_site, "generated/collections.json")).unwrap();
  let value = snapfire_fsr_payload::json_to_value(&written).expect("the file is a value as a payload writes one");
  assert_eq!(snapfire_fsr_core::json::to_json(&value).unwrap(), serde_json::json!({ "posts": [
    { "slug": "a-first", "file": "a-first.md", "meta": {}, "toc": [{ "depth": 1, "id": "first", "text": "First" }], "excerpt": null },
    { "slug": "b-second", "file": "b-second.mdx", "meta": { "title": "Second" }, "toc": [{ "depth": 2, "id": "part", "text": "Part" }], "excerpt": "The second one." },
  ] }));
  cleanup(&shell);
}

#[test]
fn a_shell_s_loader_reads_the_collection_a_mounted_site_publishes_and_follows_the_site_when_it_is_mounted_again() {
  let shell_files = [("routes/latest/page.tsx", LATEST_PAGE), ("routes/latest/page.loader.ts", LATEST_LOADER)];
  let (shell, site) = shell_and_news("read", &shell_files, &[("content/posts/b-second.mdx", SECOND_POST), ("content/posts/a-first.md", "# First\n")]);
  built(&shell);
  built(&site);
  let host = snapfire_fsr_sites::mount_all(snapfire_fsr_sites::mountable(snapfire_fsr_host::Host::from(&shell).unwrap())).unwrap().build().unwrap();
  let (status, page) = answer(&host, "/latest");
  assert_eq!(status, 200, "{page}");
  assert!(page.contains("<li>a-first|a-first||1</li><li>b-second|Second|The second one.|1</li>"), "{page}");
  let report = host.report().to_string();
  assert!(report.contains("news                   publishes news:posts (2)"), "the report names what the site publishes: {report}");

  std::fs::write(site.join("app/content/posts/c-third.md"), "---\ntitle: Third\n---\n\nJust in.\n").unwrap();
  built(&site);
  host.reload().unwrap();
  let (_, page) = answer(&host, "/latest");
  assert!(page.contains("<li>c-third|Third|Just in.|0</li>"), "the shell was not built again: {page}");
  cleanup(&shell);
}

#[test]
fn reading_a_collection_no_mounted_site_publishes_fails_the_loader_naming_it_and_the_ones_there_are() {
  let loader = LATEST_LOADER.replace("news:posts", "news:drafts");
  let shell_files = [("routes/latest/page.tsx", LATEST_PAGE), ("routes/latest/page.loader.ts", loader.as_str())];
  let (shell, site) = shell_and_news("absent", &shell_files, &[("content/posts/a-first.md", "# First\n")]);
  built(&shell);
  built(&site);
  let host = snapfire_fsr_sites::mount_all(snapfire_fsr_sites::mountable(snapfire_fsr_host::Host::from(&shell).unwrap())).unwrap().build().unwrap();
  let (status, page) = answer(&host, "/latest");
  assert_eq!(status, 500, "{page}");
  assert!(page.contains("content.collection(&quot;news:drafts&quot;)") || page.contains("content.collection(\"news:drafts\")"), "{page}");
  assert!(page.contains("news:posts"), "the collections this host holds are named: {page}");
  cleanup(&shell);
}
