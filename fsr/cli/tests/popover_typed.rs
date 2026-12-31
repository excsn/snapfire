//! A page opens a popover with the browser's own attributes and typechecks clean. Runs the real checker; when no checker is built, the test says so on the terminal and passes.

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

const PAGE: &str = r#"export default function Page() {
  return (
    <main>
      <button type="button" popoverTarget="menu">Menu</button>
      <input type="button" value="Close" popoverTarget="menu" popoverTargetAction="hide" />
      <div id="menu" popover="auto">Items</div>
      <div id="tip" popover>Tip</div>
    </main>
  );
}
"#;

const EVENTS: &str = r#"export function More() {
  return (
    <section>
      <div popover onBeforeToggle={(event) => { const next: string = event.newState; }}>Items</div>
      <details onToggle={(event) => { const was: string = event.oldState; }}><summary>More</summary></details>
    </section>
  );
}
"#;

const WRONG_EVENT: &str = r#"export function More() {
  return <details onToggle={(event) => { const key: string = event.key; }}><summary>More</summary></details>;
}
"#;

const WRONG: &str = r#"export default function Page() {
  return (
    <main>
      <div popover="sometimes">Items</div>
      <button type="button" popoverTarget="menu" popoverTargetAction="open">Menu</button>
    </main>
  );
}
"#;

fn reported(checker: PathBuf, file: &str, source: &str) -> Vec<String> {
  let root = Scratch::new("popover-typed");
  create(root.path(), NewOptions::default().fetch(false)).unwrap();
  root.write(&Path::new("app").join(file), source);
  let app = root.join("app");
  let typecheck = Typecheck::beside(&app).checker(Some(checker));
  let (_, checked) = check(&app, &Options::beside(&app), &typecheck, |_| {}).unwrap_or_else(|e| panic!("{e}"));
  checked.expect("the checker ran").diagnostics.iter().map(|d| d.to_string()).filter(|d| d.contains(file)).collect()
}

#[test]
fn a_page_takes_the_popover_attributes() {
  let Some(checker) = checker("a_page_takes_the_popover_attributes") else { return };
  let found = reported(checker, "routes/page.tsx", PAGE);
  assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn a_popover_value_the_browser_does_not_know_is_reported() {
  let Some(checker) = checker("a_popover_value_the_browser_does_not_know_is_reported") else { return };
  let found = reported(checker, "routes/page.tsx", WRONG);
  assert_eq!(found.len(), 2, "{found:#?}");
  assert!(found[0].contains("sometimes") && found[1].contains("open"), "{found:#?}");
}

#[test]
fn a_toggle_handler_is_given_the_browsers_toggle_event() {
  let Some(checker) = checker("a_toggle_handler_is_given_the_browsers_toggle_event") else { return };
  let found = reported(checker.clone(), "src/More.tsx", EVENTS);
  assert!(found.is_empty(), "{found:#?}");
  let wrong = reported(checker, "src/More.tsx", WRONG_EVENT);
  assert!(wrong.len() == 1 && wrong[0].contains("'key'"), "{wrong:#?}");
}
