//! A module the import map names that `fsr add` did not vendor is typed from the declarations beside its file.

use std::path::PathBuf;

fn app(tag: &str) -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-vendored-declarations-{tag}-{}", std::process::id()));
  let files = [
    ("importmap.json", r#"{ "imports": { "widgets": "/static/js/vendor/widgets/index.js", "widgets/button": "/static/js/vendor/widgets/button.js" } }"#),
    ("vendor/widgets/index.js", "export const ready = true;\n"),
    ("vendor/widgets/index.d.ts", "export declare const ready: boolean;\n"),
    ("vendor/widgets/button.js", "export const label = \"go\";\n"),
    ("vendor/widgets/button.d.ts", "export declare const label: string;\n"),
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
  ];
  for (rel, text) in files {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  dir
}

#[test]
fn a_module_fsr_did_not_vendor_is_typed_from_the_declarations_beside_it() {
  let dir = app("typed");
  let missing = snapfire_fsr_cli::types::Declarations::read(&dir).unwrap().missing();
  assert!(missing.contains(&"widgets".to_owned()), "{missing:?}");
  snapfire_fsr_cli::types::fetch_missing(&dir).unwrap();
  assert!(dir.join("types/widgets/index.d.ts").is_file() && dir.join("types/widgets/button.d.ts").is_file());
  let missing = snapfire_fsr_cli::types::Declarations::read(&dir).unwrap().missing();
  assert!(!missing.contains(&"widgets".to_owned()), "{missing:?}");
  let _ = std::fs::remove_dir_all(&dir);
}
