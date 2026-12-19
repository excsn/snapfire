//! The examples in chapter 205 of the guide typecheck as written.

use std::path::Path;

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::typecheck::{self, Typecheck};
use snapfire_fsr_cli::{build, write, Options};

/// The fenced `ts` blocks of the section headed `heading` in chapter 205.
fn blocks(heading: &str) -> Vec<String> {
  let chapter = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/guide/205-sites.md")).unwrap();
  let start = chapter.find(&format!("## {heading}\n")).unwrap_or_else(|| panic!("no section {heading}"));
  let section = &chapter[start + 3..];
  let section = &section[..section.find("\n## ").unwrap_or(section.len())];
  section.split("```ts\n").skip(1).map(|block| block[..block.find("```").unwrap()].to_owned()).collect()
}

/// Needs `snapfiretc` on PATH, as `fsr build` does.
#[test]
fn the_shells_collection_loader_and_its_test_typecheck() {
  let [loader, test] = <[String; 2]>::try_from(blocks("Reading a site's collection in the shell")).expect("a loader and a test");
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-guide-sites-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false).shell(true)).unwrap();
  let app = root.join("app");
  std::fs::write(app.join("routes/page.loader.ts"), loader).unwrap();
  std::fs::write(app.join("routes/page.tsx"), "import type { RootProps } from \"@generated/client\";\n\nexport default function Index({ latest }: RootProps) {\n  return <ul>{latest.map((post) => <li key={post.slug}>{post.title}</li>)}</ul>;\n}\n").unwrap();
  std::fs::create_dir_all(app.join("tests")).unwrap();
  std::fs::write(app.join("tests/page.test.ts"), test).unwrap();
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let checked = typecheck::run(&app, &Typecheck::default().enabled(true)).unwrap().expect("snapfiretc is on PATH");
  let errors: Vec<String> = checked.diagnostics.iter().filter(|d| d.severity == "error").map(|d| d.to_string()).collect();
  assert!(errors.is_empty(), "{errors:#?}");
  std::fs::remove_dir_all(&root).unwrap();
}
