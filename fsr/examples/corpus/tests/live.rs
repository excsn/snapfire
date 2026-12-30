//! Every documentation example on a page of one application per framework, loaded through the stock host by `fsr test`: the document answers 200, its islands hydrate to the server's markup, the page shows what the server sent, every button is clicked and nothing is logged as an error. The Svelte and Vue applications are typechecked as well. An example whose page cannot do that for a reason of its own is named in `live_reasons.txt` with the reason. One that is named and passes is a failure, so the file holds nothing stale.
//!
//! React's examples run in several applications, a process each. `--list` and `<name> --exact` are what a runner such as nextest calls. `LIVE_KEEP=<dir>` writes the applications there and leaves them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use corpus::copy;
use snapfire_fsr_cli::typecheck::Typecheck;
use snapfire_fsr_cli::vendor::{hosts, Spec};
use snapfire_fsr_cli::{test, Options};

/// How many applications React's examples are split over.
const REACT_APPS: usize = 6;

/// The TypeScript the Svelte and Vue applications are checked with.
const TYPESCRIPT: &str = "7.0.2";

struct Framework {
  name: &'static str,
  examples: &'static str,
  outcomes: &'static str,
  template: &'static str,
  /// What the examples import, vendored once per target directory.
  vendored: &'static [&'static str],
}

const REACT: Framework = Framework { name: "react", examples: "react_dev", outcomes: "outcomes.txt", template: "template", vendored: &["react@19.3.1", "react-dom@19.3.1"] };
const VUE: Framework = Framework { name: "vue", examples: "vuejs_org", outcomes: "vue_outcomes.txt", template: "template_vue", vendored: &["vue@3.5.44", "js-confetti@0.13.1", "lodash-es@4.17.21", "marked@16.4.1"] };
const SVELTE: Framework = Framework { name: "svelte", examples: "svelte_dev", outcomes: "svelte_outcomes.txt", template: "template_svelte", vendored: &["svelte@5.57.2", "d3-scale@4.0.2", "d3-interpolate@3.0.1", "marked@16.4.1"] };

fn root() -> &'static Path {
  Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// Each line's name with what follows its tab.
fn lines(file: &str) -> BTreeMap<String, String> {
  std::fs::read_to_string(root().join(file)).unwrap_or_default().lines().filter_map(|line| line.split_once('\t')).map(|(name, rest)| (name.to_owned(), rest.to_owned())).collect()
}

/// The names under `everyday/<framework>`: patterns people write that the documentation has no example of.
fn everyday(framework: &Framework) -> Vec<String> {
  let mut names: Vec<String> = std::fs::read_dir(root().join("everyday").join(framework.name)).unwrap().flatten().filter(|entry| entry.path().is_dir()).map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
  names.sort();
  names
}

/// The runs, each the examples of one application.
fn runs() -> Vec<(String, &'static Framework, Vec<String>)> {
  let reasons = lines("live_reasons.txt");
  let built = |framework: &Framework| -> Vec<String> {
    let documented = lines(framework.outcomes).into_iter().filter(|(name, outcome)| !outcome.starts_with("refused") && !reasons.get(name).is_some_and(|reason| reason.starts_with("left out: "))).map(|(name, _)| name);
    everyday(framework).into_iter().chain(documented).collect()
  };
  let mut runs = vec![(VUE.name.to_owned(), &VUE, built(&VUE)), (SVELTE.name.to_owned(), &SVELTE, built(&SVELTE))];
  let react = built(&REACT);
  let size = react.len().div_ceil(REACT_APPS);
  runs.extend(react.chunks(size).enumerate().map(|(at, names)| (format!("{}_{}", REACT.name, at + 1), &REACT, names.to_vec())));
  runs
}

/// The vendored modules of `framework` in a tree of their own, fetched by the first run that wants them.
fn vendored(framework: &Framework) -> PathBuf {
  let kept = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("live-{}-{}", framework.name, framework.vendored.join("+").replace('/', "_")));
  std::fs::create_dir_all(&kept).unwrap();
  let lock = std::fs::File::create(kept.join("lock")).unwrap();
  lock.lock().unwrap();
  let app = kept.join("app");
  if !kept.join("ready").exists() {
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(app.join("routes")).unwrap();
    std::fs::create_dir_all(kept.join("config")).unwrap();
    std::fs::copy(root().join(framework.template).join("fsr.common.toml"), kept.join("config/fsr.common.toml")).unwrap();
    let specs = framework.vendored.iter().map(|spec| Spec::parse(spec).unwrap()).collect();
    snapfire_fsr_cli::add::add(&app, specs, &[], false, &hosts(&app, &[])).unwrap();
    std::fs::write(kept.join("ready"), "").unwrap();
  }
  app
}

fn page(framework: &Framework, name: &str, example: &Path) -> String {
  let extension = framework.name;
  if extension != "react" {
    return format!("import {{ Island }} from \"@snapfire/fsr/template\";\nimport App from \"@src/{name}/App.{extension}\";\n\nexport default function Page() {{\n  return (\n    <main id=\"example\">\n      <Island>\n        <App />\n      </Island>\n    </main>\n  );\n}}\n");
  }
  let named = std::fs::read_to_string(example.join("App.js")).is_ok_and(|s| !s.contains("export default") && s.contains("export function App"));
  let import = if named { "{ App }" } else { "App" };
  format!("import {import} from \"@src/{name}/App.js\";\n\nexport default function Page() {{\n  return (\n    <main id=\"example\">\n      <App />\n    </main>\n  );\n}}\n")
}

