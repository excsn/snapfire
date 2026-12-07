use std::path::PathBuf;

use snapfire_fsr_lower::component::ComponentSet;

fn app(tag: &str, files: &[(&str, &[u8])]) -> PathBuf {
  let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr_imports_{}_{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&dir);
  for (name, bytes) in files {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
  }
  dir
}

#[test]
fn the_reach_follows_value_imports_and_re_exports_to_scripts_only() {
  let dir = app(
    "reach",
    &[
      ("src/ui/Card.tsx", b"import type { Shape } from \"./shape\";\nimport { Label } from \"./parts\";\nimport logo from \"./logo.png\";\nexport function Card(s: Shape) {\n  return <Label text={logo} />;\n}\n"),
      ("src/ui/shape.ts", b"export type Shape = { n: number };\n"),
      ("src/ui/parts.ts", b"export { Label } from \"./Label\";\nexport * from \"./more\";\n"),
      ("src/ui/Label.tsx", b"export function Label({ text }: { text: string }) {\n  return <b>{text}</b>;\n}\n"),
      ("src/ui/more.ts", b"export const unit = \"px\";\n"),
      ("src/ui/logo.png", &[0x89, 0x50, 0x4e, 0x47, 0xff, 0xfe]),
    ],
  );
  let mut set = ComponentSet::new(&dir);
  assert_eq!(set.local_reach("src/ui/Card.tsx"), ["src/ui/Card.tsx", "src/ui/parts.ts", "src/ui/Label.tsx", "src/ui/more.ts"], "a type-only import and an asset are not followed");
  std::fs::remove_dir_all(&dir).unwrap();
}

/// TypeScript parses JSX in every file but a `.ts`, where `<T>x` is an
/// assertion; react.dev and Create React App write components in `.js`.
#[test]
fn a_component_in_a_js_or_jsx_file_lowers() {
  let dir = app(
    "jsx_in_js",
    &[
      ("routes/a/page.tsx", b"import App from \"@src/App.js\";\nexport default function Page() {\n  return <App />;\n}\n"),
      ("src/App.js", b"import { Title } from './Title.jsx';\nexport default function App() {\n  return <main><Title text=\"hi\" /></main>;\n}\n"),
      ("src/Title.jsx", b"export function Title({ text }) {\n  return <h1>{text}</h1>;\n}\n"),
    ],
  );
  let mut set = ComponentSet::new(&dir);
  set.lower("routes/a/page.tsx#default").unwrap();
  assert!(set.components.iter().any(|(m, _)| m == "src/App.js#default"), "{:?}", set.components.iter().map(|(m, _)| m).collect::<Vec<_>>());
  assert!(set.components.iter().any(|(m, _)| m == "src/Title.jsx#Title"));
  std::fs::remove_dir_all(&dir).unwrap();
}

