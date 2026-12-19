//! A page passes every prop the lowering takes on `<Link>` from `@snapfire/fsr/components` and typechecks clean. Runs the real checker; when no checker is built, the test says so on the terminal and passes.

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

const LAYOUT: &str = r#"import type { Children } from "@snapfire/fsr/template";
import { Link } from "@snapfire/fsr/components";

export default function Layout({ children }: { children: Children }) {
  return (
    <div>
      <nav>
        <Link href="/billing/" match="prefix" keep current="document" full={false} into="panel" prefetch="hover" native={false}>billing</Link>
        <Link href="/" match="exact" current="url">home</Link>
        <Link href="/help" match="none">help</Link>
      </nav>
      <main>{children}</main>
    </div>
  );
}
"#;

#[test]
fn a_link_from_components_takes_every_prop_the_lowering_reads() {
  let Some(checker) = checker("a_link_from_components_takes_every_prop_the_lowering_reads") else { return };
  let root = Scratch::new("link-props-typed");
  create(root.path(), NewOptions::default().fetch(false)).unwrap();
  root.write(Path::new("app/routes/layout.tsx"), LAYOUT);
  let app = root.join("app");
  let typecheck = Typecheck::beside(&app).checker(Some(checker));
  let (_, checked) = check(&app, &Options::beside(&app), &typecheck, |_| {}).unwrap_or_else(|e| panic!("{e}"));
  let found: Vec<String> = checked.expect("the checker ran").diagnostics.iter().map(|d| d.to_string()).filter(|d| d.contains("layout.tsx")).collect();
  assert!(found.is_empty(), "{found:#?}");
}
