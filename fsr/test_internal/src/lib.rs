//! What FSR's own tests share. A dev-dependency inside this workspace, never published.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const ROOT_PREFIX: &str = "fsr-test-root-";

/// Where a root is made before its owner holds it, so no sweep sees it unheld under its root name.
const STAGING_PREFIX: &str = "fsr-test-staging-";

/// The file in a root its owner holds an exclusive `flock` on for as long as it runs. The kernel lets it go when the process ends, however it ends.
const OWNER_LOCK: &str = ".owner.lock";

/// How old a staging directory is before a sweep takes it for one whose maker died before renaming it.
const STAGING_AGE: Duration = Duration::from_secs(3600);

/// This process's own directory under the system's temporary one, removed when the process exits. A test's directories go under it, so what a test leaves does not outlive the run. A root whose process was killed before it could remove its own goes the next time any test process starts.
pub fn scratch_root() -> PathBuf {
  static ROOT: OnceLock<PathBuf> = OnceLock::new();
  extern "C" fn remove_root() {
    if let Some(root) = ROOT.get() {
      let _ = std::fs::remove_dir_all(root);
    }
  }
  static OWNER: OnceLock<std::fs::File> = OnceLock::new();
  ROOT
    .get_or_init(|| {
      let system = std::env::temp_dir();
      // Miri cannot signal a process or register an exit hook.
      if !cfg!(miri) {
        sweep_roots_of_dead_processes(&system);
      }
      let started = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default();
      let name = format!("{}-{started}", std::process::id());
      let staging = system.join(format!("{STAGING_PREFIX}{name}"));
      let root = system.join(format!("{ROOT_PREFIX}{name}"));
      std::fs::create_dir_all(&staging).unwrap_or_else(|e| panic!("creating {}: {e}", staging.display()));
      if !cfg!(miri) {
        let lock = std::fs::File::create(staging.join(OWNER_LOCK)).unwrap_or_else(|e| panic!("creating the owner lock in {}: {e}", staging.display()));
        own(&lock);
        let _ = OWNER.set(lock);
      }
      std::fs::rename(&staging, &root).unwrap_or_else(|e| panic!("naming {} {}: {e}", staging.display(), root.display()));
      // SAFETY: registers a function with C linkage that takes nothing, once.
      if !cfg!(miri) {
        unsafe {
          libc::atexit(remove_root);
        }
      }
      root
    })
    .clone()
}

/// Removes the roots no process holds. A root with an owner lock goes when the lock can be taken, whatever pid its name carries, since a pid can be handed to a new process. A root without one, from a build before the lock, goes when no process has the pid its name carries. A staging directory goes once it is an hour old and unheld.
fn sweep_roots_of_dead_processes(system: &Path) {
  let Ok(entries) = std::fs::read_dir(system) else { return };
  for entry in entries.flatten() {
    let name = entry.file_name();
    let Some(name) = name.to_str() else { continue };
    let path = entry.path();
    if let Some(rest) = name.strip_prefix(ROOT_PREFIX) {
      let unheld = match std::fs::File::open(path.join(OWNER_LOCK)) {
        Ok(lock) => try_lock(&lock),
        Err(_) => rest.parse::<i32>().is_ok_and(pid_gone),
      };
      if unheld {
        let _ = std::fs::remove_dir_all(&path);
      }
    } else if name.starts_with(STAGING_PREFIX) {
      let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age > STAGING_AGE);
      // A young one is a process on its way to a root, whose lock is not tried: trying it takes it for a moment.
      if old && std::fs::File::open(path.join(OWNER_LOCK)).map(|lock| try_lock(&lock)).unwrap_or(true) {
        let _ = std::fs::remove_dir_all(&path);
      }
    }
  }
}

/// Takes the lock that says this process owns its root, waiting for it. The sweep of another process may be trying the same lock at that moment, to see whether the directory has an owner, and lets go at once.
fn own(lock: &std::fs::File) {
  use std::os::fd::AsRawFd;
  // SAFETY: `flock` on a descriptor this function borrows for the call.
  let taken = unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) == 0 };
  assert!(taken, "taking the owner lock: {}", std::io::Error::last_os_error());
}

