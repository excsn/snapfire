use std::path::PathBuf;

use snapfire_fsr_cli::types::{foreign_shim, missing, status, tsconfig, write_foreign_shim, TypedPackage, TypesManifest};
use snapfire_fsr_cli::layout::Layout;

/// One directory per call rather than per nanosecond: two tests in this file
/// run in parallel and the clock is coarse enough that they collided.
static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn app() -> PathBuf {
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-types-{}-{nanos}-{n}", std::process::id()));
  std::fs::create_dir_all(dir.join("types/react")).unwrap();
  std::fs::create_dir_all(dir.join("types/@snapfire/fsr/client")).unwrap();
  std::fs::create_dir_all(dir.join("types/sweetalert2")).unwrap();
  std::fs::create_dir_all(dir.join("types/csstype")).unwrap();
  std::fs::write(dir.join("types/react/index.d.ts"), "export = React;").unwrap();
  std::fs::write(dir.join("types/@snapfire/fsr/client/index.d.ts"), "export {};").unwrap();
  std::fs::write(dir.join("types/sweetalert2/sweetalert2.d.ts"), "declare module 'sweetalert2' {}").unwrap();
  std::fs::write(dir.join("types/csstype/index.d.ts"), "export {};").unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"react":"/static/js/vendor/react/react.bundle.mjs","react/jsx-runtime":"/x","sweetalert2":"/y","@snapfire/fsr/client":"/z","lodash":"/w"}}"#).unwrap();
  let mut manifest = TypesManifest::default();
  manifest.packages.insert("react".into(), TypedPackage::new("18.3.31".into(), "@types/react".into(), "index.d.ts".into(), false));
  manifest.packages.insert("sweetalert2".into(), TypedPackage::new("11.26.25".into(), "sweetalert2".into(), "sweetalert2.d.ts".into(), true));
  manifest.write(&dir, &Layout::default()).unwrap();
  dir
}

