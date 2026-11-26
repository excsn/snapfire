//! `tailwind/unlisted-class`: which class values the build lists for Tailwind and what it says about the rest.

use std::path::PathBuf;

use snapfire_fsr_cli::{build, Options};

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn app(files: &[(&str, &str)]) -> PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-tailwind-lint-{}-{n}", std::process::id()));
  std::fs::create_dir_all(dir.join("routes")).unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d"}}"#).unwrap();
  std::fs::create_dir_all(dir.join("vendor")).unwrap();
  std::fs::write(dir.join("vendor/.fsr-vendor.json"), r#"{"packages":{"react":{"version":"18.3.1"},"react-dom":{"version":"18.3.1"}}}"#).unwrap();
  for (name, source) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

fn lint(dir: &PathBuf) -> (usize, Vec<String>, String) {
  let built = build(dir, &Options::default()).unwrap();
  let (count, unlisted) = built.report.tailwind.clone().expect("the app uses Tailwind");
  let classes = built.files.iter().find(|(name, _)| name == "generated/tailwind.classes").map(|(_, text)| text.clone()).unwrap_or_default();
  (count, unlisted.into_iter().map(|(_, value)| value).collect(), classes + &built.report.to_string())
}

const STYLES: &str = "@import \"tailwindcss\";\n";

const CHIPS: &str = "export function rarityChip(rarity: string): string {\n  if (rarity === \"epic\") {\n    return \"bg-purple-500 text-white\";\n  }\n  if (rarity === \"rare\") {\n    return \"bg-sky-500\";\n  }\n  return \"bg-stone-200\";\n}\n\nexport const tone = (on: boolean) => (on ? \"text-emerald-600\" : \"text-stone-400\");\n";

#[test]
fn a_helper_whose_returns_are_all_literals_is_listed_at_each_call() {
  let page = "import { rarityChip, tone } from \"../src/chips\";\nexport default function Page({ rarity, on }: { rarity: string; on: boolean }) {\n  return <p className={rarityChip(rarity)}><span className={tone(on)}>x</span></p>;\n}\n";
  let dir = app(&[("styles/app.css", STYLES), ("src/chips.ts", CHIPS), ("routes/page.tsx", page)]);
  let (_, unlisted, classes) = lint(&dir);
  assert!(unlisted.is_empty(), "{unlisted:?}");
  for class in ["bg-purple-500", "text-white", "bg-sky-500", "bg-stone-200", "text-emerald-600", "text-stone-400"] {
    assert!(classes.lines().any(|line| line.split('\t').next() == Some(class)), "{class} in {classes}");
  }
  let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_template_value_an_inline_source_lists_is_not_reported() {
  let page = "export default function Page({ rarity, data }: { rarity: string; data: { cls: string } }) {\n  return <p className={`chip rarity-${rarity}`}><span className={data.cls}>x</span></p>;\n}\n";
  let listed = "@import \"tailwindcss\";\n@source inline(\"rarity-{common,rare,epic}\");\n";
  let dir = app(&[("styles/app.css", listed), ("routes/page.tsx", page)]);
  let (_, unlisted, report) = lint(&dir);
  assert_eq!(unlisted, ["props.data.cls"], "the template is covered by the inline source, the field read is not");
  assert!(!report.contains("@source inline"), "a value with no fixed text is not told to use @source inline: {report}");

  let unlisted_dir = app(&[("styles/app.css", STYLES), ("routes/page.tsx", page)]);
  let (_, unlisted, report) = lint(&unlisted_dir);
  assert_eq!(unlisted, ["`chip rarity-${props.rarity}`", "props.data.cls"]);
  assert!(report.contains("@source inline"), "a template's hint names @source inline: {report}");
  let _ = std::fs::remove_dir_all(&dir);
  let _ = std::fs::remove_dir_all(&unlisted_dir);
}
