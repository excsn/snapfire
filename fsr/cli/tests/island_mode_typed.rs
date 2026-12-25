//! A module writes each mode an island takes and typechecks clean. Runs the real checker; when no checker is built, the test says so on the terminal and passes.

use std::path::{Path, PathBuf};

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::typecheck::Typecheck;
use snapfire_fsr_cli::{check, Options};
use snapfire_fsr_test_internal::Scratch;

fn checker(test: &str) -> Option<PathBuf> {
  let checker = snapfire_fsr_test_internal::snapfiretc();
  match checker.is_file() {
    true => Some(checker),
    false => {
      snapfire_fsr_test_internal::skipped(test, &format!("no checker at {}", checker.display()));
      None
    }
  }
}

const MODES: &str = r#"import { Island, island } from "@snapfire/fsr/template";

function Note() {
  return <p>note</p>;
}

function Help() {
  return <p>help</p>;
}

const Later = island(Note, { when: "idle", mode: "browser" });
const Served = island(Help, { mode: "server" });

export function Modes() {
  return (
    <main>
      <Island mode="browser"><Note /></Island>
      <Island mode="server"><Help /></Island>
      <Later />
      <Served />
    </main>
  );
}
"#;

/// DEFECTS 1.401.
#[test]
fn an_island_takes_every_mode_the_build_takes() {
  let Some(checker) = checker("an_island_takes_every_mode_the_build_takes") else { return };
  let root = Scratch::new("island-mode-typed");
  create(root.path(), NewOptions::default().fetch(false)).unwrap();
  root.write(Path::new("app/src/Modes.tsx"), MODES);
  let app = root.join("app");
  let typecheck = Typecheck::beside(&app).checker(Some(checker));
  let (_, checked) = check(&app, &Options::beside(&app), &typecheck, |_| {}).unwrap_or_else(|e| panic!("{e}"));
  let found: Vec<String> = checked.expect("the checker ran").diagnostics.iter().map(|d| d.to_string()).filter(|d| d.contains("Modes.tsx")).collect();
  assert!(found.is_empty(), "{found:#?}");
}
