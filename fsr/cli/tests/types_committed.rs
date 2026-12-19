//! What fsr writes under `app/types/` stays out of git and a declaration written there by hand is committed. Asks git itself which files are left to commit.

use std::path::Path;
use std::process::Command;

use snapfire_fsr_cli::layout::Layout;
use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::types::{refresh_embedded, write_foreign_shim, TypedPackage, TypesManifest};
use snapfire_fsr_test_internal::Scratch;

const HAND_WRITTEN: &str = "app/types/twas/index.d.ts";

fn git(root: &Path, args: &[&str]) -> std::process::Output {
  Command::new("git").arg("-C").arg(root).args(args).output().expect("git runs")
}

fn project(tag: &str) -> Scratch {
  let root = Scratch::new(tag);
  create(root.path(), NewOptions::default().fetch(false)).unwrap();
  assert!(git(root.path(), &["init", "-q"]).status.success());
  root.write(HAND_WRITTEN, "declare module \"twas\" {\n  export default function twas(time: number): string;\n}\n");
  root
}

/// The files under `app/types/` git would commit.
fn committable(root: &Path) -> Vec<String> {
  let out = git(root, &["ls-files", "--others", "--exclude-standard", "--", "app/types"]);
  assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
  String::from_utf8(out.stdout).unwrap().lines().map(str::to_owned).collect()
}

fn ignored(root: &Path, path: &str) -> bool {
  git(root, &["check-ignore", "-q", path]).status.success()
}

#[test]
fn a_build_leaves_only_the_hand_written_declaration_to_commit() {
  let root = project("types-committed-build");
  refresh_embedded(&root.join("app")).unwrap();
  assert!(root.join("app/types/@snapfire/fsr/client/index.d.ts").is_file());
  assert_eq!(committable(root.path()), vec![HAND_WRITTEN.to_owned()]);
  assert!(ignored(root.path(), "app/types/@snapfire/fsr/terminal/index.d.ts"), "a terminal app's declarations are fsr's too");
}

#[test]
fn what_fsr_types_fetched_stays_out_and_the_hand_written_declaration_is_committed() {
  let root = project("types-committed-fetched");
  let app = root.join("app");
  for (path, text) in [("app/types/react/index.d.ts", "export = React;"), ("app/types/react/package.json", "{}"), ("app/types/@types/prop-types/index.d.ts", "export {};"), ("app/types/csstype/index.d.ts", "export {};")] {
    root.write(path, text);
  }
  let mut manifest = TypesManifest::default();
  manifest.packages.insert("react".into(), TypedPackage::new("19.1.0".into(), "@types/react".into(), "index.d.ts".into(), false));
  manifest.packages.insert("@types/prop-types".into(), TypedPackage::new("15.7.15".into(), "@types/prop-types".into(), "index.d.ts".into(), false));
  manifest.packages.insert("csstype".into(), TypedPackage::new("3.1.3".into(), "csstype".into(), "index.d.ts".into(), false));
  manifest.write(&app, &Layout::default()).unwrap();
  write_foreign_shim(&app, &Layout::default(), &["src/ui/Chart.svelte#default".to_owned()]).unwrap();
  assert!(root.join("app/types/foreign.d.ts").is_file());
  refresh_embedded(&app).unwrap();
  assert_eq!(committable(root.path()), vec![HAND_WRITTEN.to_owned()]);
}

#[test]
fn the_scaffold_does_not_ignore_the_types_directory_whole() {
  let root = project("types-committed-scaffold");
  assert!(!ignored(root.path(), HAND_WRITTEN), "{}", std::fs::read_to_string(root.join(".gitignore")).unwrap());
  assert!(ignored(root.path(), "app/generated/client.ts"));
  assert!(ignored(root.path(), "app/tsconfig.json"));
}
