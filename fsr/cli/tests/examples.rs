//! Every example as a checkout holds it: copied without anything a build, a
//! test or a bundle wrote, then built, its specs run, booted from its sources,
//! bundled and booted from its deploy tree. An output left on disk by an
//! earlier run hides a defect every one of those steps would otherwise show.

use std::path::{Path, PathBuf};

use snapfire_fsr_cli::{build, bundle, test, write, Options};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::{Host, RenderMode};
use snapfire_fsr_runtime::SessionCell;

fn examples() -> PathBuf {
  Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples").canonicalize().unwrap()
}

/// `from` copied to `to` as a checkout would hold it: the files git tracks or would track, nothing it ignores.
fn checkout(from: &Path, to: &Path) {
  let listed = std::process::Command::new("git").current_dir(from).args(["ls-files", "--cached", "--others", "--exclude-standard", "-z"]).output().unwrap();
  assert!(listed.status.success(), "git ls-files in {}: {}", from.display(), String::from_utf8_lossy(&listed.stderr));
  for file in String::from_utf8(listed.stdout).unwrap().split('\0').filter(|f| !f.is_empty() && from.join(f).exists()) {
    let target = to.join(file);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::copy(from.join(file), &target).unwrap();
  }
  copy_types(from, to);
}

/// Every `app/types/` under `from` copied to the same place under `to`: a
/// shell's and each of its sites'.
fn copy_types(from: &Path, to: &Path) {
  copy_dir(&from.join("app/types"), &to.join("app/types"));
  let Ok(entries) = std::fs::read_dir(from) else { return };
  for entry in entries.flatten() {
    let name = entry.file_name().to_string_lossy().into_owned();
    if entry.path().is_dir() && !["app", "target", "node_modules"].contains(&name.as_str()) && !name.starts_with('.') {
      copy_types(&entry.path(), &to.join(&name));
    }
  }
}

/// `from` copied whole into `to`, when it exists. An example's `app/types/` is
/// ignored by git and written by `fsr types`, which fetches; the checkout takes
/// the source tree's so the typecheck sees what a developer's would.
fn copy_dir(from: &Path, to: &Path) {
  let Ok(entries) = std::fs::read_dir(from) else { return };
  std::fs::create_dir_all(to).unwrap();
  for entry in entries.flatten() {
    let path = entry.path();
    match path.is_dir() {
      true => copy_dir(&path, &to.join(entry.file_name())),
      false => {
        std::fs::copy(&path, to.join(entry.file_name())).unwrap();
      }
    }
  }
}

/// Every `config/fsr.common.toml` under `root`, a site's beside its shell's; sorted so a shell precedes its sites.
fn configs(root: &Path) -> Vec<PathBuf> {
  let mut found = Vec::new();
  let mut stack = vec![root.to_path_buf()];
  while let Some(dir) = stack.pop() {
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
      let path = entry.path();
      let name = entry.file_name().to_string_lossy().into_owned();
      if !path.is_dir() || ["target", "node_modules", "deploy", "app"].contains(&name.as_str()) || name.starts_with('.') {
        continue;
      }
      if path.join("config/fsr.common.toml").is_file() {
        found.push(path.join("config/fsr.common.toml"));
      }
      stack.push(path);
    }
  }
  found.sort();
  found
}

/// Why `config` cannot boot headless from its tree alone, when it cannot.
fn skipped(example: &Path, config: &str) -> Option<&'static str> {
  if !example.join("app").is_dir() {
    return Some("it has no app directory; its binary builds its own host");
  }
  if config.lines().any(|l| l.starts_with("[site]")) {
    return Some("a site ships inside its shell's tree");
  }
  if config.lines().any(|l| l.trim() == "runs = \"terminal\"") {
    return Some("a terminal program serves nothing");
  }
  if config.lines().any(|l| l.starts_with("[sites")) {
    return Some("a shell needs its site artifacts placed beside the tree");
  }
  None
}

/// The host booted from the configuration under `root` and `/` rendered by it.
/// Whether the host refused for an extension or a native module the application's own binary registers, which the stock host cannot.
fn needs_its_binary(e: &snapfire_fsr_host::HostError) -> bool {
  matches!(e, snapfire_fsr_host::HostError::Bind(snapfire_fsr_host::BindError::UnknownExtension { .. } | snapfire_fsr_host::BindError::UnknownNative { .. }))
}

