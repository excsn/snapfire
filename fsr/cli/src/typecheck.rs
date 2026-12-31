//! The typechecker as a peer process: `fsr` spawns `snapfiretc` over the
//! `tsconfig.json` the build wrote and renders what it says in its own
//! report. The checker owns which TypeScript runs and where it comes from;
//! `[typecheck]` beside the app says which version. `pin` records the
//! checker's default there when a project's dependencies are set up, so every
//! later build asks for the same; a check never writes it.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde::Deserialize;

use crate::BuildError;

/// The checker binary, found the way `snapfirec` is.
pub const CHECKER: &str = "snapfiretc";

/// The tsconfig the build writes over the modules the browser loads, checked against the target's library where `tsconfig.json` is checked against the server's.
pub const BROWSER_CONFIG: &str = "tsconfig.browser.json";

/// The checks a build started: `tsconfig.json`'s and, when the build wrote one, [`BROWSER_CONFIG`]'s with the modules it lists.
pub struct Running {
  app: PathBuf,
  all: Child,
  browser: Option<(Child, Vec<String>)>,
  svelte: Option<Child>,
}

#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Typecheck {
  pub enabled: bool,
  /// The checker; `$SNAPFIRETC`, beside this binary, then `PATH` when absent.
  pub checker: Option<PathBuf>,
  /// A compiler for the checker to use as given, rather than resolving one.
  pub tsc: Option<PathBuf>,
  /// The TypeScript version to check with; the checker's default when absent.
  pub version: Option<String>,
  /// The integrity a fetched compiler must have, for a version the checker pins no hash for.
  pub expect: Option<String>,
}

impl Typecheck {
  pub fn enabled(mut self, enabled: bool) -> Self {
    self.enabled = enabled;
    self
  }

  pub fn checker(mut self, checker: Option<PathBuf>) -> Self {
    self.checker = checker;
    self
  }

  pub fn tsc(mut self, tsc: Option<PathBuf>) -> Self {
    self.tsc = tsc;
    self
  }

  pub fn version(mut self, version: Option<String>) -> Self {
    self.version = version;
    self
  }

  pub fn expect(mut self, expect: Option<String>) -> Self {
    self.expect = expect;
    self
  }

}

impl Typecheck {
  /// The `[typecheck]` section of the configuration beside `app`. A project
  /// with no configuration checks with the checker's default version and
  /// writes nothing.
  pub fn beside(app: &Path) -> Self {
    let mut options = Self { enabled: true, ..Self::default() };
    let root = crate::serve::project_root(app);
    let Ok(config) = snapfire_fsr_host::config::Config::read(&root) else { return options };
    if let Some(section) = &config.typecheck {
      options.enabled = section.enabled.unwrap_or(true);
      options.version = section.version.clone();
      options.expect = section.sha512.clone();
      options.tsc = section.tsc.as_ref().map(PathBuf::from);
    }
    options
  }
}

#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
pub struct Diagnostic {
  #[serde(default)]
  pub file: Option<String>,
  pub line: u32,
  pub column: u32,
  pub code: String,
  pub severity: String,
  pub message: String,
}

impl std::fmt::Display for Diagnostic {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    if let Some(file) = &self.file {
      write!(f, "{file}({},{}): ", self.line, self.column)?;
    }
    write!(f, "{} ", self.severity)?;
    if !self.code.is_empty() {
      write!(f, "{}: ", self.code)?;
    }
    f.write_str(&self.message)
  }
}

impl Diagnostic {
  pub fn is_error(&self) -> bool {
    self.severity == "error"
  }
}

#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
pub struct Checked {
  pub version: String,
  pub source: String,
  #[serde(default)]
  pub sha512: Option<String>,
  /// Whether the checker's own source carries the hash for this version, so an integrity is worth recording.
  #[serde(default)]
  pub pinned: bool,
  pub diagnostics: Vec<Diagnostic>,
}

impl Checked {
  pub fn errors(&self) -> usize {
    self.diagnostics.iter().filter(|d| d.is_error()).count()
  }

