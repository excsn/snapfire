use predicates::prelude::*;
use std::fs;

mod common;
use common::Fixture;

use crate::common::{get_snapfirec_cmd, run_snapfirec};

#[test]
fn test_nesting_is_flattened() {
  let fixture = Fixture::new("css-processing");

  let mut cmd = get_snapfirec_cmd();
  run_snapfirec(cmd.arg("--root").arg(fixture.root()));

  let output_file = fixture.root().join("dist/styles.css");
  assert!(predicate::path::exists().eval(&output_file));

  let content = fs::read_to_string(output_file).unwrap();

  assert!(content.contains("body .container"));
  assert!(!content.contains("/*"));
}

#[test]
fn test_plain_css_output_is_readable() {
  let fixture = Fixture::new("css-processing");

  let mut cmd = get_snapfirec_cmd();
  run_snapfirec(cmd.arg("--root").arg(fixture.root()));

  let content = fs::read_to_string(fixture.root().join("dist/styles.css")).unwrap();

  assert!(content.contains('\n'));
  assert!(content.contains("  padding: 20px;"));
  assert!(!predicate::path::exists().eval(&fixture.root().join("dist/styles.min.css")));
}

#[test]
fn test_minified_css_is_an_additional_file() {
  let fixture = Fixture::new("css-processing");

  let mut cmd = get_snapfirec_cmd();
  run_snapfirec(cmd.arg("--root").arg(fixture.root()).arg("--minify"));

  let readable = fs::read_to_string(fixture.root().join("dist/styles.css")).unwrap();
  let minified = fs::read_to_string(fixture.root().join("dist/styles.min.css")).unwrap();

  assert!(readable.contains('\n'));
  // Minification normalises declaration order, so `margin` overtakes `padding` here.
  assert_eq!(
    minified.trim(),
    "body{font-family:sans-serif}body .container{margin:0 auto;padding:20px}"
  );
}

#[test]
fn test_the_minified_stylesheet_imports_the_minified_graph() {
  let fixture = Fixture::new("css-import-graph");

  let mut cmd = get_snapfirec_cmd();
  run_snapfirec(cmd.arg("--root").arg(fixture.root()).arg("--minify"));

  let dist = fixture.root().join("dist");
  let minified = fs::read_to_string(dist.join("kit.min.css")).unwrap();

  for specifier in ["./base.min.css", "./layout.min.css"] {
    assert!(minified.contains(specifier), "{specifier} missing");
    assert!(
      predicate::path::exists().eval(&dist.join(specifier.trim_start_matches("./"))),
      "{specifier} is referenced but was never emitted"
    );
  }

  assert!(!minified.contains("\"./base.css\""));
  assert!(!minified.contains("\"./layout.css\""));
}

#[test]
fn test_the_readable_stylesheet_keeps_the_readable_graph() {
  let fixture = Fixture::new("css-import-graph");

  let mut cmd = get_snapfirec_cmd();
  run_snapfirec(cmd.arg("--root").arg(fixture.root()).arg("--minify"));

  let readable = fs::read_to_string(fixture.root().join("dist/kit.css")).unwrap();

  assert!(readable.contains("./base.css"));
  assert!(readable.contains("./layout.css"));
  assert!(!readable.contains(".min.css"));
}

#[test]
fn test_an_absolute_import_is_left_alone_in_both_graphs() {
  let fixture = Fixture::new("css-import-graph");

  let mut cmd = get_snapfirec_cmd();
  run_snapfirec(cmd.arg("--root").arg(fixture.root()).arg("--minify"));

  let dist = fixture.root().join("dist");

  for name in ["kit.css", "kit.min.css"] {
    let content = fs::read_to_string(dist.join(name)).unwrap();
    assert!(
      content.contains("https://fonts.example.com/inter.css"),
      "{name} lost the absolute import"
    );
  }
}

#[test]
fn a_stylesheet_imported_for_its_effect_leaves_the_module_and_is_listed_in_the_facts() {
  let fixture = Fixture::new("sheet-imports");

  let mut cmd = get_snapfirec_cmd();
  run_snapfirec(cmd.arg("--root").arg(fixture.root()).arg("--minify"));

  let dist = fixture.root().join("dist");
  for module in ["card.js", "card.min.js"] {
    let emitted = fs::read_to_string(dist.join(module)).unwrap();
    assert!(!emitted.contains("card.css") && !emitted.contains("card.min.css"), "{module}: {emitted}");
    assert!(emitted.contains("label"), "{module}: {emitted}");
  }
  assert!(predicate::path::exists().eval(&dist.join("card.css")));
  let facts: serde_json::Value = serde_json::from_str(&fs::read_to_string(dist.join(".snapfire-build.json")).unwrap()).unwrap();
  assert_eq!(facts["sheets"], serde_json::json!({ "card.js": ["card.css"] }), "{facts}");
}

#[test]
fn test_readable_css_defines_the_light_dark_switches_it_lowers_to() {
  let fixture = Fixture::new("light-dark");

  let mut cmd = get_snapfirec_cmd();
  run_snapfirec(cmd.env("BROWSERSLIST", "chrome 100").arg("--root").arg(fixture.root()));

  let readable = fs::read_to_string(fixture.root().join("dist/scheme.css")).unwrap();

  assert!(readable.contains("var(--lightningcss-light"), "{readable}");
  assert!(readable.contains("--lightningcss-light: initial"), "{readable}");
  assert!(readable.contains("prefers-color-scheme: dark"), "{readable}");
  assert!(readable.contains("\n  --surface: "), "{readable}");
}

