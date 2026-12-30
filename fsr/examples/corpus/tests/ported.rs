//! Applications written the way a framework's documentation writes them, one pattern each, under `ported/<framework>/` and the exercises of SvelteKit's tutorial: each is migrated as `fsr migrate` does and put through the build and the type check. One passes or every file the check stops on has a note naming it. `PORTED_KEEP=<dir>` leaves the migrated projects there.

use std::path::{Path, PathBuf};

use snapfire_fsr_cli::typecheck::Typecheck;
use snapfire_fsr_cli::Options;

/// What stops with no note for a reason of its own, with that reason. One listed that passes is a failure.
const KNOWN: &[(&str, &str)] = &[("sveltekit/tutorial-advanced-sveltekit-advanced-routing-optional-params", "untyped JavaScript that reads an object by any string, which a strict TypeScript loader refuses")];

/// The files the build or the type check stops on, each with what it says.
fn stops(app: &Path) -> Vec<(String, String)> {
  let checked = match snapfire_fsr_cli::check(app, &Options::beside(app), &Typecheck::beside(app), |_| {}) {
    Ok((_, checked)) => checked.expect("snapfiretc is on PATH"),
    Err(e) => {
      let said = e.to_string().replace(&format!("{}/", app.display()), "");
      let line = said.lines().next().unwrap_or_default().to_owned();
      return vec![(line.split(':').next().unwrap_or_default().to_owned(), line)];
    }
  };
  checked.diagnostics.iter().map(|d| (d.file.clone().unwrap_or_default(), d.to_string())).collect()
}

/// The applications under `ported/<framework>`; for SvelteKit the exercises of its tutorial that build.
fn cases(framework: &str) -> Vec<PathBuf> {
  let root = Path::new(env!("CARGO_MANIFEST_DIR"));
  let mut cases: Vec<PathBuf> = match framework {
    "sveltekit" => std::fs::read_to_string(root.join("sveltekit_outcomes.txt")).unwrap().lines().filter_map(|line| line.split_once('\t')).filter(|(_, outcome)| !outcome.starts_with("refused")).map(|(name, _)| root.join("sveltekit_tutorial").join(name)).collect(),
    _ => std::fs::read_dir(root.join("ported").join(framework)).unwrap().flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect(),
  };
  cases.sort();
  cases
}

fn problems(framework: &str, dir: &Path) -> Vec<String> {
  let cases = cases(framework);
  corpus::each(&cases, |case| {
    let name = case.file_name().unwrap().to_string_lossy().into_owned();
    let to = dir.join(framework).join(&name);
    let _ = std::fs::remove_dir_all(&to);
    let ran = std::panic::catch_unwind(|| snapfire_fsr_cli::migrate::run(case, &to, true, None));
    let migrated = match ran {
      Ok(Ok(migrated)) => migrated,
      Ok(Err(e)) => return Some(format!("{framework}/{name}: not migrated: {e}")),
      Err(_) => return Some(format!("{framework}/{name}: the migration panicked")),
    };
    let noted = |file: &str| migrated.report.notes.iter().any(|note| note.file.trim_start_matches("app/") == file);
    let silent: Vec<String> = stops(&to.join("app")).into_iter().filter(|(file, _)| !noted(file)).map(|(_, said)| format!("  {said}")).collect();
    let case = format!("{framework}/{name}");
    match (silent.is_empty(), KNOWN.iter().any(|(known, _)| *known == case)) {
      (false, false) => Some(format!("{case}\n{}", silent.join("\n"))),
      (true, true) => Some(format!("{case}: passes; take it out of `KNOWN`")),
      _ => None,
    }
  })
  .into_iter()
  .flatten()
  .collect()
}

fn hold(framework: &str) {
  let kept = std::env::var_os("PORTED_KEEP").map(PathBuf::from);
  let dir = kept.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("fsr-ported-{}", std::process::id())));
  let problems = problems(framework, &dir);
  if kept.is_none() {
    let _ = std::fs::remove_dir_all(dir.join(framework));
  }
  assert!(problems.is_empty(), "{} stop with no note:\n{}", problems.len(), problems.join("\n"));
}

#[test]
fn every_next_pattern_passes_the_check_or_is_noted() {
  hold("next");
}

#[test]
fn every_nuxt_pattern_passes_the_check_or_is_noted() {
  hold("nuxt");
}

#[test]
fn every_sveltekit_exercise_that_builds_passes_the_check_or_is_noted() {
  hold("sveltekit");
}
