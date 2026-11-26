//! A module an xwpm application declares, `<owner>/<name>` with no `@`, is one package with the declarations its vendored copy carries.

use std::path::PathBuf;

fn app(tag: &str) -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-xwpm-modules-{tag}-{}", std::process::id()));
  let files = [
    ("xwpm.wmf", "vendor    = vendor\nbase      = /static/js/vendor\nimportmap = importmap.json\ntypes     = types\n\n[modules]\nexcsn/sun-ui = path:../sun-ui\n"),
    ("importmap.json", r#"{ "imports": { "excsn/sun-ui": "/static/js/vendor/excsn/sun-ui/index.js", "excsn/sun-ui/button": "/static/js/vendor/excsn/sun-ui/button.js" } }"#),
    ("vendor/excsn/sun-ui/index.js", "export const ready = true;\n"),
    ("vendor/excsn/sun-ui/index.d.ts", "export declare const ready: boolean;\n"),
    ("vendor/excsn/sun-ui/button.js", "export const label = \"go\";\n"),
    ("vendor/excsn/sun-ui/button.d.ts", "export declare const label: string;\n"),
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
fn a_declared_module_is_named_whole_in_the_import_map() {
  let dir = app("named");
  let layout = snapfire_fsr_cli::xwpm::Layout::of(&dir).unwrap();
  assert_eq!(snapfire_fsr_cli::vendor::import_map_packages(&dir, &layout).unwrap(), ["excsn/sun-ui"]);
  let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_declared_module_is_typed_from_its_vendored_declarations() {
  let dir = app("typed");
  let missing = snapfire_fsr_cli::types::Declarations::read(&dir).unwrap().missing();
  assert!(missing.contains(&"excsn/sun-ui".to_owned()) && !missing.contains(&"excsn".to_owned()), "{missing:?}");
  snapfire_fsr_cli::types::fetch_missing(&dir).unwrap();
  assert!(dir.join("types/excsn/sun-ui/index.d.ts").is_file() && dir.join("types/excsn/sun-ui/button.d.ts").is_file());
  let missing = snapfire_fsr_cli::types::Declarations::read(&dir).unwrap().missing();
  assert!(!missing.iter().any(|package| package.starts_with("excsn")), "{missing:?}");
  let _ = std::fs::remove_dir_all(&dir);
}