  /// The report row: what ran, from where and what it found.
  pub fn row(&self) -> String {
    let found = match (self.errors(), self.diagnostics.len()) {
      (0, 0) => "clean".to_owned(),
      (0, n) => plural(n, "warning"),
      (e, n) if e == n => plural(e, "error"),
      (e, n) => format!("{}, {}", plural(e, "error"), plural(n - e, "warning")),
    };
    format!("tsc {} from {}, {found}", self.version, self.source)
  }
}

fn plural(count: usize, word: &str) -> String {
  if count == 1 { format!("1 {word}") } else { format!("{count} {word}s") }
}

/// The checker: as given, else `$SNAPFIRETC`, else beside this binary, else on `PATH`.
pub fn find_checker(explicit: Option<&Path>) -> PathBuf {
  match explicit {
    Some(path) => path.to_path_buf(),
    None if std::env::var_os("SNAPFIRETC").is_some_and(|v| !v.is_empty()) => PathBuf::from(std::env::var_os("SNAPFIRETC").unwrap()),
    None => {
      let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join(CHECKER)));
      beside.filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(CHECKER))
    }
  }
}

/// Starts the checker over the app's `tsconfig.json` and its [`BROWSER_CONFIG`], so both run while the
/// bundle compiles. `None` when typechecking is off, the tsconfig has not
/// been written yet or no checker is installed.
pub fn spawn(app: &Path, options: &Typecheck) -> Result<Option<Running>, BuildError> {
  if !options.enabled || !app.join("tsconfig.json").is_file() {
    return Ok(None);
  }
  let checker = find_checker(options.checker.as_deref());
  if matches!(crate::install::ensure(&crate::install::CHECKER, &checker)?, crate::install::Ready::Skipped) {
    return Ok(None);
  }
  let Some(all) = started(&checker, app, "tsconfig.json", options)? else { return Ok(None) };
  let browser = match std::fs::read_to_string(app.join(BROWSER_CONFIG)) {
    Ok(text) => {
      let files: Vec<String> = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|config| config["files"].as_array().map(|files| files.iter().filter_map(|f| f.as_str().map(str::to_owned)).collect())).unwrap_or_default();
      started(&checker, app, BROWSER_CONFIG, options)?.map(|child| (child, files))
    }
    Err(_) => None,
  };
  let converted = std::fs::read_dir(app.join(crate::svelte_typed::DIR)).is_ok_and(|mut entries| entries.next().is_some());
  let svelte = match converted && app.join(crate::svelte_typed::CONFIG).is_file() {
    true => started(&checker, app, crate::svelte_typed::CONFIG, options)?,
    false => None,
  };
  Ok(Some(Running { app: app.to_path_buf(), all, browser, svelte }))
}

/// The checker started over `config`, `None` when it is not installed.
fn started(checker: &Path, app: &Path, config: &str, options: &Typecheck) -> Result<Option<Child>, BuildError> {
  let mut command = Command::new(checker);
  command.arg("--root").arg(app).args(["--config", config, "--format", "json"]);
  if let Some(tsc) = &options.tsc {
    command.arg("--tsc").arg(tsc);
  }
  if let Some(version) = &options.version {
    command.args(["--tsc-version", version]);
  }
  if let Some(expect) = &options.expect {
    command.args(["--expect", expect]);
  }
  command.args(registry_args(app)?);
  match crate::owned::spawn(command.stdout(Stdio::piped())) {
    Ok(child) => Ok(Some(child)),
    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
    Err(e) => Err(BuildError::Typecheck(format!("{}: {e}", checker.display()))),
  }
}

/// The package the checker fetches TypeScript as, which `[vendor.sources]` reads its source by.
const TYPESCRIPT_PACKAGE: &str = "@typescript/typescript";

/// What tells the checker where TypeScript comes from: `--registry` and `--token-env` for a registry the configuration names, `--offline` for a source read from disk and nothing for the public registry.
pub(crate) fn registry_args(app: &Path) -> Result<Vec<String>, BuildError> {
  let sources = crate::sources::Sources::of(app, crate::types::NPM_REGISTRY)?;
  let mut args = Vec::new();
  match sources.registry_of(TYPESCRIPT_PACKAGE) {
    None => args.push("--offline".to_owned()),
    Some((url, token_env)) => {
      if url.trim_end_matches('/') != crate::types::NPM_REGISTRY {
        args.extend(["--registry".to_owned(), url.to_owned()]);
      }
      if let Some(name) = token_env {
        args.extend(["--token-env".to_owned(), name.to_owned()]);
      }
    }
  }
  Ok(args)
}