/// Whether no process has `pid`.
fn pid_gone(pid: i32) -> bool {
  // SAFETY: signal 0 only asks whether the process exists.
  let answered = unsafe { libc::kill(pid, 0) };
  answered == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

/// Takes an exclusive lock on `file` without waiting. False when another open file holds one.
fn try_lock(file: &std::fs::File) -> bool {
  use std::os::fd::AsRawFd;
  // SAFETY: `flock` on a descriptor this function borrows for the call.
  unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 }
}

/// A directory of its own under [`scratch_root`], removed when dropped. Two tests, two processes or two runs never share one.
#[derive(Debug)]
pub struct Scratch {
  path: PathBuf,
}

impl Scratch {
  /// An empty directory whose name starts `fsr-<tag>-`.
  pub fn new(tag: &str) -> Self {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = scratch_root().join(format!("fsr-{tag}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap_or_else(|e| panic!("creating {}: {e}", path.display()));
    Self { path }
  }

  pub fn path(&self) -> &Path {
    &self.path
  }

  pub fn join(&self, relative: impl AsRef<Path>) -> PathBuf {
    self.path.join(relative)
  }

  /// Writes `text` at `relative`, making the directories above it.
  pub fn write(&self, relative: impl AsRef<Path>, text: &str) -> PathBuf {
    let file = self.path.join(relative);
    if let Some(parent) = file.parent() {
      std::fs::create_dir_all(parent).unwrap_or_else(|e| panic!("creating {}: {e}", parent.display()));
    }
    std::fs::write(&file, text).unwrap_or_else(|e| panic!("writing {}: {e}", file.display()));
    file
  }
}

impl Drop for Scratch {
  fn drop(&mut self) {
    let _ = std::fs::remove_dir_all(&self.path);
  }
}

/// A request a test needs answered before it can run.
#[derive(Debug, Clone, Copy)]
pub enum Probe<'a> {
  Get(&'a str),
  /// For a document too large to fetch only to learn that it is there.
  Head(&'a str),
}

/// Whether every probe answers with a success within ten seconds. When one does not, `SKIPPED <test>: <url> ...` goes to stderr, which nextest shows for the targets `fsr/.config/nextest.toml` names and `cargo test` shows always.
pub fn answers(test: &str, probes: &[Probe<'_>]) -> bool {
  let client = match fibre_http::SyncClient::builder().timeout(Duration::from_secs(10)).build_sync() {
    Ok(client) => client,
    Err(e) => return skipped(test, &format!("no HTTP client ({e})")),
  };
  for probe in probes {
    let (url, sent) = match probe {
      Probe::Get(url) => (*url, client.get(*url).send()),
      Probe::Head(url) => (*url, client.head(*url).send()),
    };
    match sent {
      Ok(response) if response.status().is_success() => {}
      Ok(response) => return skipped(test, &format!("{url} answered HTTP {}", response.status())),
      Err(e) => return skipped(test, &format!("{url} did not answer ({e})")),
    }
  }
  true
}

/// Writes the skip line past libtest's capture and answers `false`.
pub fn skipped(test: &str, why: &str) -> bool {
  let _ = writeln!(std::io::stderr(), "SKIPPED {test}: {why}");
  false
}

/// The snapfire repository root, two levels above this crate.
pub fn snapfire_root() -> PathBuf {
  Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The checker a test runs: `$SNAPFIRETC`, else the snapfire root's debug build, else `snapfiretc` on `PATH`. With none
/// of them there it is the root's build, so a test's message names what to build.
pub fn snapfiretc() -> PathBuf {
  checker_from(std::env::var_os("SNAPFIRETC"), snapfire_root().join("target/debug/snapfiretc"), std::env::var_os("PATH"))
}

fn checker_from(named: Option<std::ffi::OsString>, built: PathBuf, path: Option<std::ffi::OsString>) -> PathBuf {
  if let Some(named) = named.filter(|v| !v.is_empty()) {
    return PathBuf::from(named);
  }
  if built.is_file() {
    return built;
  }
  path.iter().flat_map(std::env::split_paths).map(|dir| dir.join("snapfiretc")).find(|candidate| candidate.is_file()).unwrap_or(built)
}

/// The compiler and its plugins, each with the crate that installs it and the directories the snapfire root builds it from, relative to the root.
const BUILD_TOOLS: &[(&str, &str, &[&str])] = &[
  ("snapfirec", "snapfire_compiler", &["compiler/src", "compiler/wire/src", "media/src", "tailwind/src"]),
  ("snapfirec-vue", "snapfire_vue", &["compiler/vue/src", "compiler/vue/vendor", "compiler/wire/src"]),
  ("snapfirec-svelte", "snapfire_svelte", &["compiler/svelte/src", "compiler/svelte/vendor", "compiler/wire/src"]),
];

/// The variable that asks for the snapfire root's own builds of the compiler and its plugins when it is `1`.
pub const TREE_TOOLS: &str = "FSR_TREE_TOOLS";

/// Checks that this process has a compiler and plugins to build with. A test builds with the installed ones on `PATH`, as an application does. With `FSR_TREE_TOOLS=1` it builds with the snapfire root's own debug builds: `SNAPFIREC` names its `snapfirec` and that directory goes first on `PATH`, where a plugin is found by name. Ask for them when the compiler or a plugin is what changed, since an installed one older than a feature skips it with no message.
///
/// Panics naming the tool and how to get one when an installed tool is missing or a root's build is missing or older than a file it is built from.
pub fn use_build_tools() {
  let asked = std::env::var_os(TREE_TOOLS).is_some_and(|v| v == "1");
  let dir = match tools_from(asked, &snapfire_root(), std::env::var_os("PATH").as_deref()) {
    Ok(Some(dir)) => dir,
    Ok(None) => return,
    Err(why) => panic!("{why}"),
  };
  let mut path = vec![dir.clone()];
  path.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths));
  // SAFETY: nextest runs each test in its own process and a test calls this before it starts a thread.
  unsafe {
    std::env::set_var("PATH", std::env::join_paths(path).expect("a path list"));
    std::env::set_var("SNAPFIREC", dir.join("snapfirec"));
  }
}

/// The directory of the root's builds when `tree` asks for them, each there and newer than its sources. Nothing when the installed tools are used, each of which has to be in a directory of `path`. The reason when a tool is missing or stale.
fn tools_from(tree: bool, root: &Path, path: Option<&std::ffi::OsStr>) -> Result<Option<PathBuf>, String> {
  if !tree {
    for (tool, installs, _) in BUILD_TOOLS {
      if !path.into_iter().flat_map(std::env::split_paths).any(|dir| dir.join(tool).is_file()) {
        return Err(format!("{tool} is not installed; run `cargo install {installs}` or set {TREE_TOOLS}=1 to build with the snapfire root's own"));
      }
    }
    return Ok(None);
  }
  let dir = root.join("target/debug");
  for (tool, _, sources) in BUILD_TOOLS {
    let sources: Vec<PathBuf> = sources.iter().map(|source| root.join(source)).collect();
    fresh(&dir.join(tool), &sources).map_err(|why| format!("{why}; run `cargo build -p snapfire_compiler -p snapfire_vue -p snapfire_svelte` in {}", root.display()))?;
  }
  Ok(Some(dir))
}

/// Whether `tool` is there and no file under `sources` is newer than it; the reason when it is not.
fn fresh(tool: &Path, sources: &[PathBuf]) -> Result<(), String> {
  let built = std::fs::metadata(tool).and_then(|m| m.modified()).map_err(|_| format!("{} is not built", tool.display()))?;
  let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
  let mut pending: Vec<PathBuf> = sources.to_vec();
  while let Some(path) = pending.pop() {
    let Ok(meta) = std::fs::metadata(&path) else { continue };
    if meta.is_dir() {
      pending.extend(std::fs::read_dir(&path).into_iter().flatten().flatten().map(|entry| entry.path()));
    } else if let Ok(modified) = meta.modified() {
      if newest.as_ref().is_none_or(|(at, _)| modified > *at) {
        newest = Some((modified, path));
      }
    }
  }
  match newest {
    Some((modified, source)) if modified > built => Err(format!("{} is older than {}", tool.display(), source.display())),
    _ => Ok(()),
  }
}

/// A response's body as text.
pub async fn body_of<B>(response: http::Response<B>) -> String
where
  B: http_body::Body,
  B::Error: std::fmt::Debug,
{
  use http_body_util::BodyExt;
  let bytes = response.into_body().collect().await.expect("the body reads").to_bytes();
  String::from_utf8(bytes.to_vec()).expect("the body is UTF-8")
}

#[cfg(test)]
mod tests {
  use super::*;

  /// DEFECTS 1.334.
  #[test]
  fn a_process_takes_its_own_lock_though_another_process_s_sweep_is_trying_it() {
    let dir = scratch_root().join(format!("own-lock-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(OWNER_LOCK);
    let owner = std::fs::File::create(&path).unwrap();
    let sweeper = std::fs::File::open(&path).unwrap();
    assert!(try_lock(&sweeper), "the sweep of another process tries the lock of every staging directory it sees");
    let released = std::thread::spawn(move || {
      std::thread::sleep(Duration::from_millis(50));
      drop(sweeper);
    });
    own(&owner);
    released.join().unwrap();
    assert!(!try_lock(&std::fs::File::open(&path).unwrap()), "the owner holds it now");
    std::fs::remove_dir_all(&dir).unwrap();
  }

  #[test]
  fn the_checker_is_the_named_one_then_the_roots_build_then_the_one_on_path() {
    let dir = scratch_root().join(format!("fsr-checker-{}", std::process::id()));
    let (built, installed) = (dir.join("target/debug/snapfiretc"), dir.join("bin/snapfiretc"));
    std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
    std::fs::write(&installed, "").unwrap();
    let path = Some(std::env::join_paths([dir.join("empty"), dir.join("bin")]).unwrap());
    assert_eq!(checker_from(Some("/named/snapfiretc".into()), built.clone(), path.clone()), PathBuf::from("/named/snapfiretc"));
    assert_eq!(checker_from(None, built.clone(), path.clone()), installed, "no build at the root");
    assert_eq!(checker_from(None, built.clone(), None), built, "nothing installed names the root's build");
    std::fs::create_dir_all(built.parent().unwrap()).unwrap();
    std::fs::write(&built, "").unwrap();
    assert_eq!(checker_from(None, built.clone(), path), built, "the root's build wins over the installed one");
    std::fs::remove_dir_all(&dir).unwrap();
  }

  /// A pid no process holds: a child's, once it has exited and been reaped.
  fn a_gone_pid() -> u32 {
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    pid
  }

  /// DEFECTS 1.312 and 1.313.
  #[test]
  fn a_root_its_owner_holds_is_never_swept_even_when_no_process_has_the_pid_in_its_name() {
    let system = scratch_root().join("sweep-held");
    let _ = std::fs::remove_dir_all(&system);
    std::fs::create_dir_all(&system).unwrap();
    let root = system.join(format!("{ROOT_PREFIX}{}", a_gone_pid()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("held.txt"), "a test is using this").unwrap();
    let lock = std::fs::File::create(root.join(".owner.lock")).unwrap();
    use std::os::fd::AsRawFd;
    // SAFETY: an exclusive lock on a file this test opened.
    assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);
    sweep_roots_of_dead_processes(&system);
    assert!(root.join("held.txt").is_file(), "the sweep removed a root its owner still holds");
    drop(lock);
    sweep_roots_of_dead_processes(&system);
    assert!(!root.exists(), "a root no one holds goes");
    std::fs::remove_dir_all(&system).unwrap();
  }

  fn at(path: &Path, seconds: u64) {
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(seconds)).unwrap();
  }

  /// A tool and one source directory under a scratch directory, the tool built at `built` and the source last saved at `saved`.
  fn tool_and_source(tag: &str, built: Option<u64>, saved: u64) -> (PathBuf, PathBuf, PathBuf) {
    let dir = scratch_root().join(format!("tree-tools-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src/inner")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), "").unwrap();
    at(&dir.join("src/lib.rs"), 1_000);
    std::fs::write(dir.join("src/inner/deep.rs"), "").unwrap();
    at(&dir.join("src/inner/deep.rs"), saved);
    let tool = dir.join("tool");
    if let Some(built) = built {
      std::fs::write(&tool, "").unwrap();
      at(&tool, built);
    }
    (dir.clone(), tool, dir.join("src"))
  }

  /// A snapfire root with nothing built and a `bin` directory holding `installed`, as the `PATH` that reaches it.
  fn root_and_path(tag: &str, installed: &[&str]) -> (PathBuf, std::ffi::OsString) {
    let root = scratch_root().join(format!("build-tools-{tag}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("bin")).unwrap();
    for tool in installed {
      std::fs::write(root.join("bin").join(tool), "").unwrap();
    }
    let path = std::env::join_paths([root.join("empty"), root.join("bin")]).unwrap();
    (root, path)
  }

  #[test]
  fn the_installed_tools_are_used_unless_the_tree_s_are_asked_for() {
    let (root, path) = root_and_path("installed", &["snapfirec", "snapfirec-vue", "snapfirec-svelte"]);
    assert_eq!(tools_from(false, &root, Some(&path)), Ok(None), "nothing is built at the root and nothing has to be");
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn an_installed_tool_that_is_missing_is_named_with_how_to_get_one() {
    let (root, path) = root_and_path("missing", &["snapfirec", "snapfirec-vue"]);
    let why = tools_from(false, &root, Some(&path)).unwrap_err();
    assert!(why.starts_with("snapfirec-svelte is not installed"), "{why}");
    assert!(why.contains("cargo install snapfire_svelte") && why.contains("FSR_TREE_TOOLS=1"), "{why}");
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn the_tree_s_tools_asked_for_are_the_root_s_builds_which_have_to_be_there() {
    let (root, path) = root_and_path("asked", &["snapfirec", "snapfirec-vue", "snapfirec-svelte"]);
    let why = tools_from(true, &root, Some(&path)).unwrap_err();
    assert!(why.contains("target/debug/snapfirec is not built") && why.contains("cargo build -p snapfire_compiler -p snapfire_vue -p snapfire_svelte"), "{why}");
    std::fs::create_dir_all(root.join("target/debug")).unwrap();
    for tool in ["snapfirec", "snapfirec-vue", "snapfirec-svelte"] {
      std::fs::write(root.join("target/debug").join(tool), "").unwrap();
    }
    assert_eq!(tools_from(true, &root, Some(&path)), Ok(Some(root.join("target/debug"))));
    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn a_tool_newer_than_every_file_it_is_built_from_is_taken() {
    let (dir, tool, source) = tool_and_source("fresh", Some(3_000), 2_000);
    assert_eq!(fresh(&tool, &[source]), Ok(()));
    std::fs::remove_dir_all(dir).unwrap();
  }

  #[test]
  fn a_tool_older_than_a_file_it_is_built_from_is_refused_naming_the_file() {
    let (dir, tool, source) = tool_and_source("stale", Some(1_500), 2_000);
    let why = fresh(&tool, &[source]).unwrap_err();
    assert!(why.contains("is older than") && why.ends_with("src/inner/deep.rs"), "{why}");
    std::fs::remove_dir_all(dir).unwrap();
  }

  #[test]
  fn a_tool_that_is_not_built_is_refused() {
    let (dir, tool, source) = tool_and_source("missing", None, 2_000);
    let why = fresh(&tool, &[source]).unwrap_err();
    assert!(why.ends_with("tool is not built"), "{why}");
    std::fs::remove_dir_all(dir).unwrap();
  }
}

/// The lists the documents under `fsr` carry between `<!-- fsr:<name> -->` and `<!-- /fsr:<name> -->` that differ from `carried`, each named as `document: name`. Each entry of `carried` is a document, a name and the list a table writes. `FSR_WRITE_REFERENCE=1` rewrites a stale list and names none.
pub fn stale_lists(fsr: &Path, carried: &[(&str, &str, String)]) -> Vec<String> {
  let write = std::env::var_os("FSR_WRITE_REFERENCE").is_some_and(|v| v == "1");
  let mut stale = Vec::new();
  for (document, name, list) in carried {
    let path = fsr.join(document);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (open, close) = (format!("<!-- fsr:{name} -->"), format!("<!-- /fsr:{name} -->"));
    let start = text.find(&open).unwrap_or_else(|| panic!("{document} has no {open}")) + open.len();
    let end = start + text[start..].find(&close).unwrap_or_else(|| panic!("{document} has no {close}"));
    if text[start..end] == **list {
      continue;
    }
    if write {
      std::fs::write(&path, format!("{}{list}{}", &text[..start], &text[end..])).unwrap();
    } else {
      stale.push(format!("{document}: {name}"));
    }
  }
  stale
}
