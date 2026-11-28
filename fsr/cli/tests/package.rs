//! `fsr package`: the Info.plist an app's `[desktop]` section renders, the
//! binary a crate build names and the `.app` laid out from them.

use std::path::{Path, PathBuf};
use std::process::Command;

use snapfire_fsr_cli::package::{self, AppSpec};
use snapfire_fsr_host::config::Config;

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
  let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-package-{name}-{}-{next}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

fn project(desktop: &str) -> PathBuf {
  let root = scratch("project").join("notes");
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::create_dir_all(root.join("app")).unwrap();
  std::fs::write(root.join("config/app.toml"), format!("[app]\ndir = \"app\"\n\n[server]\nlisten = \"127.0.0.1:0\"\n{desktop}")).unwrap();
  root
}

/// The plist as JSON, read back by the system's own `plutil`.
fn read_plist(text: &str) -> serde_json::Value {
  let file = scratch("plist").join("Info.plist");
  std::fs::write(&file, text).unwrap();
  let lint = Command::new("plutil").arg("-lint").arg(&file).output().unwrap();
  assert!(lint.status.success(), "{}", String::from_utf8_lossy(&lint.stdout));
  let json = Command::new("plutil").args(["-convert", "json", "-o", "-"]).arg(&file).output().unwrap();
  serde_json::from_slice(&json.stdout).unwrap()
}

const NOTES: &str = "\n[desktop]\nname = \"Notes & <Co>\"\nidentifier = \"com.example.notes\"\nminimum_macos = \"13.0\"\n\n[[desktop.documents]]\nname = \"Note\"\nextensions = [\"md\", \"txt\"]\n\n[[desktop.documents]]\nname = \"Image\"\nextensions = [\"png\"]\nrole = \"editor\"\n";

#[test]
fn the_info_plist_carries_the_sections_identity_documents_and_a_version_to_fill_in() {
  let config = Config::load(project(NOTES)).unwrap();
  let spec = package::spec_of(&config, "notes-app", "notes", true).unwrap();
  let template = package::info_plist(&spec);
  assert!(template.contains(package::VERSION_MARK), "{template}");
  let plist = read_plist(&template.replace(package::VERSION_MARK, "1.4.0"));
  assert_eq!(plist["CFBundleName"], "Notes & <Co>");
  assert_eq!(plist["CFBundleDisplayName"], "Notes & <Co>");
  assert_eq!(plist["CFBundleIdentifier"], "com.example.notes");
  assert_eq!(plist["CFBundleExecutable"], "notes-app");
  assert_eq!(plist["CFBundlePackageType"], "APPL");
  assert_eq!(plist["CFBundleShortVersionString"], "1.4.0");
  assert_eq!(plist["CFBundleVersion"], "1.4.0");
  assert_eq!(plist["LSMinimumSystemVersion"], "13.0");
  assert_eq!(plist["CFBundleIconFile"], "AppIcon");
  assert_eq!(plist["NSHighResolutionCapable"], true);
  let documents = plist["CFBundleDocumentTypes"].as_array().unwrap();
  assert_eq!(documents.len(), 2);
  assert_eq!(documents[0]["CFBundleTypeName"], "Note");
  assert_eq!(documents[0]["CFBundleTypeExtensions"], serde_json::json!(["md", "txt"]));
  assert_eq!(documents[0]["CFBundleTypeRole"], "Viewer");
  assert_eq!(documents[0]["LSHandlerRank"], "Alternate");
  assert_eq!(documents[1]["CFBundleTypeRole"], "Editor");
}

#[test]
fn a_section_without_documents_or_an_icon_writes_neither_and_a_name_falls_back() {
  let config = Config::load(project("\n[desktop]\nidentifier = \"com.example.notes\"\n")).unwrap();
  let spec: AppSpec = package::spec_of(&config, "notes", "notes", false).unwrap();
  assert_eq!(spec.name, "notes");
  assert_eq!(spec.minimum_macos, package::MINIMUM_MACOS);
  let plist = read_plist(&package::info_plist(&spec).replace(package::VERSION_MARK, "0.1.0"));
  assert!(plist.get("CFBundleDocumentTypes").is_none(), "{plist}");
  assert!(plist.get("CFBundleIconFile").is_none(), "{plist}");
  assert_eq!(plist["LSMinimumSystemVersion"], package::MINIMUM_MACOS);
}