/// Boots the stock host over `root` and renders `/`. `Ok(None)` when the host refused for something only the application's binary registers.
/// `app` built as `fsr build` builds it, the bundle compiled and its assets placed, answering how many errors its type check found. An application whose crate has a `#[service]` takes its contract from its built binary, which a checkout does not hold: it is lowered and written without the compile and is not booted below.
fn assembled(app: &Path) -> Result<usize, snapfire_fsr_cli::BuildError> {
  match snapfire_fsr_cli::dev::emit(app, snapfire_fsr_cli::dev::DevOptions::beside(app)) {
    Ok(emitted) => Ok(emitted.checked.as_ref().map_or(0, |checked| checked.errors())),
    Err(snapfire_fsr_cli::BuildError::Linked(_)) => write(app, &build(app, &Options::beside(app))?).map(|_| 0),
    Err(e) => Err(e),
  }
}

/// The second answer holds each path the document at `/` links that neither `serve/` under `root` holds nor the host answers.
fn boot_and_render(root: &Path) -> (Result<Option<String>, String>, Result<Vec<String>, String>) {
  let host = Config::load(root)
    .map_err(|e| e.to_string())
    .map(|mut config| {
      if config.session.key.is_none() {
        config.session.key = Some(snapfire_fsr_host::config::Secret::new("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"));
      }
      config
    })
    .and_then(|config| Host::from_config(config).map_err(|e| e.to_string()))
    .and_then(|builder| match builder.build() {
      Ok(host) => Ok(Ok(host)),
      Err(e) if needs_its_binary(&e) => Ok(Err(e.to_string())),
      Err(e) => Err(e.to_string()),
    });
  let host = match host {
    Ok(Ok(host)) => host,
    Ok(Err(why)) => return (Ok(Some(why)), Err("not booted".to_owned())),
    Err(e) => return (Err(e), Err("not booted".to_owned())),
  };
  let runtime = tokio::runtime::Runtime::new().unwrap();
  let rendered = runtime.block_on(host.render_to_string("/", RenderMode::Html, SessionCell::default())).map_err(|e| e.to_string()).map(|html| {
    linked(&html).into_iter().filter(|path| !root.join("serve").join(path.trim_start_matches('/')).is_file() && runtime.block_on(host.handle(http::Request::get(path.as_str()).body(bytes::Bytes::new()).unwrap())).status() == http::StatusCode::NOT_FOUND).collect()
  });
  (Ok(None), rendered)
}

/// The paths on this origin a document's `<link>` and `<script>` tags name, query and fragment dropped.
fn linked(html: &str) -> Vec<String> {
  let mut paths = Vec::new();
  for (tag, attribute) in [("<link", " href=\""), ("<script", " src=\"")] {
    for rest in html.split(tag).skip(1) {
      let element = &rest[..rest.find('>').unwrap_or(rest.len())];
      let Some(at) = element.find(attribute) else { continue };
      let value = &element[at + attribute.len()..];
      let value = &value[..value.find('"').unwrap_or(value.len())];
      let path = value.split(['?', '#']).next().unwrap_or(value);
      if path.starts_with('/') && !path.starts_with("//") && !paths.iter().any(|seen| seen == path) {
        paths.push(path.to_owned());
      }
    }
  }
  paths
}

