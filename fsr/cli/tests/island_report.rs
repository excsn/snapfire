//! The browser's "no island registered" warning names only an island no
//! registry knows once the document has loaded, so a mounted site's islands,
//! registered by an entry module that runs after the shell's, are never named.

use std::path::PathBuf;

use snapfire_fsr_cli::{test, Options};

const SPEC: &str = r#"import { registerDeferredIsland, scan } from "@snapfire/fsr/client";
import { expect, settle, test } from "@snapfire/fsr/client/testing";

const loader = async () => () => null;

function warnings(): { list: string[]; stop: () => void } {
  const list: string[] = [];
  const warn = console.warn;
  console.warn = (...args: unknown[]) => {
    list.push(args.map(String).join(" "));
  };
  return { list, stop: () => (console.warn = warn) };
}

function readyState(state: string | null): void {
  if (state === null) delete (document as { readyState?: string }).readyState;
  else Object.defineProperty(document, "readyState", { configurable: true, get: () => state });
}

test("an island no registry knows once the document has loaded is reported", async () => {
  const warned = warnings();
  try {
    readyState("complete");
    document.body.innerHTML = '<sf-i id="nobody-c" data-sf-module="nobody:C.tsx#C"></sf-i>';
    scan(document);
    await settle();
    expect(warned.list).toEqual(["sf: no island registered for nobody:C.tsx#C"]);
  } finally {
    readyState(null);
    warned.stop();
  }
});

test("an island a later entry module registers is not reported, though the shell's adapter landed before that entry ran", async () => {
  const warned = warnings();
  try {
    readyState("interactive");
    document.body.innerHTML = '<sf-i id="shell-a" data-sf-module="shell:A.tsx#A"></sf-i><sf-i id="site-b" data-sf-module="site:B.tsx#B"></sf-i>';
    registerDeferredIsland("shell:A.tsx#A", { loader, adapter: async () => ({ mount: () => null }) });
    scan(document);
    await settle();
    expect(warned.list, "nothing is reported before the document's entry modules have run").toEqual([]);
    registerDeferredIsland("site:B.tsx#B", { loader, adapter: async () => ({ mount: () => null }) });
    scan(document);
    await settle();
    readyState(null);
    document.dispatchEvent(new Event("DOMContentLoaded"));
    window.dispatchEvent(new Event("load"));
    await settle();
    expect(warned.list, "the site's island was registered by then").toEqual([]);
  } finally {
    readyState(null);
    warned.stop();
  }
});
"#;

fn app() -> PathBuf {
  snapfire_fsr_test_internal::use_build_tools();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-island-report-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  let dir = root.join("app");
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::write(root.join("config/fsr.common.toml"), "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"island-report-key\"\nttl = \"1h\"\n").unwrap();
  for (name, source) in [
    ("importmap.json", r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js"}}"#),
    ("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"),
    ("tests/report.spec.ts", SPEC),
  ] {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

#[test]
fn a_missing_island_is_reported_only_once_the_document_has_loaded() {
  let dir = app();
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  let _ = std::fs::remove_dir_all(dir.parent().unwrap());
  assert_eq!((summary.failed, summary.passed), (0, 2), "{summary}");
}