#[test]
fn an_app_needs_a_bundle_identifier() {
  let config = Config::load(project("\n[desktop]\nname = \"Notes\"\n")).unwrap();
  let err = package::spec_of(&config, "notes", "notes", false).unwrap_err().to_string();
  assert!(err.contains("[desktop] identifier"), "{err}");
}

#[test]
fn the_crate_build_names_the_packages_binary_and_its_version() {
  let manifest = Path::new("/w/pymizer/Cargo.toml");
  let messages = [
    r#"{"reason":"compiler-artifact","package_id":"registry+https://github.com/rust-lang/crates.io-index#serde@1.0.0","manifest_path":"/r/serde/Cargo.toml","target":{"kind":["lib"],"name":"serde"},"executable":null}"#,
    r#"{"reason":"compiler-artifact","package_id":"path+file:///w/pymizer#0.3.1","manifest_path":"/w/pymizer/Cargo.toml","target":{"kind":["lib"],"name":"pymizer"},"executable":null}"#,
    r#"{"reason":"compiler-artifact","package_id":"path+file:///w/pymizer#0.3.1","manifest_path":"/w/pymizer/Cargo.toml","target":{"kind":["bin"],"name":"pymizer"},"executable":"/w/pymizer/target/release/pymizer"}"#,
    r#"{"reason":"build-finished","success":true}"#,
  ]
  .join("\n");
  let built = package::crate_binary(&messages, manifest).unwrap();
  assert_eq!(built.executable, PathBuf::from("/w/pymizer/target/release/pymizer"));
  assert_eq!(built.name, "pymizer");
  assert_eq!(built.version, "0.3.1");
  let named = messages.replace("path+file:///w/pymizer#0.3.1", "path+file:///w/app#pymizer@2.0.0");
  assert_eq!(package::crate_binary(&named, manifest).unwrap().version, "2.0.0");
  assert!(package::crate_binary(&messages, Path::new("/elsewhere/Cargo.toml")).is_err(), "no binary of that package");
}

#[test]
fn the_app_is_laid_out_from_the_plist_template_the_icon_and_the_tree_beside_it() {
  let out = scratch("layout");
  std::fs::write(out.join(package::PLIST), "<plist><string>@VERSION@</string></plist>").unwrap();
  std::fs::write(out.join(package::ICON_FILE), b"icns").unwrap();
  std::fs::create_dir_all(out.join(package::TREE).join("app/generated")).unwrap();
  std::fs::write(out.join(package::TREE).join("app/generated/plan.sexp"), "(plan 2)").unwrap();
  std::fs::create_dir_all(out.join(package::TREE).join("config")).unwrap();
  std::fs::write(out.join(package::TREE).join("config/app.toml"), "[app]\n").unwrap();
  let binary = out.join("built-binary");
  std::fs::write(&binary, b"#!/bin/sh\n").unwrap();
  #[cfg(unix)]
  std::fs::set_permissions(&binary, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
  let app = package::assemble(&out, "Notes", &binary, "notes-app", "1.4.0").unwrap();
  assert_eq!(app, out.join("Notes.app"));
  let contents = app.join("Contents");
  assert_eq!(std::fs::read(contents.join("MacOS/notes-app")).unwrap(), b"#!/bin/sh\n");
  assert_eq!(std::fs::read_to_string(contents.join("Info.plist")).unwrap(), "<plist><string>1.4.0</string></plist>");
  assert_eq!(std::fs::read(contents.join("Resources").join(package::ICON_FILE)).unwrap(), b"icns");
  let tree = contents.join("Resources").join(snapfire_fsr_host::config::PACKAGED_TREE);
  assert_eq!(std::fs::read_to_string(tree.join("app/generated/plan.sexp")).unwrap(), "(plan 2)");
  assert_eq!(snapfire_fsr_host::config::packaged_tree(&contents.join("MacOS/notes-app")), Some(tree));
  assert!(std::fs::read_to_string(out.join(package::PLIST)).unwrap().contains("@VERSION@"), "the template beside the app keeps its mark");

  std::fs::remove_file(out.join(package::ICON_FILE)).unwrap();
  let again = package::assemble(&out, "Notes", &binary, "notes-app", "1.5.0").unwrap();
  assert!(!again.join("Contents/Resources").join(package::ICON_FILE).exists(), "a second package starts from an empty app");
}