/// Waits for the spawned checks and reads one report: every diagnostic of `tsconfig.json`'s check and those of the browser's check in the modules it lists that the first did not report.
pub fn finish(running: Option<Running>) -> Result<Option<Checked>, BuildError> {
  let Some(Running { app, all, browser, svelte }) = running else { return Ok(None) };
  let mut checked = report(all)?;
  if let Some((child, files)) = browser {
    let seen: std::collections::HashSet<(Option<String>, u32, u32, String)> = checked.diagnostics.iter().map(|d| (d.file.clone(), d.line, d.column, d.code.clone())).collect();
    let extra: Vec<Diagnostic> = report(child)?.diagnostics.into_iter().filter(|d| d.file.as_ref().is_some_and(|file| files.contains(file)) && !seen.contains(&(d.file.clone(), d.line, d.column, d.code.clone()))).collect();
    checked.diagnostics.extend(extra);
  }
  if let Some(child) = svelte {
    let prefix = format!("{}/", crate::svelte_typed::DIR);
    checked.diagnostics.extend(report(child)?.diagnostics.into_iter().filter(|d| d.file.as_ref().is_some_and(|file| file.starts_with(&prefix))));
  }
  crate::svelte_typed::remap(&app, &mut checked.diagnostics);
  Ok(Some(checked))
}

/// The report of one finished check.
fn report(child: Child) -> Result<Checked, BuildError> {
  let output = child.wait_with_output().map_err(|e| BuildError::Typecheck(e.to_string()))?;
  let text = String::from_utf8_lossy(&output.stdout);
  if text.trim().is_empty() {
    return Err(BuildError::Typecheck(format!("exited with {} and printed nothing", output.status)));
  }
  serde_json::from_str(text.trim()).map_err(|e| BuildError::Typecheck(format!("{e}: {}", text.trim())))
}

/// Records the checker's default TypeScript version in the configuration beside `app` when its `[typecheck]` names none. `None` when a version is named, the project has no TOML configuration or no checker answers.
pub fn pin(app: &Path, checker: Option<&Path>) -> Result<Option<(PathBuf, String)>, BuildError> {
  let root = crate::serve::project_root(app);
  let Ok(config) = snapfire_fsr_host::config::Config::read(&root) else { return Ok(None) };
  if config.typecheck.as_ref().is_some_and(|section| section.version.is_some()) {
    return Ok(None);
  }
  let Some(path) = config.sources.first().filter(|p| p.extension().is_some_and(|x| x == "toml")).cloned() else { return Ok(None) };
  let Ok(output) = crate::owned::output(Command::new(find_checker(checker)).arg("--version")) else { return Ok(None) };
  let Some(version) = default_version(&String::from_utf8_lossy(&output.stdout)) else { return Ok(None) };
  let named = path.strip_prefix(&root).map(|within| as_given(app, &root).join(within)).unwrap_or_else(|_| path.clone());
  Ok(record(&path, &version, None)?.then_some((named, version)))
}

/// `root`, the project directory resolved for `app`, spelled through `app` as the caller gave it: relative when `app` is.
fn as_given(app: &Path, root: &Path) -> PathBuf {
  if app.canonicalize().is_ok_and(|canonical| canonical == root) {
    return app.to_path_buf();
  }
  match app.components().next_back() {
    Some(std::path::Component::Normal(_)) => app.parent().map(Path::to_path_buf).unwrap_or_default(),
    _ => app.join(".."),
  }
}

/// The version in `snapfiretc --version`'s `(TypeScript <version> by default)`.
fn default_version(printed: &str) -> Option<String> {
  let rest = printed.split("(TypeScript ").nth(1)?;
  Some(rest.split(' ').next()?.to_owned()).filter(|v| !v.is_empty())
}

