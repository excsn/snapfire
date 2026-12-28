use std::path::PathBuf;

use snapfire_fsr_cli::{test, Options};

fn app(files: &[(&str, &str)]) -> PathBuf {
  snapfire_fsr_test_internal::use_build_tools();
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-pwa-worker-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  let dir = root.join("app");
  std::fs::create_dir_all(dir.join("routes")).unwrap();
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::write(root.join("config/fsr.common.toml"), "[server]\nlisten = \"127.0.0.1:0\"\n\n[session]\nkey = \"runner-test-key\"\nttl = \"1h\"\n").unwrap();
  std::fs::write(dir.join("importmap.json"), r#"{"imports":{"@snapfire/fsr/client":"/static/js/fsr/index.js"}}"#).unwrap();
  for (name, source) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  dir
}

#[test]
fn a_page_registers_the_worker_its_meta_names_with_the_scope_of_its_folder() {
  let spec = r#"import { enablePwa } from "@snapfire/fsr/client";
import { expect, test } from "@snapfire/fsr/client/testing";

const calls: unknown[][] = [];
Object.defineProperty(navigator, "serviceWorker", {
  configurable: true,
  value: {
    controller: null,
    addEventListener() {},
    register(...args: unknown[]) {
      calls.push(args);
      return Promise.resolve({});
    },
  },
});

test("the worker under a site's at registers with no scope pinned to the root", async () => {
  const meta = document.createElement("meta");
  meta.setAttribute("name", "sf:worker");
  meta.setAttribute("content", "/billing/sw.js");
  document.head.appendChild(meta);
  enablePwa();
  expect(calls).toEqual([["/billing/sw.js"]]);
});
"#;
  let dir = app(&[("routes/page.tsx", "export default function Page() {\n  return <p>page</p>;\n}\n"), ("tests/worker.spec.ts", spec)]);
  let summary = test::run(&dir, &Options::beside(&dir), &snapfire_fsr_cli::typecheck::Typecheck::default(), None).unwrap();
  assert_eq!(summary.failed, 0, "{summary}");
  assert_eq!(summary.passed, 1, "{summary}");
  std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}
