//! A `#[service]` contract taken from the application's built binary, with records from another crate.

use std::path::{Path, PathBuf};

use snapfire_fsr_cli::{build, dev, emit, DevOptions, Options};

const FSR: &str = env!("CARGO_MANIFEST_DIR");

fn dep(name: &str) -> String {
  let dir = Path::new(FSR).join("..").join(name).canonicalize().unwrap();
  format!("snapfire_fsr_{name} = {{ path = {:?} }}\n", dir.display().to_string())
}

fn deps() -> String {
  ["core", "macros", "runtime", "service"].iter().map(|name| dep(name)).collect::<String>() + "futures-util = \"0.3\"\n"
}

const DOMAIN: &str = "use snapfire_fsr_macros::Record;\n\n#[derive(Record)]\npub struct Task {\n  pub title: String,\n  pub created_at: i64,\n}\n\n#[derive(Record)]\npub enum Layout {\n  Table,\n  Board,\n}\n";

const MAIN: &str = "use std::sync::Arc;\n\nuse domain::{Layout, Task};\nuse snapfire_fsr_macros::service;\n\n#[derive(Clone)]\npub struct Views;\n\n#[service]\nimpl Views {\n  pub fn tasks(&self) -> Vec<Task> {\n    Vec::new()\n  }\n\n  pub fn layout(&self) -> Layout {\n    Layout::Board\n  }\n}\n\nfn main() {\n  let _ = snapfire_fsr_service::Services::builder().transport(\"views\", Arc::new(Views)).build();\n  std::thread::sleep(std::time::Duration::from_secs(600));\n}\n";

fn project(tag: &str) -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-linked-{tag}-{}-{nanos}", std::process::id()));
  let files = [
    ("Cargo.toml", format!("[package]\nname = \"views\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[workspace]\nmembers = [\"domain\"]\n\n[dependencies]\ndomain = {{ path = \"domain\" }}\n{}", deps())),
    ("src/main.rs", MAIN.to_owned()),
    ("domain/Cargo.toml", format!("[package]\nname = \"domain\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[dependencies]\n{}", deps())),
    ("domain/src/lib.rs", DOMAIN.to_owned()),
    ("app/routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n".to_owned()),
    ("app/importmap.json", r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d"}}"#.to_owned()),
    ("app/vendor/.fsr-vendor.json", r#"{"packages":{"react":{"version":"18.3.1"},"react-dom":{"version":"18.3.1"}}}"#.to_owned()),
  ];
  for (rel, text) in files {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  std::fs::copy(Path::new(FSR).join("../Cargo.lock"), root.join("Cargo.lock")).unwrap();
  root
}

/// One target directory for every run of these tests, so a run after the first builds only the two crates.
fn shared_target() {
  let target = std::env::temp_dir().join("fsr-cli-linked-target");
  // SAFETY: each nextest test is its own process and nothing else reads the environment while this test sets it.
  unsafe { std::env::set_var("CARGO_TARGET_DIR", target) };
}

fn generated(built: &snapfire_fsr_cli::Built, rel: &str) -> String {
  built.files.iter().find(|(name, _)| name == rel).map(|(_, text)| text.clone()).unwrap_or_else(|| panic!("no {rel}"))
}

#[test]
fn a_service_naming_records_from_another_crate_is_typed_from_the_built_binary() {
  shared_target();
  let root = project("typed");
  let app = root.join("app");
  assert!(dev::refresh_linked(&app).unwrap(), "the first refresh builds and asks");
  let built = build(&app, &Options::default()).unwrap();
  assert_eq!(built.report.services, vec![("views".to_owned(), "src/main.rs".to_owned())]);
  let declarations = generated(&built, "generated/services.d.ts");
  for expected in ["export interface Task {\n  title: string;\n  createdAt: bigint;\n}", "export type Layout =\n  | { tag: \"table\" }\n  | { tag: \"board\" };", "    tasks(): Promise<Task[]>;", "    layout(): Promise<Layout>;"] {
    assert!(declarations.contains(expected), "missing {expected} in {declarations}");
  }
  assert!(generated(&built, "generated/contracts/rust.json").contains("\"createdAt\""));
  assert!(!dev::refresh_linked(&app).unwrap(), "nothing changed, so nothing is built");

  std::fs::write(root.join("domain/src/lib.rs"), DOMAIN.replace("  pub created_at: i64,\n", "  pub created_at: i64,\n  pub done: bool,\n")).unwrap();
  let stale = build(&app, &Options::default()).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(stale.contains("rust.linked is missing or older than the Rust sources"), "{stale}");
  assert!(dev::refresh_linked(&app).unwrap(), "an edit to the other crate is a stale contract");
  let declarations = generated(&build(&app, &Options::default()).unwrap(), "generated/services.d.ts");
  assert!(declarations.contains("  done: boolean;"), "{declarations}");
  let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_build_script_cannot_build_the_application_of_a_crate_with_a_service() {
  let root = project("script");
  let refused = emit(&root.join("app"), DevOptions::default()).err().map(|e| e.to_string()).unwrap_or_default();
  assert!(refused.contains("has a `#[service]`") && refused.contains("run `fsr build`"), "{refused}");
  let _ = std::fs::remove_dir_all(&root);
}
