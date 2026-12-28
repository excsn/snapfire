//! In the browser a `match="prefix"` link whose `href` ends in `/` stays marked on the pages under it: the navigator's re-mark after a client navigation and a `<Link>` a client renders.

use std::path::PathBuf;

use snapfire_fsr_cli::{test, Options};

fn app(files: &[(&str, &str)]) -> PathBuf {
  snapfire_fsr_test_internal::use_build_tools();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-link-prefix-client-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  let dir = root.join("app");
  std::fs::create_dir_all(dir.join("routes")).unwrap();
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::write(root.join("config/fsr.common.toml"), "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"runner-test-key\"\nttl = \"1h\"\n").unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js","@snapfire/fsr/client/link":"/static/js/fsr/link.js"}}"#).unwrap();
  for (name, source) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

const LAYOUT: &str = r#"import type { Children } from "@snapfire/fsr/template";
import { Link } from "@snapfire/fsr/components";

export default function Layout({ children }: { children: Children }) {
  return (
    <div>
      <nav>
        <Link href="/billing/" match="prefix">billing</Link>
        <Link href="/billing/overdue">overdue</Link>
      </nav>
      <main>{children}</main>
    </div>
  );
}
"#;

const SPEC: &str = r#"import { linkAttributes } from "@snapfire/fsr/client/link";
import { expect, fireEvent, load, settle, test } from "@snapfire/fsr/client/testing";

test("a prefix link to a directory stays marked after a client navigation under it", async () => {
  await load("/billing");
  await fireEvent.click(document.querySelector('a[href="/billing/overdue"]')!);
  await settle();
  expect(document.querySelector("h1")?.textContent).toEqual("Overdue");
  expect(document.querySelector('a[href="/billing/"]')?.getAttribute("aria-current"), "the navigator's re-mark").toEqual("true");
  expect(linkAttributes({ href: "/billing/", match: "prefix" })["aria-current"], "a Link a client renders").toEqual("true");
  expect(linkAttributes({ href: "/", match: "prefix" })["aria-current"], "the root marks only itself").toEqual(undefined);
});
"#;

#[test]
fn a_prefix_link_to_a_directory_stays_marked_in_the_browser() {
  let dir = app(&[
    ("routes/layout.tsx", LAYOUT),
    ("routes/billing/page.tsx", "export default function Billing() {\n  return <h1>Billing</h1>;\n}\n"),
    ("routes/billing/overdue/page.tsx", "export default function Overdue() {\n  return <h1>Overdue</h1>;\n}\n"),
    ("tests/link.spec.tsx", SPEC),
  ]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 1, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}