/// A JavaScript project names `./Title` for `Title.jsx` and `./util.js` for
/// `util.jsx`, which TypeScript resolves with `allowJs`.
#[test]
fn an_import_resolves_to_a_js_or_jsx_file() {
  let dir = app(
    "resolve_js",
    &[
      ("src/Card.jsx", b"import { Title } from './Title';\nimport { shout } from './util.js';\nimport { Badge } from './badge';\nexport function Card() {\n  return <Title text={shout('hi')} />;\n}\n"),
      ("src/Title.jsx", b"export function Title({ text }) {\n  return <h1>{text}</h1>;\n}\n"),
      ("src/util.jsx", b"export function shout(s) {\n  return s.toUpperCase();\n}\n"),
      ("src/badge/index.js", b"export function Badge() {\n  return null;\n}\n"),
    ],
  );
  let mut set = ComponentSet::new(&dir);
  assert_eq!(set.local_reach("src/Card.jsx"), ["src/Card.jsx", "src/Title.jsx", "src/util.jsx", "src/badge/index.js"]);
  std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_template_import_of_tsx_reaches_the_subdirectories_of_its_directory() {
  let dir = app(
    "template_nested",
    &[
      ("routes/page.tsx", b"export default async function Page({ name }: { name: string }) {\n  const { default: Panel } = await import(`../src/panels/${name}.tsx`);\n  return <main><Panel /></main>;\n}\n"),
      ("src/panels/top.tsx", b"export default function Top() {\n  return <b>top</b>;\n}\n"),
      ("src/panels/admin/users.tsx", b"export default function Users() {\n  return <i>users</i>;\n}\n"),
    ],
  );
  let mut set = ComponentSet::new(&dir);
  set.lower("routes/page.tsx#default").unwrap();
  let modules: Vec<&String> = set.components.iter().map(|(m, _)| m).collect();
  assert!(modules.iter().any(|m| *m == "src/panels/top.tsx#default"), "{modules:?}");
  assert!(modules.iter().any(|m| *m == "src/panels/admin/users.tsx#default"), "{modules:?}");
  std::fs::remove_dir_all(&dir).unwrap();
}

const EASING: &[u8] = b"export const linear = (t) => t;\nexport function quadIn(t) {\n  return t * t;\n}\n";

#[test]
fn a_call_to_svelte_easing_runs_the_copy_the_application_vendors() {
  use std::sync::Arc;

  use snapfire_fsr_ir::render::{prepare, Components};
  let page = b"import * as eases from \"svelte/easing\";\nimport { quadIn } from \"svelte/easing\";\nconst names = [];\nfor (const name in eases) {\n  names.push(name + eases[name](0.5));\n}\nexport default function Page() {\n  return <p>{quadIn(0.5)}|{names.join(\",\")}</p>;\n}\n";
  let dir = app("easing", &[("routes/page.tsx", page), ("vendor/svelte/src/easing/index.js", EASING)]);
  let mut set = ComponentSet::new(&dir).with_vendored([("svelte/easing".to_owned(), "vendor/svelte/src/easing/index.js".to_owned())]);
  let lowered = set.lower("routes/page.tsx#default").map_err(|e| e.to_string());
  let reach = set.local_reach("routes/page.tsx");
  std::fs::remove_dir_all(&dir).unwrap();
  lowered.unwrap();
  assert_eq!(reach, ["routes/page.tsx"], "the vendored file is not one of the application's own scripts");
  set.settle_fills();
  assert!(set.browser_only.is_empty(), "{:?}", set.browser_only.first().map(|(module, residue)| format!("{module}: {}", residue.message)));
  let library: Components = set.components.iter().map(|(module, component)| (module.clone(), Arc::new(prepare(component)))).collect();
  let module = "routes/page.tsx#default";
  let rendered = snapfire_fsr_ir::Interpreter::default().with_consts(Some(Arc::new(set.consts.clone()))).render_module(module, &library[module], &snapfire_fsr_core::ValueMap::default(), &library).unwrap();
  assert_eq!(rendered.html, "<p>0.25|linear0.5,quadIn0.25</p>");
}

#[test]
fn a_package_the_application_vendors_is_not_followed_unless_it_is_svelte_easing() {
  let page = b"import { quadIn } from \"curves\";\nexport default function Page() {\n  return <p>{quadIn(0.5)}</p>;\n}\n";
  let dir = app("vendored_package", &[("routes/page.tsx", page), ("vendor/curves/index.js", EASING)]);
  let mut set = ComponentSet::new(&dir).with_vendored([("curves".to_owned(), "vendor/curves/index.js".to_owned())]);
  let lowered = set.lower("routes/page.tsx#default").map_err(|e| e.to_string());
  std::fs::remove_dir_all(&dir).unwrap();
  set.settle_fills();
  let stopped = lowered.err().or_else(|| set.browser_only.first().map(|(_, residue)| residue.message.clone())).unwrap_or_default();
  assert!(stopped.contains("`quadIn`"), "{stopped}");
}