#[test]
fn every_example_builds_tests_and_boots_from_a_checkout() {
  snapfire_fsr_test_internal::use_build_tools();
  let scratch = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-examples-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&scratch);
  let examples = examples();
  for entry in std::fs::read_dir(&examples).unwrap().flatten().filter(|e| e.path().is_dir()) {
    let name = entry.file_name().to_string_lossy().into_owned();
    if name == "target" {
      continue;
    }
    if name == "conformance" {
      for inner in std::fs::read_dir(entry.path()).unwrap().flatten().filter(|e| e.path().is_dir()) {
        checkout(&inner.path(), &scratch.join("conformance").join(inner.file_name()));
      }
      continue;
    }
    checkout(&entry.path(), &scratch.join(&name));
  }
  let configs = configs(&scratch);
  assert!(configs.len() > 10, "{configs:?}");

  let mut failed = Vec::new();
  let mut booted = 0;
  let mut tested = 0;
  for config_path in configs {
    let project = config_path.parent().unwrap().parent().unwrap();
    let name = project.strip_prefix(&scratch).unwrap().to_string_lossy().into_owned();
    let config = std::fs::read_to_string(&config_path).unwrap();
    let app = project.join("app");
    if !app.is_dir() {
      println!("{name}: skipped, it has no app directory; its binary builds its own host");
      continue;
    }
    match assembled(&app) {
      Ok(0) => {}
      Ok(errors) => {
        failed.push(format!("{name}: its type check found {errors} errors"));
        continue;
      }
      Err(e @ (snapfire_fsr_cli::BuildError::MdxFeature { .. } | snapfire_fsr_cli::BuildError::TerminalFeature(_))) => {
        println!("{name}: skipped, {e}");
        continue;
      }
      Err(e) => {
        failed.push(format!("{name}: did not build: {e}"));
        continue;
      }
    }
    // DEFECTS 1.415: what the compiler wrote about the bundle is what the host's reader takes.
    let facts = app.join("dist").join(snapfire_fsr_host::config::BUILD_FACTS_FILE);
    if let Ok(text) = std::fs::read_to_string(&facts) {
      use snapfire_fsr_host::config::BuildFacts;
      let written: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", facts.display()));
      for key in written.as_object().into_iter().flat_map(|keys| keys.keys()) {
        if !BuildFacts::KEYS.contains(&key.as_str()) && !BuildFacts::UNREAD.contains(&key.as_str()) {
          failed.push(format!("{name}: the compiler wrote `{key}` in {}, which the host's reader does not know", snapfire_fsr_host::config::BUILD_FACTS_FILE));
        }
      }
      if let Err((_, e)) = BuildFacts::read(&app.join("dist")) {
        failed.push(format!("{name}: {} is not what the host reads: {e}", snapfire_fsr_host::config::BUILD_FACTS_FILE));
      }
    }
    if app.join("tests").is_dir() {
      match test::run(&app, &Options::beside(&app), &snapfire_fsr_cli::typecheck::Typecheck::beside(&app), None) {
        Ok(summary) if summary.failed == 0 => {
          tested += 1;
          println!("{name}: {} specs passed", summary.passed);
        }
        Ok(summary) => {
          let lines: Vec<&String> = summary.lines.iter().filter(|line| line.contains("FAILED")).collect();
          failed.push(format!("{name}: {} specs failed\n{}", summary.failed, lines.iter().map(|l| l.as_str()).collect::<Vec<_>>().join("\n")));
          continue;
        }
        Err(e) => {
          failed.push(format!("{name}: fsr test did not run: {e}"));
          continue;
        }
      }
    }
    if let Some(why) = skipped(project, &config) {
      println!("{name}: not booted, {why}");
      continue;
    }

    let (source_boot, source_render) = boot_and_render(project);
    match &source_boot {
      Err(e) => {
        failed.push(format!("{name}: did not boot from its sources: {e}"));
        continue;
      }
      Ok(Some(why)) => {
        println!("{name}: not booted, its binary registers what the stock host lacks: {why}");
        continue;
      }
      Ok(None) => {}
    }
    let tree = project.join("tree");
    if let Err(e) = bundle::run_checked(&app, &tree, false) {
      failed.push(format!("{name}: did not bundle: {e}"));
      continue;
    }
    let (tree_boot, tree_render) = boot_and_render(&tree);
    match (&tree_boot, &source_render, &tree_render) {
      (Err(e), _, _) => failed.push(format!("{name}: booted from its sources, not from its tree: {e}")),
      (Ok(Some(why)), _, _) => failed.push(format!("{name}: booted from its sources, not from its tree: {why}")),
      (Ok(None), Ok(_), Err(e)) => failed.push(format!("{name}: rendered / from its sources, not from its tree: {e}")),
      (Ok(None), _, Ok(missing)) if !missing.is_empty() => failed.push(format!("{name}: the document at / links files its tree does not serve: {}", missing.join(", "))),
      _ => {
        booted += 1;
        println!("{name}: booted from its tree, / {}", if source_render.is_ok() { "rendered" } else { "unrendered from either" });
      }
    }
  }
  let _ = std::fs::remove_dir_all(&scratch);
  assert!(failed.is_empty(), "{}", failed.join("\n"));
  assert!(tested > 8, "only {tested} examples ran their specs");
  assert!(booted > 5, "only {booted} examples booted");
}
