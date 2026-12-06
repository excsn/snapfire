//! A value a loader returns reaches the page typed as the browser receives it, so a component prop declared as that type takes it.

use std::path::PathBuf;

use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::typecheck::{self, Typecheck};
use snapfire_fsr_cli::{build, write, Options};

fn project(tag: &str, files: &[(&str, &str)]) -> PathBuf {
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-wire-values-{}-{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  for (path, text) in files {
    let file = root.join("app").join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  root
}

const VALUES: [(&str, &str); 13] = [
  ("i8", "new Int8Array([-1])"),
  ("u8", "new Uint8Array([1])"),
  ("u8c", "new Uint8ClampedArray([1])"),
  ("i16", "new Int16Array([-1])"),
  ("u16", "new Uint16Array([1])"),
  ("i32", "new Int32Array([-1])"),
  ("u32", "new Uint32Array([1])"),
  ("f32", "new Float32Array([1.5])"),
  ("f64", "new Float64Array([1.5])"),
  ("i64", "new BigInt64Array([5n])"),
  ("u64", "new BigUint64Array([6n])"),
  ("buffer", "new ArrayBuffer(2)"),
  ("pattern", "/a+/g"),
];

const TYPES: [&str; 13] = ["Int8Array", "Uint8Array", "Uint8ClampedArray", "Int16Array", "Uint16Array", "Int32Array", "Uint32Array", "Float32Array", "Float64Array", "BigInt64Array", "BigUint64Array", "ArrayBuffer", "RegExp"];

/// Needs `snapfiretc` on PATH, as `fsr build` does.
#[test]
fn a_loader_value_takes_the_prop_type_the_browser_rebuilds_it_as() {
  let fields: Vec<String> = VALUES.iter().map(|(name, value)| format!("{name}: {value}")).collect();
  let loader = format!("export async function load() {{\n  const view = new DataView(new ArrayBuffer(2));\n  return {{ {}, view }};\n}}\n", fields.join(", "));
  let names: Vec<&str> = VALUES.iter().map(|(name, _)| *name).chain(["view"]).collect();
  let props: Vec<String> = VALUES.iter().zip(TYPES).map(|((name, _), ty)| format!("{name}: {ty}")).chain(["view: DataView".to_owned()]).collect();
  let shown = names.iter().map(|name| format!("String({name}.constructor.name)")).collect::<Vec<_>>().join(" + ");
  let component = format!("export default function Shown({{ {} }}: {{ {} }}) {{\n  return <p>{{{shown}}}</p>;\n}}\n", names.join(", "), props.join("; "));
  let passed = names.iter().map(|name| format!("{name}={{{name}}}")).collect::<Vec<_>>().join(" ");
  let page = format!("import type {{ RootProps }} from \"@generated/client\";\nimport Shown from \"@src/Shown\";\n\nexport default function Page({{ {} }}: RootProps) {{\n  return <Shown {passed} />;\n}}\n", names.join(", "));
  let root = project("typed", &[("routes/page.loader.ts", &loader), ("routes/page.tsx", &page), ("src/Shown.tsx", &component)]);
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let checked = typecheck::run(&app, &Typecheck::default().enabled(true)).unwrap().expect("snapfiretc is on PATH");
  let errors: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
  assert_eq!(checked.errors(), 0, "{errors:#?}");
  std::fs::remove_dir_all(&root).unwrap();
}

/// Needs `snapfiretc` on PATH, as `fsr build` does.
#[test]
fn server_code_is_checked_against_what_the_server_provides_and_browser_code_against_the_target() {
  let loader = "export async function load() {\n  const half = new Float16Array([1.5]);\n  const stack: DisposableStack | null = null;\n  const suppressed = new SuppressedError(new Error(\"a\"), new Error(\"b\"));\n  const later: AsyncDisposableStack | null = null;\n  const day = Temporal.PlainDate.from(\"2025-01-02\").toString();\n  return { size: half.length, message: suppressed.message, day, none: stack === null && later === null, greeting: \"hi\" };\n}\n";
  let main = "export const sorted = [3, 1].toSorted();\n";
  let root = project("libs", &[("routes/page.loader.ts", loader), ("src/main.ts", main)]);
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let checked = typecheck::run(&app, &Typecheck::default().enabled(true)).unwrap().expect("snapfiretc is on PATH");
  let errors: Vec<String> = checked.diagnostics.iter().filter(|d| d.severity == "error").map(|d| d.to_string()).collect();
  assert_eq!(errors.len(), 1, "{errors:#?}");
  assert!(errors[0].contains("src/main.ts") && errors[0].contains("toSorted"), "{errors:#?}");
  std::fs::remove_dir_all(&root).unwrap();
}

/// Needs `snapfiretc` on PATH, as `fsr build` does.
#[test]
fn a_loader_that_may_redirect_types_its_page_by_the_props_it_returns() {
  let loader = "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ query }: Ctx) {\n  if (query.moved === \"1\") return Response.redirect(\"/elsewhere\", 307);\n  return { shown: \"here\" };\n}\n";
  let page = "import type { RootProps } from \"@generated/client\";\n\nexport default function Page({ shown }: RootProps) {\n  return <p>{shown.toUpperCase()}</p>;\n}\n";
  let root = project("redirecting", &[("routes/page.loader.ts", loader), ("routes/page.tsx", page)]);
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let checked = typecheck::run(&app, &Typecheck::default().enabled(true)).unwrap().expect("snapfiretc is on PATH");
  let errors: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
  assert_eq!(checked.errors(), 0, "{errors:#?}");
  std::fs::remove_dir_all(&root).unwrap();
}