#[test]
fn the_desktop_module_is_typed_under_its_own_name() {
  let dir = app();
  snapfire_fsr_cli::types::refresh_embedded(&dir).unwrap();
  assert!(dir.join("types/@snapfire/fsr/desktop/index.d.ts").is_file());
  assert!(!dir.join("types/@snapfire/fsr/client/desktop.d.ts").exists());
  let ts = tsconfig(&dir, true, false, false, &[]).unwrap();
  assert!(ts.contains("\"@snapfire/fsr/desktop\": [\"./types/@snapfire/fsr/desktop/index.d.ts\"]"), "{ts}");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_tsconfig_maps_every_typed_package_and_includes_ambient_entries() {
  let dir = app();
  let ts = tsconfig(&dir, true, false, false, &[]).unwrap();
  assert!(ts.contains("\"@snapfire/fsr/host\": [\"./generated/host\"]"), "{ts}");
  assert!(ts.contains("\"react\": [\"./types/react/index.d.ts\"]"), "{ts}");
  assert!(ts.contains("\"react/*\": [\"./types/react/*\"]"), "a subpath such as react/jsx-runtime resolves under the package: {ts}");
  assert!(ts.contains("\"csstype\": [\"./types/csstype/index.d.ts\"]"), "a dependency with no import map entry is still mapped: {ts}");
  assert!(ts.contains("\"@snapfire/fsr/client\": [\"./types/@snapfire/fsr/client/index.d.ts\"]"), "{ts}");
  assert!(!ts.contains("\"sweetalert2\": ["), "an ambient entry is not path-mapped: {ts}");
  assert!(ts.contains("\"types/sweetalert2/sweetalert2.d.ts\"]"), "it is included instead: {ts}");
  assert!(ts.contains("\"@snapfire/fsr/template\": [\"./types/@snapfire/fsr/authoring/template.react\"]"), "with react served the dialect's module is typed through React: {ts}");
  assert!(!ts.contains("jsxImportSource"), "{ts}");
  assert!(ts.contains("\"strict\": true"));
  assert!(ts.contains("\"include\": [\"generated/**/*\", \"types/sweetalert2/sweetalert2.d.ts\"]"), "only the directories the app has, plus generated when the build is writing it: {ts}");

  let rows = status(&dir).unwrap();
  let row = |name: &str| rows.iter().find(|(n, _)| n == name).map(|(_, s)| s.clone()).unwrap();
  assert_eq!(row("react"), "types/react  @types/react 18.3.31");
  assert!(!rows.iter().any(|(n, _)| n == "csstype"), "a dependency the import map does not name is not a row");
  assert_eq!(row("lodash"), "missing; run `fsr types`");
  assert_eq!(row("@snapfire/fsr/authoring"), format!("types/@snapfire/fsr/authoring  fsr {}", env!("CARGO_PKG_VERSION")), "the fsr packages are always listed");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_foreign_shim_comes_from_the_sources_and_the_placements_and_lands_under_types() {
  let dir = app();
  assert!(foreign_shim(&dir, &[]).is_none(), "nothing foreign, no shim");
  assert!(foreign_shim(&dir, &["src/ui/Chart.svelte#default".to_owned()]).is_some_and(|s| s.contains("declare module \"*.svelte\"")), "a placement names its own extension");

  std::fs::create_dir_all(dir.join("src/ui")).unwrap();
  std::fs::write(dir.join("src/ui/Holdings.vue"), "<template><table /></template>").unwrap();
  std::fs::write(dir.join("src/main.ts"), "export {};").unwrap();
  let shim = foreign_shim(&dir, &[]).expect("a .vue under src is foreign");
  assert!(shim.contains("declare module \"*.vue\""), "{shim}");

  let written = write_foreign_shim(&dir, &Layout::default(), &[]).unwrap();
  assert_eq!(written.as_deref(), Some("types/foreign.d.ts"));
  assert!(dir.join("types/foreign.d.ts").is_file());
  let ts = tsconfig(&dir, false, written.is_some(), false, &[]).unwrap();
  assert!(ts.contains("\"include\": [\"src/**/*\", \"types/foreign.d.ts\", \"types/sweetalert2/sweetalert2.d.ts\"]"), "a Rust-hosted app: its sources, the shim, no generated: {ts}");

  std::fs::remove_file(dir.join("src/ui/Holdings.vue")).unwrap();
  assert!(write_foreign_shim(&dir, &Layout::default(), &[]).unwrap().is_none());
  assert!(!dir.join("types/foreign.d.ts").exists(), "a stale shim is taken away");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn without_react_the_dialect_types_its_own_module() {
  let dir = app();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client":"/z"}}"#).unwrap();
  let ts = tsconfig(&dir, true, false, false, &[]).unwrap();
  assert!(ts.contains("\"jsxImportSource\": \"@snapfire/fsr/authoring\""), "{ts}");
  assert!(!ts.contains("template.react"), "{ts}");
  std::fs::remove_dir_all(&dir).unwrap();
}


#[test]
fn each_package_has_one_status_row_wherever_the_import_map_repeats_it() {
  let dir = app();
  std::fs::write(
    dir.join("importmap.json"),
    r#"{"imports":{"@snapfire/fsr/client":"/a","react":"/b","@snapfire/fsr/template":"/c","@snapfire/fsr/client/store":"/d"}}"#,
  )
  .unwrap();
  let rows: Vec<String> = status(&dir).unwrap().into_iter().map(|(package, _)| package).collect();
  assert_eq!(rows, vec!["@snapfire/fsr/authoring", "@snapfire/fsr/client", "@snapfire/fsr/desktop", "react"]);
}

#[test]
fn a_build_that_rewrites_fsrs_own_declarations_records_the_version_it_wrote() {
  let dir = app();
  let layout = Layout::default();
  let mut manifest = TypesManifest::read(&dir, &layout).unwrap();
  manifest.packages.insert("@snapfire/fsr/client".into(), TypedPackage::new("0.5.0".into(), "fsr".into(), "index.d.ts".into(), false));
  manifest.write(&dir, &layout).unwrap();

  snapfire_fsr_cli::types::refresh_embedded(&dir).unwrap();
  let after = TypesManifest::read(&dir, &layout).unwrap();
  assert_eq!(after.packages["@snapfire/fsr/client"].version, env!("CARGO_PKG_VERSION"), "the record names the binary whose declarations are on disk");
  assert_eq!(after.packages["react"].version, "18.3.31", "a package fsr did not write keeps its record");

  snapfire_fsr_cli::types::refresh_embedded(&dir).unwrap();
  manifest = TypesManifest::read(&dir, &layout).unwrap();
  manifest.packages.get_mut("@snapfire/fsr/client").unwrap().version = "0.8.1".into();
  manifest.write(&dir, &layout).unwrap();
  snapfire_fsr_cli::types::refresh_embedded(&dir).unwrap();
  assert_eq!(TypesManifest::read(&dir, &layout).unwrap().packages["@snapfire/fsr/client"].version, env!("CARGO_PKG_VERSION"), "the files already matched and the record still says what wrote them");
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_package_whose_recorded_entry_is_not_on_disk_is_missing() {
  let dir = app();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"react":"/b","htmx.org":"/h"}}"#).unwrap();
  std::fs::create_dir_all(dir.join("types/htmx.org")).unwrap();
  std::fs::write(dir.join("types/htmx.org/package.json"), r#"{"name":"htmx.org","types":"dist/htmx.d.ts"}"#).unwrap();
  let mut manifest = TypesManifest::read(&dir, &Layout::default()).unwrap();
  manifest.packages.insert("htmx.org".into(), TypedPackage::new("2.0.4".into(), "htmx.org".into(), "dist/htmx.d.ts".into(), false));
  manifest.write(&dir, &Layout::default()).unwrap();

  assert_eq!(missing(&dir).unwrap(), vec!["htmx.org"], "the folder without its entry declares nothing");
  let rows = status(&dir).unwrap();
  let htmx = rows.iter().find(|(package, _)| package == "htmx.org").map(|(_, row)| row.as_str());
  assert_eq!(htmx, Some("missing; run `fsr types`"), "{rows:?}");

  std::fs::create_dir_all(dir.join("types/htmx.org/dist")).unwrap();
  std::fs::write(dir.join("types/htmx.org/dist/htmx.d.ts"), "export {};").unwrap();
  assert!(missing(&dir).unwrap().is_empty(), "the entry written, it is declared");
}

/// DEFECTS 1.148.
#[test]
fn fsr_types_reports_each_package_it_wrote_once() {
  let root = snapfire_fsr_test_internal::Scratch::new("types-once");
  snapfire_fsr_cli::new::create(root.path(), snapfire_fsr_cli::new::NewOptions::default().fetch(false)).unwrap();
  let report = snapfire_fsr_cli::types::fetch(&root.join("app"), false).unwrap();
  let mut packages: Vec<&str> = report.fetched.iter().map(|(package, _, _)| package.as_str()).collect();
  assert!(packages.contains(&"@snapfire/fsr/client"), "{:?}", report.fetched);
  let all = packages.len();
  packages.sort();
  packages.dedup();
  assert_eq!(packages.len(), all, "{:?}", report.fetched);
}
