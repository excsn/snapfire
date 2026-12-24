//! A terminal application's pages and the modules they import read the machine through `@snapfire/fsr/host`, since no browser loads them: `fsr build` and `fsr check` take them, and still refuse a web page whose browser-loaded file imports it.

use snapfire_fsr_cli::typecheck::Typecheck;
use snapfire_fsr_cli::{build, check, Options};

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn project(config: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-terminal-host-import-{}-{n}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  std::fs::create_dir_all(root.join("config")).unwrap();
  std::fs::write(root.join("config/fsr.common.toml"), config).unwrap();
  let app = root.join("app");
  for (name, source) in files {
    let path = app.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, source).unwrap();
  }
  app
}

const TERMINAL: &str = "[app]\nruns = \"terminal\"\n";

const IMPORT_MAP: &str = r#"{"imports":{"@snapfire/fsr/client":"/c","@snapfire/fsr/client/jsx-runtime":"/j","@snapfire/fsr":"/s","@snapfire/fsr/client/store":"/st"}}"#;

const REACT_IMPORT_MAP: &str = r#"{"imports":{"@snapfire/fsr/client/react":"/r","react":"/r","react-dom/client":"/d"}}"#;

const REACT_VENDOR: &str = r#"{"packages":{"react":{"version":"19.3.1"},"react-dom":{"version":"19.3.1"}}}"#;

const PAGE: &str = "import { useState } from \"react\";\nimport type { RootProps } from \"@generated/client\";\nimport { file, path } from \"@snapfire/fsr/host\";\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { save } from \"../src/store\";\n\nexport default function Tasks({ where }: RootProps) {\n  const [count, setCount] = useState(file.exists(where) ? 1 : 0);\n  useInput(() => {\n    setCount(count + 1);\n    save(where, count + 1);\n  });\n  return <Text>{path.basename(where)} {count}</Text>;\n}\n";

const STORE: &str = "import { file, path } from \"@snapfire/fsr/host\";\n\nexport function save(where: string, count: number) {\n  file.makeDir(path.dirname(where), { recursive: true });\n  file.write(where, String(count));\n}\n";

const LOADER: &str = "import { path } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport async function load() {\n  return { where: path.join(system.home(), \".tasks\", \"count.txt\") };\n}\n";

fn terminal_app() -> std::path::PathBuf {
  project(TERMINAL, &[("routes/page.tsx", PAGE), ("routes/page.loader.ts", LOADER), ("src/store.ts", STORE), ("importmap.json", IMPORT_MAP)])
}

#[test]
fn a_terminal_page_and_the_module_it_imports_build_when_they_import_the_host() {
  let app = terminal_app();
  let built = build(&app, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
  assert!(built.files.iter().any(|(f, text)| f == "generated/client.ts" && text.contains("RootProps =")), "the page's props are generated");
}

#[test]
fn a_terminal_app_whose_page_imports_the_host_checks() {
  let app = terminal_app();
  check(&app, &Options::default(), &Typecheck::default().enabled(false), |_| {}).unwrap_or_else(|e| panic!("{e}"));
  assert!(app.join("generated/client.ts").is_file(), "the check writes app/generated/");
}

#[test]
fn a_web_page_whose_browser_loaded_module_imports_the_host_is_still_refused() {
  let page = "import { useState } from \"react\";\nimport { save } from \"../src/store\";\n\nexport default function Page() {\n  const [n, setN] = useState(0);\n  return <button onClick={() => { setN(n + 1); save(\"count.txt\", n + 1); }}>{n}</button>;\n}\n";
  let app = project("", &[("routes/page.tsx", page), ("src/store.ts", STORE), ("importmap.json", REACT_IMPORT_MAP), ("vendor/.fsr-vendor.json", REACT_VENDOR)]);
  let error = match build(&app, &Options::default()) {
    Err(e) => e.to_string(),
    Ok(built) => panic!("built: {}", built.report),
  };
  assert!(error.contains("@snapfire/fsr/host") && error.contains("src/store.ts") && error.contains("the browser loads this file"), "{error}");
}