#[test]
fn test_minified_css_defines_the_light_dark_switches_it_lowers_to() {
  let fixture = Fixture::new("light-dark");

  let mut cmd = get_snapfirec_cmd();
  run_snapfirec(cmd.env("BROWSERSLIST", "chrome 100").arg("--root").arg(fixture.root()).arg("--minify"));

  let minified = fs::read_to_string(fixture.root().join("dist/scheme.min.css")).unwrap();

  assert!(minified.contains("var(--lightningcss-light"), "{minified}");
  assert!(minified.contains("--lightningcss-light:initial"), "{minified}");
  assert!(minified.contains("prefers-color-scheme:dark"), "{minified}");
}

#[test]
fn a_reader_that_opened_an_output_before_a_rebuild_reads_the_whole_output_it_opened() {
  use std::io::Read;
  let fixture = Fixture::new("css-processing");
  run_snapfirec(get_snapfirec_cmd().arg("--root").arg(fixture.root()));
  let output = fixture.root().join("dist/styles.css");
  let first = fs::read(&output).unwrap();
  let mut held = fs::File::open(&output).unwrap();

  let source = fixture.root().join("input/styles.css");
  let edited = format!("{}\n.added {{ color: red }}\n", fs::read_to_string(&source).unwrap());
  fs::write(&source, edited).unwrap();
  run_snapfirec(get_snapfirec_cmd().arg("--root").arg(fixture.root()));

  let mut read = Vec::new();
  held.read_to_end(&mut read).unwrap();
  assert_eq!(String::from_utf8_lossy(&read), String::from_utf8_lossy(&first), "a server streaming the file it opened sends one build's bytes, never the next build's written over them");
  assert!(fs::read_to_string(&output).unwrap().contains(".added"), "the path names the new build");
}

#[test]
fn a_plain_stylesheet_importing_a_file_the_build_does_not_compile_is_named() {
  let fixture = Fixture::new("css-stray-import");

  let mut cmd = get_snapfirec_cmd();
  let output = run_snapfirec(cmd.arg("--root").arg(fixture.root())).get_output().clone();
  let stderr = String::from_utf8_lossy(&output.stderr);

  let warnings: Vec<&str> = stderr.lines().filter(|line| line.contains("@import")).collect();
  assert_eq!(warnings.len(), 1, "{stderr}");
  assert!(warnings[0].contains("app.css") && warnings[0].contains("../vendor/alerts.css"), "{stderr}");
}

#[test]
fn a_css_module_is_compiled_with_scoped_class_names_and_its_import_answers_them() {
  use snapfire_compiler_wire::css_modules::scoped;
  let fixture = Fixture::new("css-modules");

  let mut cmd = get_snapfirec_cmd();
  run_snapfirec(cmd.arg("--root").arg(fixture.root()).arg("--minify"));

  let dist = fixture.root().join("dist");
  // A module is named by its path under the root directory the build compiles, `input` here.
  let (card, shared) = ("ui/card.module.css", "shared.module.css");
  for name in ["ui/card.module.css", "ui/card.module.min.css"] {
    let sheet = fs::read_to_string(dist.join(name)).unwrap();
    for class in ["title", "badge", "lead", "my-note"] {
      assert!(sheet.contains(&format!(".{}", scoped(card, class))), "{name} has no scoped `{class}`: {sheet}");
    }
    assert!(sheet.contains(".plain") && !sheet.contains(".title") && !sheet.contains("composes"), "{name}: {sheet}");
  }
  assert!(fs::read_to_string(dist.join("shared.module.css")).unwrap().contains(&format!(".{}", scoped(shared, "base"))));

  for module in ["ui/card.js", "ui/card.min.js"] {
    let emitted = fs::read_to_string(dist.join(module)).unwrap();
    assert!(!emitted.contains("module.css") && !emitted.contains("module.min.css"), "{module} still imports the sheet: {emitted}");
    assert!(emitted.contains(&format!("\"{} {}\"", scoped(card, "badge"), scoped(card, "title"))), "{module}: a class answers what it composes: {emitted}");
    assert!(emitted.contains(&format!("\"{} {}\"", scoped(card, "lead"), scoped(shared, "base"))), "{module}: a class answers what it composes from another module: {emitted}");
    assert!(emitted.contains(&format!("\"{}\"", scoped(card, "my-note"))), "{module}: {emitted}");
  }
  let facts: serde_json::Value = serde_json::from_str(&fs::read_to_string(dist.join(".snapfire-build.json")).unwrap()).unwrap();
  assert_eq!(facts["sheets"], serde_json::json!({ "ui/card.js": ["ui/card.module.css", "shared.module.css"] }), "{facts}");

  let scope = Fixture::new("css-modules");
  let mut cmd = get_snapfirec_cmd();
  run_snapfirec(cmd.arg("--root").arg(scope.root()).arg("--css-module-scope").arg("blog"));
  let named = scoped(&snapfire_compiler_wire::css_modules::key(Some("blog"), card), "title");
  assert_ne!(named, scoped(card, "title"));
  for emitted in ["ui/card.module.css", "ui/card.js"] {
    let text = fs::read_to_string(scope.root().join("dist").join(emitted)).unwrap();
    assert!(text.contains(&named) && !text.contains(&scoped(card, "title")), "{emitted} under a scope: {text}");
  }
}
