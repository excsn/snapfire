//! The `#[service]` contract of an application with a Cargo project, taken
//! from its built binary. `#[service]` adds each contract to a table in the
//! binary and the binary writes that table as JSON when started with
//! `FSR_CONTRACT_OUT` set, before `main` runs. The answer is kept in
//! `generated/contracts/rust.linked` with the sources the binary was built
//! from, so a build that finds none of them newer reads it without building.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use snapfire_fsr_service::Contract;

use crate::{BuildError, CONTRACTS_DIR};

/// Where the answer is kept, under the application. Not a `.json`, so the
/// build's sweep of `generated/contracts` leaves it.
pub const LINKED_FILE: &str = "rust.linked";

/// How long a binary has to answer before it is taken for one that does not.
const ANSWER_WITHIN: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Linked {
  /// Every source cargo says the binary was built from.
  pub sources: Vec<PathBuf>,
  pub contract: Contract,
}

/// The Cargo project around `app`: its parent, when that holds a `Cargo.toml`.
/// A relative `app` is taken against the working directory, so `app` alone has
/// the working directory as its parent.
pub fn project_of(app: &Path) -> Option<PathBuf> {
  let app = std::path::absolute(app).ok()?;
  app.parent().filter(|project| project.join("Cargo.toml").is_file()).map(Path::to_path_buf)
}

fn kept(app: &Path) -> PathBuf {
  app.join(CONTRACTS_DIR).join(LINKED_FILE)
}

/// The kept answer when nothing it was taken over has changed since: no
/// source cargo listed, no `.rs` file under the project's `src/` and not its
/// `Cargo.toml` is newer than it.
pub fn fresh(app: &Path, project: &Path) -> Option<Linked> {
  let path = kept(app);
  let taken = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
  let linked: Linked = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
  let mut sources = linked.sources.clone();
  sources.push(project.join("Cargo.toml"));
  rust_files(&project.join("src"), &mut sources);
  let unchanged = sources.iter().all(|source| modified(source).is_some_and(|at| at <= taken));
  unchanged.then_some(linked)
}

fn modified(path: &Path) -> Option<SystemTime> {
  std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
  let Ok(entries) = std::fs::read_dir(dir) else { return };
  for path in entries.filter_map(Result::ok).map(|e| e.path()) {
    if path.is_dir() {
      rust_files(&path, out);
    } else if path.extension().is_some_and(|x| x == "rs") {
      out.push(path);
    }
  }
}

/// Starts `executable` asking for its contract, keeps the answer beside the
/// app and returns it.
pub fn ask(app: &Path, project: &Path, executable: &Path) -> Result<Linked, BuildError> {
  let dir = app.join(CONTRACTS_DIR);
  std::fs::create_dir_all(&dir).map_err(|e| BuildError::Io(dir.clone(), e))?;
  let out = dir.join(".rust.answer");
  let _ = std::fs::remove_file(&out);
  let named = executable.display();
  let mut child = Command::new(executable)
    .env(snapfire_fsr_service::CONTRACT_OUT, &out)
    .current_dir(project)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::piped())
    .spawn()
    .map_err(|e| BuildError::Linked(format!("{named}: {e}")))?;
  let started = Instant::now();
  let status = loop {
    if let Some(status) = child.try_wait().map_err(|e| BuildError::Linked(format!("{named}: {e}")))? {
      break status;
    }
    if started.elapsed() > ANSWER_WITHIN {
      let _ = child.kill();
      let _ = child.wait();
      return Err(BuildError::Linked(format!("{named} did not answer with its contract within {}s; a binary answers when it links snapfire_fsr_service with a `#[service]` in it", ANSWER_WITHIN.as_secs())));
    }
    std::thread::sleep(Duration::from_millis(5));
  };
  let mut why = String::new();
  if let Some(mut stderr) = child.stderr.take() {
    let _ = std::io::Read::read_to_string(&mut stderr, &mut why);
  }
  if !status.success() {
    return Err(BuildError::Linked(format!("{named} exited with {status} when asked for its contract: {}", why.trim())));
  }
  let text = std::fs::read_to_string(&out).map_err(|_| BuildError::Linked(format!("{named} exited without writing its contract; a binary answers when it links snapfire_fsr_service with a `#[service]` in it")))?;
  let _ = std::fs::remove_file(&out);
  let contract: Contract = serde_json::from_str(&text).map_err(|e| BuildError::Linked(format!("{named} answered with a contract that does not read: {e}")))?;
  let linked = Linked { sources: dep_info(executable), contract };
  let path = kept(app);
  let json = serde_json::to_string_pretty(&linked).map_err(|e| BuildError::Linked(e.to_string()))?;
  std::fs::write(&path, json).map_err(|e| BuildError::Io(path, e))?;
  Ok(linked)
}

/// The sources cargo's dep-info beside `executable` lists, the binary's own
/// and every path dependency's. A registry crate's never change.
fn dep_info(executable: &Path) -> Vec<PathBuf> {
  let Ok(text) = std::fs::read_to_string(executable.with_extension("d")) else { return Vec::new() };
  let Some((_, deps)) = text.lines().next().and_then(|line| line.split_once(": ")) else { return Vec::new() };
  let mut out = Vec::new();
  let mut current = String::new();
  let mut chars = deps.chars().peekable();
  while let Some(c) = chars.next() {
    match c {
      '\\' if chars.peek() == Some(&' ') => current.push(chars.next().expect("peeked")),
      ' ' => {
        if !current.is_empty() {
          out.push(PathBuf::from(std::mem::take(&mut current)));
        }
      }
      c => current.push(c),
    }
  }
  if !current.is_empty() {
    out.push(PathBuf::from(current));
  }
  out.retain(|path| !path.components().any(|c| c.as_os_str() == "registry"));
  out
}

/// The binary cargo built that answers for the project: the only one, or
/// the one named for the package when it built several.
pub fn executable_of(project: &Path, built: &[PathBuf]) -> Result<PathBuf, BuildError> {
  match built {
    [one] => Ok(one.clone()),
    [] => Err(BuildError::Linked(format!("{} built no binary to ask for its `#[service]` contract", project.display()))),
    many => {
      let package = package_name(project);
      many
        .iter()
        .find(|path| package.as_deref().is_some_and(|name| path.file_stem().is_some_and(|stem| stem.to_string_lossy().replace('-', "_") == name.replace('-', "_"))))
        .cloned()
        .ok_or_else(|| BuildError::Linked(format!("{} built {} binaries and none is named for the package, so none is asked for the `#[service]` contract", project.display(), many.len())))
    }
  }
}

fn package_name(project: &Path) -> Option<String> {
  let text = std::fs::read_to_string(project.join("Cargo.toml")).ok()?;
  let manifest: toml::Value = toml::from_str(&text).ok()?;
  manifest.get("package")?.get("name")?.as_str().map(str::to_owned)
}

/// What a build without a fresh answer says: the kept contract is older than
/// the Rust it was taken from.
pub fn stale(app: &Path) -> BuildError {
  BuildError::Linked(format!(
    "{} is missing or older than the Rust sources it was taken over; `fsr build` builds the crate and asks the binary again",
    kept(app).display()
  ))
}