/// Both halves at once, for a caller with nothing to do meanwhile.
pub fn run(app: &Path, options: &Typecheck) -> Result<Option<Checked>, BuildError> {
  finish(spawn(app, options)?)
}

/// Writes `version` into the file's `[typecheck]` section, adding the section
/// when it has none. `false` when the section already names a version, so a
/// pin a person wrote is never rewritten.
pub fn record(path: &Path, version: &str, sha512: Option<&str>) -> Result<bool, BuildError> {
  let text = std::fs::read_to_string(path).map_err(|e| BuildError::Io(path.to_path_buf(), e))?;
  let Some(updated) = with_version(&text, version, sha512) else { return Ok(false) };
  std::fs::write(path, updated).map_err(|e| BuildError::Io(path.to_path_buf(), e))?;
  Ok(true)
}

/// The file's text with the version in its `[typecheck]` section or `None` when it already names one.
fn with_version(text: &str, version: &str, sha512: Option<&str>) -> Option<String> {
  let mut keys = vec![format!("version = \"{version}\"")];
  if let Some(sha512) = sha512 {
    keys.push(format!("sha512 = \"{sha512}\""));
  }
  let Some(header) = text.lines().position(|line| line.trim() == "[typecheck]") else {
    let separator = if text.is_empty() || text.ends_with("\n\n") { "" } else if text.ends_with('\n') { "\n" } else { "\n\n" };
    return Some(format!("{text}{separator}[typecheck]\n{}\n", keys.join("\n")));
  };
  let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
  for line in lines.iter().skip(header + 1) {
    let trimmed = line.trim();
    if trimmed.starts_with('[') {
      break;
    }
    if trimmed.starts_with("version") && trimmed.split('=').next().is_some_and(|k| k.trim() == "version") {
      return None;
    }
  }
  for (offset, key) in keys.into_iter().enumerate() {
    lines.insert(header + 1 + offset, key);
  }
  Some(lines.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_section_is_added_when_the_file_has_none() {
    let text = "[server]\nlisten = \"127.0.0.1:8080\"\n";
    let updated = with_version(text, "7.0.2", None).unwrap();
    assert!(updated.starts_with(text), "{updated}");
    assert!(updated.ends_with("[typecheck]\nversion = \"7.0.2\"\n"), "{updated}");
  }

  #[test]
  fn a_version_lands_in_the_section_that_exists_and_an_integrity_joins_it() {
    let text = "[typecheck]\nenabled = true\n\n[server]\nlisten = \"x\"\n";
    let updated = with_version(text, "7.1.0", Some("sha512-abc")).unwrap();
    assert_eq!(updated, "[typecheck]\nversion = \"7.1.0\"\nsha512 = \"sha512-abc\"\nenabled = true\n\n[server]\nlisten = \"x\"\n");
  }

  #[test]
  fn a_version_a_person_wrote_is_never_rewritten() {
    let text = "[typecheck]\nversion = \"7.0.2\"\n";
    assert_eq!(with_version(text, "7.1.0", None), None);
    let other = "[server]\nversion = \"9\"\n";
    assert!(with_version(other, "7.0.2", None).is_some());
  }

  #[test]
  fn the_row_counts_what_the_checker_found() {
    let clean = Checked { version: "7.0.2".to_owned(), source: "cache".to_owned(), sha512: None, pinned: true, diagnostics: Vec::new() };
    assert_eq!(clean.row(), "tsc 7.0.2 from cache, clean");
    let error = Diagnostic { file: Some("routes/page.tsx".to_owned()), line: 1, column: 15, code: "TS2305".to_owned(), severity: "error".to_owned(), message: "no".to_owned() };
    let warning = Diagnostic { severity: "warning".to_owned(), ..error.clone() };
    let found = Checked { diagnostics: vec![error.clone(), warning], ..clean.clone() };
    assert_eq!(found.errors(), 1);
    assert_eq!(found.row(), "tsc 7.0.2 from cache, 1 error, 1 warning");
    assert_eq!(error.to_string(), "routes/page.tsx(1,15): error TS2305: no");
  }
}
