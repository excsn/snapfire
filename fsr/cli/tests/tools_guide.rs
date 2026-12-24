//! `[tools] guide`: the build reads the named guide and writes its chapters into `generated/tools.json`.

use serde_json::{Value, json};

static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

const GUIDE: &str = "# Shouter\n\nIntro.\n\n## Quick Start\n\nShout a word.\n\n### Shouting Louder\n\nGive `times`.\n\n```sh\n## not a heading\n```\n";

fn app(tools: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-tools-guide-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(dir.join("vendor")).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d"}}"#).unwrap();
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"react":{"version":"18.3.1"},"react-dom":{"version":"18.3.1"}}}"#).unwrap();
  std::fs::write(dir.join("fsr.common.toml"), format!("[app]\ndir = \".\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"k\"\n{tools}")).unwrap();
  for (name, source) in [("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n")].iter().chain(files) {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

fn manifest(built: &snapfire_fsr_cli::Built) -> Value {
  let text = built.files.iter().find(|(f, _)| f == snapfire_fsr_host::tools::TOOLS_FILE).map(|(_, text)| text.as_str()).expect("tools.json is written");
  serde_json::from_str(text).unwrap()
}

#[test]
fn the_named_guide_is_written_into_tools_json_chapter_by_chapter() {
  let dir = app("\n[tools]\nguide = \"GUIDE.md\"\n", &[("GUIDE.md", GUIDE)]);
  let built = snapfire_fsr_cli::build(&dir, &snapfire_fsr_cli::Options::default()).expect("builds");
  assert_eq!(
    manifest(&built)["guide"],
    json!([
      {"title": "Quick Start", "text": "Shout a word."},
      {"title": "Shouting Louder", "text": "Give `times`.\n\n```sh\n## not a heading\n```"},
    ])
  );
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn without_a_guide_tools_json_has_no_guide_key() {
  let dir = app("", &[]);
  let built = snapfire_fsr_cli::build(&dir, &snapfire_fsr_cli::Options::default()).expect("builds");
  assert!(manifest(&built).get("guide").is_none());
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_guide_that_is_not_there_is_refused_by_name() {
  let dir = app("\n[tools]\nguide = \"MISSING.md\"\n", &[]);
  let err = snapfire_fsr_cli::build(&dir, &snapfire_fsr_cli::Options::default()).err().expect("refused").to_string();
  assert!(err.contains("tools.guide") && err.contains("MISSING.md"), "{err}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_guide_with_no_chapter_is_refused() {
  let dir = app("\n[tools]\nguide = \"GUIDE.md\"\n", &[("GUIDE.md", "# Shouter\n\nOnly an intro.\n")]);
  let err = snapfire_fsr_cli::build(&dir, &snapfire_fsr_cli::Options::default()).err().expect("refused").to_string();
  assert!(err.contains("tools.guide") && err.contains("##"), "{err}");
  std::fs::remove_dir_all(&dir).unwrap();
}