fn app_of(framework: &Framework, names: &[String], dir: &Path) -> PathBuf {
  let _ = std::fs::remove_dir_all(dir);
  let app = dir.join("app");
  copy(&vendored(framework), &app);
  std::fs::create_dir_all(dir.join("config")).unwrap();
  std::fs::copy(root().join(framework.template).join("fsr.common.toml"), dir.join("config/fsr.common.toml")).unwrap();
  let outcomes = lines(framework.outcomes);
  for name in names {
    let ours = root().join("everyday").join(framework.name).join(name);
    let (example, source) = (if ours.is_dir() { ours } else { root().join(framework.examples).join(name) }, app.join("src").join(name));
    copy(&example, &source);
    // react.dev's TypeScript examples carry an `App.js` shim, `export default App = AppTSX;`, that throws in a module.
    if source.join("App.tsx").exists() {
      let _ = std::fs::remove_file(source.join("App.js"));
    }
    std::fs::create_dir_all(app.join("routes").join(name)).unwrap();
    std::fs::write(app.join("routes").join(name).join("page.tsx"), page(framework, name, &source)).unwrap();
  }
  let list = |names: Vec<&String>| names.iter().map(|name| format!("  \"{name}\",\n")).collect::<String>();
  let browser = names.iter().filter(|name| outcomes.get(*name).is_some_and(|outcome| outcome.starts_with("client:"))).collect();
  std::fs::create_dir_all(app.join("tests")).unwrap();
  std::fs::write(app.join("tests/pages.ts"), format!("export const PAGES: string[] = [\n{}];\n\n/** The ones the build says it leaves to the browser. */\nexport const BROWSER: string[] = [\n{}];\n", list(names.iter().collect()), list(browser))).unwrap();
  std::fs::copy(root().join("live.spec.tsx"), app.join("tests/live.spec.tsx")).unwrap();
  app
}

/// What is wrong with the run: a page that fails with no reason written down and a reason written down for a page that passes.
fn problems(framework: &Framework, names: &[String], dir: &Path) -> Vec<String> {
  let app = app_of(framework, names, dir);
  // React's examples are untyped JavaScript, whose props the checker cannot know.
  let typecheck = Typecheck::default().enabled(framework.name != REACT.name).version(Some(TYPESCRIPT.to_owned()));
  let summary = match test::run(&app, &Options::beside(&app), &typecheck, None) {
    Ok(summary) => summary,
    Err(e) => return vec![format!("{}: {e}", framework.name)],
  };
  let reasons = lines("live_reasons.txt");
  let mut ended: BTreeMap<&str, Option<String>> = BTreeMap::new();
  for line in &summary.lines {
    let (head, failure) = line.split_once('\n').unwrap_or((line, ""));
    let Some((name, how)) = head.rsplit_once(": ").and_then(|(_, rest)| rest.split_once(" ... ")) else { continue };
    let said: Vec<&str> = failure.lines().filter(|line| !line.trim_start().starts_with("at ") && !line.trim().is_empty()).collect();
    ended.insert(name, (how != "ok").then(|| said.join("\n")));
  }
  names
    .iter()
    .filter_map(|name| match (ended.get(name.as_str()), reasons.get(name)) {
      (None, _) => Some(format!("{name}\n  was not run")),
      (Some(Some(failure)), None) => Some(format!("{name}\n{failure}")),
      (Some(None), Some(_)) => Some(format!("{name}\n  passes: take its line out of live_reasons.txt")),
      _ => None,
    })
    .collect()
}

fn main() {
  let args: Vec<String> = std::env::args().skip(1).collect();
  let runs = runs();
  if args.iter().any(|arg| arg == "--list") {
    if !args.iter().any(|arg| arg == "--ignored") {
      runs.iter().for_each(|(name, _, _)| println!("{name}: test"));
    }
    return;
  }
  let exact = args.iter().any(|arg| arg == "--exact");
  let filter = args.iter().find(|arg| !arg.starts_with('-'));
  let chosen: Vec<_> = runs.into_iter().filter(|(name, _, _)| filter.is_none_or(|f| if exact { name == f } else { name.contains(f.as_str()) })).collect();
  let mut failed = 0;
  if let [(name, framework, names)] = chosen.as_slice() {
    let kept = std::env::var_os("LIVE_KEEP").map(PathBuf::from);
    let dir = kept.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("fsr-corpus-live-{}", std::process::id()))).join(name);
    let problems = problems(framework, names, &dir);
    if kept.is_none() {
      let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
    problems.iter().for_each(|problem| println!("{problem}\n"));
    failed = usize::from(!problems.is_empty());
    println!("test {name} ... {} ({} pages, {} wrong)", if failed == 0 { "ok" } else { "FAILED" }, names.len(), problems.len());
  } else {
    let exe = std::env::current_exe().unwrap();
    for run in corpus::each(&chosen, |(name, _, _)| std::process::Command::new(&exe).args(["--exact", name]).output().unwrap()) {
      String::from_utf8_lossy(&run.stdout).lines().filter(|line| !line.starts_with("test result:")).for_each(|line| println!("{line}"));
      eprint!("{}", String::from_utf8_lossy(&run.stderr));
      failed += usize::from(!run.status.success());
    }
  }
  println!("test result: {}. {} passed; {failed} failed", if failed == 0 { "ok" } else { "FAILED" }, chosen.len() - failed);
  if failed > 0 {
    std::process::exit(101);
  }
}
