//! A terminal application's loaders read the command line as `params`, so `Ctx` types every route's params as that string map with the route's own over it. A web application's params stay the route's own. Runs the real checker; when no checker is built, each test says so on the terminal and passes.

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

fn project(tag: &str, terminal: bool, files: &[(&str, &str)]) -> Scratch {
  let root = Scratch::new(tag);
  create(root.path(), NewOptions::default().fetch(false).terminal(terminal)).unwrap();
  for (path, text) in files {
    root.write(Path::new("app").join(path), text);
  }
  root
}

/// The checker's diagnostics in loader files. A scaffold made without fetching has no React declarations, so its pages' JSX is left out.
fn diagnostics(root: &Scratch, checker: &Path) -> Vec<String> {
  let app = root.join("app");
  let typecheck = Typecheck::beside(&app).checker(Some(checker.to_path_buf()));
  let (_, checked) = check(&app, &Options::beside(&app), &typecheck, |_| {}).unwrap_or_else(|e| panic!("{e}"));
  checked.expect("the checker ran").diagnostics.iter().map(|d| d.to_string()).filter(|d| d.contains(".loader.ts")).collect()
}

const INK_PAGE: &str = "import { Text } from \"@snapfire/fsr/terminal/ink\";\nimport type { RootProps } from \"@generated/client\";\n\nexport default function Page({ name, limit }: RootProps) {\n  return <Text>{name} {limit}</Text>;\n}\n";

const FLAG_LOADER: &str = "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ params }: Ctx<\"/\">) {\n  return {\n    name: params.file ?? \"tasks.json\",\n    limit: Number(params.limit ?? \"10\"),\n  };\n}\n";

/// DEFECTS 1.283.
#[test]
fn a_terminal_loader_reads_a_command_line_flag_from_params() {
  let Some(checker) = checker("a_terminal_loader_reads_a_command_line_flag_from_params") else { return };
  let root = project("terminal-params-flag", true, &[("routes/page.tsx", INK_PAGE), ("routes/page.loader.ts", FLAG_LOADER)]);
  let found = diagnostics(&root, &checker);
  assert!(found.is_empty(), "{found:#?}");
}

/// DEFECTS 1.283.
#[test]
fn a_terminal_routes_own_param_and_the_command_line_are_both_params() {
  let Some(checker) = checker("a_terminal_routes_own_param_and_the_command_line_are_both_params") else { return };
  let page = "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page({ id, verbose }: { id: string; verbose: boolean }) {\n  return <Text>{id} {String(verbose)}</Text>;\n}\n";
  let loader = "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ params }: Ctx<\"/list/{id}\">) {\n  const id: string = params.id;\n  return { id, verbose: params.verbose === \"true\" };\n}\n";
  let root = project(
    "terminal-params-route",
    true,
    &[("routes/page.tsx", INK_PAGE), ("routes/page.loader.ts", FLAG_LOADER), ("routes/list/[id]/page.tsx", page), ("routes/list/[id]/page.loader.ts", loader)],
  );
  let found = diagnostics(&root, &checker);
  assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn a_web_loaders_params_are_only_its_routes_own() {
  let Some(checker) = checker("a_web_loaders_params_are_only_its_routes_own") else { return };
  let page = "export default function Page({ name }: { name: string }) {\n  return <p>{name}</p>;\n}\n";
  let root = project("web-params-own", false, &[("routes/page.tsx", page), ("routes/page.loader.ts", "import type { Ctx } from \"@snapfire/fsr/host\";\n\nexport async function load({ params }: Ctx<\"/\">) {\n  return { name: params.file ?? \"none\" };\n}\n")]);
  let found = diagnostics(&root, &checker);
  assert!(found.iter().any(|d| d.contains("Property 'file' does not exist")), "{found:#?}");
}
