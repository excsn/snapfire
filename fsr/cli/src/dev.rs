//! `fsr dev`: generate, bundle and run, then redo whichever of those a change
//! calls for. A change under an application regenerates and rebundles it;
//! when the generated files differ the running server reloads its tables in
//! place and restarts only when it cannot, since the bundle's output names
//! are stable and the host reads it from disk. A change to the project around
//! the applications rebuilds and restarts. A failed step keeps the running
//! server, so a typo never takes the page down.
//!
//! The loop builds every application the shell mounts from a working tree as
//! well as the shell and the project's build script is told so through
//! [`OWNS_BUILD`], since a script that built them too would build each one
//! twice per change and write over what the loop wrote.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use fibre::{RecvErrorTimeout, TryRecvError};
use fibre::mpsc::{UnboundedSyncReceiver, UnboundedSyncSender, unbounded};
use std::time::Duration;

use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;
use snapfire_fsr_host::config::Config;

use crate::typecheck::{self, Checked, Typecheck};
use crate::layout::Layout;
use crate::{BuildError, Built, Options, write};
use snapfire_compiler_wire::driven::{self as protocol, FAILED, MAPPED, PLUGIN, REBUILT, REFERENCES};

use crate::plugins::Plugins;

/// Editors save in bursts; batching until this much quiet has passed turns one save into one rebuild.
const SETTLE: Duration = Duration::from_millis(120);
const POLL: Duration = Duration::from_secs(1);

/// The config the held compiler reads, written by each build.
const BUILD_CONFIG: &str = "tsconfig.build.json";

/// Written by the build or the bundle, never a reason to run either.
const IGNORED: &[&str] = &["generated", "dist", "types", "tsconfig.json", BUILD_CONFIG, crate::typecheck::BROWSER_CONFIG];

/// Set in the environment of every cargo command `fsr dev` runs. A build script that calls
/// [`emit`] skips it while this is set: the loop has already built every application and a
/// script building them again would write over that and cost a second bundle per change.
pub const OWNS_BUILD: &str = "FSR_DEV_OWNS_BUILD";

/// The variable a host reads its session key from.
const SESSION_KEY_VAR: &str = "C5_SESSION__KEY";

/// The session key the dev loop gives a shell it serves that has none, made once per run so a restart keeps the browser signed in.
fn dev_session_key() -> &'static str {
  static KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
  KEY.get_or_init(snapfire_fsr_session::random_token)
}

/// Whether the build this process runs under is driven by `fsr dev`.
pub fn owns_build() -> bool {
  std::env::var_os(OWNS_BUILD).is_some_and(|v| !v.is_empty())
}

/// Builds in a row that one path started and a writer then rewrote before the loop stops
/// rebuilding on it. A writer is a `[build]` program, the project's crate or the server it
/// restarts; the build's own outputs land in [`IGNORED`] directories.
const LOOP_LIMIT: u32 = 3;

#[non_exhaustive]
pub struct DevOptions {
  pub build: Options,
  /// URL prefix the bundle is served under; the host infers its static root from it.
  pub public_path: String,
  /// The compiler to bundle with; beside this binary or on PATH when absent.
  pub snapfirec: Option<PathBuf>,
  /// Which TypeScript checks the application and whether it is checked at all.
  pub typecheck: Typecheck,
  /// A shell to serve the application under when it is a site: its project
  /// directory, an unpacked artifact or an archive. Absent, the shell `[site]
  /// shell` points into is used when it has a configuration.
  pub under: Option<PathBuf>,
  /// Serves a site by itself even when a shell is found for it.
  pub alone: bool,
  /// Prints the report's rows for what lowered as well, `--verbose`.
  pub verbose: bool,
  /// Opens the shell in a native window, `--desktop`.
  #[cfg(feature = "desktop")]
  pub desktop: bool,
  /// Runs the root page in this terminal, `--terminal`.
  #[cfg(feature = "terminal")]
  pub terminal: bool,
  /// The command line after `--`, the terminal page's loader params.
  #[cfg(feature = "terminal")]
  pub args: Vec<String>,
}

impl Default for DevOptions {
  fn default() -> Self {
    Self { build: Options::default(), public_path: crate::BUNDLE_BASE.to_owned(), snapfirec: None, typecheck: Typecheck { enabled: true, ..Typecheck::default() }, under: None, alone: false, verbose: false, #[cfg(feature = "desktop")] desktop: false, #[cfg(feature = "terminal")] terminal: false, #[cfg(feature = "terminal")] args: Vec::new() }
  }
}

impl DevOptions {
  /// The defaults for `app`, its `[site]` read from the configuration beside
  /// it: a site's bundle is served under its prefix.
  pub fn beside(app: &Path) -> Self {
    let build = Options::beside(app);
    let public_path = crate::bundle_base(build.site.as_ref());
    Self { build, public_path, snapfirec: None, typecheck: Typecheck::beside(app), under: None, alone: false, verbose: false, #[cfg(feature = "desktop")] desktop: false, #[cfg(feature = "terminal")] terminal: false, #[cfg(feature = "terminal")] args: Vec::new() }
  }
}

/// The compiler: as given, else `$SNAPFIREC`, else beside this binary, else on `PATH`.
pub(crate) fn find_snapfirec(explicit: Option<&Path>) -> PathBuf {
  match explicit {
    Some(path) => path.to_path_buf(),
    None if std::env::var_os("SNAPFIREC").is_some_and(|v| !v.is_empty()) => PathBuf::from(std::env::var_os("SNAPFIREC").unwrap()),
    None => {
      let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("snapfirec")));
      beside.filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("snapfirec"))
    }
  }
}

/// Where the loop writes the import map the page is served with, under the application.
const SERVED_IMPORT_MAP: &str = ".fsr/importmap.json";

/// One application the loop builds: the shell or a site mounted into it from a working tree.
struct App {
  dir: PathBuf,
  layout: Layout,
  snapfirec: PathBuf,
  options: DevOptions,
  /// Minified, with plugins compiling for production. [`emit`] sets it unless the configuration writes `server.dev = true`.
  production: bool,
  /// Served as it stands and never built or watched: a shell artifact a site runs under.
  served: bool,
}

impl App {
  fn open(dir: &Path, options: DevOptions) -> Result<Self, BuildError> {
    let dir = dir.canonicalize().map_err(|e| BuildError::Io(dir.to_path_buf(), e))?;
    let layout = Layout::of(&dir)?;
    let snapfirec = find_snapfirec(options.snapfirec.as_deref());
    Ok(Self { dir, layout, snapfirec, options, production: false, served: false })
  }

  /// A shell served from `root` as it stands, its app directory from its configuration.
  fn served(root: &Path) -> Result<Self, BuildError> {
    let config = Config::read(root).map_err(|e| BuildError::Dev(format!("{}: {e}", root.display())))?;
    let dir = config.app.canonicalize().map_err(|e| BuildError::Io(config.app.clone(), e))?;
    Ok(Self { dir, layout: Layout::default(), snapfirec: PathBuf::from("snapfirec"), options: DevOptions::default(), production: false, served: true })
  }

  /// Builds and writes, with `adopted` the asset paths earlier bundles reported, so the map the
  /// compiler reads already names them.
  fn generate(&self, adopted: &[String], plugins: &mut Plugins) -> Result<Built, BuildError> {
    let mut built = crate::build_with(&self.dir, &self.options.build, plugins)?;
    if !adopted.is_empty() {
      built.resolver.reconcile(adopted)?;
      built.refresh_assets();
    }
    write(&self.dir, &built)?;
    Ok(built)
  }

  /// The import map the compiler checks bare imports against: the application's own with every client module the host answers, at [`SERVED_IMPORT_MAP`]. The application's when it has none to read or serves its own client.
  fn served_import_map(&self) -> String {
    if !crate::host_serves_client(&self.dir) {
      return self.layout.importmap.clone();
    }
    let Ok(text) = std::fs::read_to_string(self.dir.join(&self.layout.importmap)) else { return self.layout.importmap.clone() };
    let path = self.dir.join(SERVED_IMPORT_MAP);
    let written = path.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::write(&path, snapfire_fsr_host::client::with_import_entries(&text)));
    match written {
      Ok(_) => SERVED_IMPORT_MAP.to_owned(),
      Err(_) => self.layout.importmap.clone(),
    }
  }

  /// The compiler invocation the driven child is built from.
  fn compiler(&self) -> Command {
    let mut command = Command::new(&self.snapfirec);
    let import_map = self.served_import_map();
    command.arg("--root").arg(&self.dir).args([
      "--config",
      BUILD_CONFIG,
      "--source-map",
      "--public-path",
      &self.options.public_path,
      "--import-map",
      &import_map,
      "--asset-map",
      crate::assets::MAP_FILE,
      "--locale-from",
      snapfire_fsr_lower::meaning::PAGE_LOCALE_MODULE,
      "--intl-replay",
      snapfire_fsr_lower::meaning::INTL_REPLAY_MODULE,
    ]);
    if self.production {
      command.args(["--minify", "compact"]);
    }
    if let Some(site) = &self.options.build.site {
      command.args(["--css-module-scope", &site.name]);
    }
    if self.dir.join(crate::tailwind::CLASSES_FILE).is_file() {
      command.args(["--tailwind-classes", crate::tailwind::CLASSES_FILE]);
    }
    if self.dir.join(crate::tailwind::SHELL_CLASSES_FILE).is_file() {
      command.args(["--defined-classes", crate::tailwind::SHELL_CLASSES_FILE]);
    }
    if let Some((vendor, base)) = self.vendor_tree() {
      command.arg("--tailwind-vendor").arg(vendor).args(["--tailwind-vendor-base", &base]);
    }
    // A missing compiler is refused by the build before this compiler runs.
    for (ext, path) in crate::plugin_compilers(&self.dir, &self.layout).unwrap_or_default() {
      command.arg("--plugin-compiler").arg(format!("{ext}={}", path.display()));
    }
    command
  }

  /// The vendor tree the import map names and its URL prefix: the app's own, else for a site
  /// the shell's, which the site's import map points at.
  fn vendor_tree(&self) -> Option<(PathBuf, String)> {
    if self.dir.join(&self.layout.vendor).is_dir() {
      return Some((PathBuf::from(&self.layout.vendor), self.layout.base.clone()));
    }
    let shell = crate::site_beside(&self.dir)?.shell?;
    let vendor = shell.parent()?.parent()?.join("vendor");
    vendor.is_dir().then(|| (vendor, crate::VENDOR_BASE.to_owned()))
  }

  /// One bundle of everything, through a driven child that is dropped once it has answered.
  fn bundle(&self, built: &Built, plugins: &mut Plugins) -> Result<(), BuildError> {
    let mut reconcile = reconciler(&self.dir, built, None);
    Driven::start(self, &mut reconcile, plugins)?;
    Ok(())
  }

  /// Tells the running server a bundle changed under it, so open documents
  /// refresh. Best effort: a server that is not up yet or has `dev` off
  /// simply does not hear it.
  fn notify_changed(&self) {
    self.tell("/__fsr/changed", "");
  }

  /// Tells the running server the last build was refused, with what refused
  /// it, so open documents show it. Best effort, as `notify_changed` is.
  fn notify_failed(&self, message: &str) {
    self.tell("/__fsr/failed", message);
  }

  /// Tells the running server what the typechecker found, so open documents show it. An empty message clears it. `starting` waits up to [`REACH`] for a server just spawned.
  fn notify_types(&self, message: &str, starting: bool) {
    self.tell_with("/__fsr/types", message, starting);
  }

  /// What serves the port while a refused build has left no server to carry the refusal. `None` when the port cannot be read or bound.
  fn refusal_page(&self, message: &str) -> Option<RefusalPage> {
    let root = crate::serve::project_root(&self.dir);
    let listen = Config::read(&root).ok()?.server.listen;
    match RefusalPage::start(&listen, message) {
      Ok(page) => {
        println!("dev: showing the refusal on {listen}");
        Some(page)
      }
      Err(e) => {
        eprintln!("dev: could not show the refusal on {listen}: {e}");
        None
      }
    }
  }

  fn tell(&self, path: &str, body: &str) {
    self.tell_with(path, body, false);
  }

  fn tell_with(&self, path: &str, body: &str, starting: bool) {
    let root = crate::serve::project_root(&self.dir);
    let Ok(config) = Config::read(&root) else { return };
    let listen = config.server.listen;
    let connected = if starting { connect(&listen) } else { std::net::TcpStream::connect(&listen) };
    let Ok(mut stream) = connected else { return };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let _ = stream.set_read_timeout(Some(if starting { REACH } else { Duration::from_secs(1) }));
    let head = format!("POST {path} HTTP/1.1\r\nHost: {listen}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = std::io::Write::write_all(&mut stream, head.as_bytes());
    let _ = std::io::Write::write_all(&mut stream, body.as_bytes());
    // A server drops a request whose client went away before it was
    // answered, so the answer is waited for.
    let _ = std::io::Read::read_to_end(&mut stream, &mut Vec::new());
  }

  /// Asks the running server to rebuild its tables from disk. `Err` when it
  /// is not up, has `dev` off, has no reloader or refused and the caller
  /// restarts it instead. A server still coming up is given [`REACH`] to
  /// start listening.
  fn reload(&self) -> Result<String, String> {
    let root = crate::serve::project_root(&self.dir);
    let config = Config::read(&root).map_err(|e| e.to_string())?;
    let listen = config.server.listen;
    let mut stream = connect(&listen).map_err(|e| e.to_string())?;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    std::io::Write::write_all(&mut stream, format!("POST /__fsr/reload HTTP/1.1\r\nHost: {listen}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut response = String::new();
    std::io::Read::read_to_string(&mut stream, &mut response).map_err(|e| e.to_string())?;
    let (head, body) = response.split_once("\r\n\r\n").unwrap_or((response.as_str(), ""));
    let status = head.split_whitespace().nth(1).unwrap_or("");
    if status == "200" {
      Ok(body.to_owned())
    } else {
      Err(body.trim().to_owned())
    }
  }

  /// The bundle and the typecheck, which read none of each other's output
  /// and so run at once. A checker that is not installed is not an error;
  /// its absence is reported by the caller.
  fn compile(&self, built: &Built, plugins: &mut Plugins) -> Result<Option<Checked>, BuildError> {
    self.compile_with(|| self.bundle(built, plugins))
  }

  fn compile_with(&self, bundle: impl FnOnce() -> Result<(), BuildError>) -> Result<Option<Checked>, BuildError> {
    let checker = typecheck::spawn(&self.dir, &self.options.typecheck)?;
    let bundled = bundle();
    let checked = typecheck::finish(checker);
    bundled?;
    checked
  }
}

/// How long a reload waits for a server that was just started to listen.
const REACH: Duration = Duration::from_secs(10);

fn connect(listen: &str) -> std::io::Result<std::net::TcpStream> {
  let until = std::time::Instant::now() + REACH;
  loop {
    match std::net::TcpStream::connect(listen) {
      Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused && std::time::Instant::now() < until => {
        std::thread::sleep(Duration::from_millis(250));
      }
      outcome => return outcome,
    }
  }
}

/// The shell, the sites its configuration mounts from a working tree and, when one wraps them,
/// the Cargo project whose binary serves them.
struct Project {
  /// The shell first, then each site.
  apps: Vec<App>,
  cargo: Option<PathBuf>,
  /// A site served under a shell artifact: the site's name and its project
  /// root, which the shell is told to mount for the run.
  mount: Option<(String, PathBuf)>,
  /// `[build] before` and `after`, resolved against the project root.
  programs: Programs,
  /// `--verbose`: the loop's own progress lines are printed too.
  verbose: bool,
  /// What each server is told when the dev loop's window is served by it over the scheme.
  #[cfg(feature = "desktop")]
  attended: Option<crate::desktop::Attended>,
  /// What each server is told when the dev loop's window loads it over HTTP, so it can ask the window for a look.
  #[cfg(feature = "desktop")]
  looked: Option<crate::desktop::Attended>,
}

impl Project {
  fn open(app: &Path, options: DevOptions) -> Result<Self, BuildError> {
    let verbose = options.verbose;
    if let Some(root) = shell_under(app, &options)? {
      let site = crate::site_beside(app).expect("a shell is found for a site alone");
      let site_root = crate::serve::project_root(app);
      let shell = App::served(&root)?;
      let mut site_options = options;
      site_options.under = None;
      let site_app = App::open(app, site_options)?;
      println!("dev: serving {} under the shell at {}", site.name, root.display());
      let mut programs = programs_of(app);
      programs.verbose = verbose;
      return Ok(Self { apps: vec![shell, site_app], cargo: None, mount: Some((site.name, site_root)), programs, verbose, #[cfg(feature = "desktop")] attended: None, #[cfg(feature = "desktop")] looked: None });
    }
    let shell = App::open(app, options)?;
    let cargo = shell.dir.parent().map(Path::to_path_buf).filter(|p| p.join("Cargo.toml").is_file());
    let sites = path_sites(&shell.dir).into_iter().map(|(_, dir)| dir);
    let mut apps = vec![shell];
    for dir in sites {
      let mut options = DevOptions::beside(&dir);
      options.snapfirec = Some(apps[0].snapfirec.clone());
      options.verbose = verbose;
      apps.push(App::open(&dir, options)?);
    }
    let mut programs = programs_of(&apps[0].dir);
    programs.verbose = verbose;
    Ok(Self { apps, cargo, mount: None, programs, verbose, #[cfg(feature = "desktop")] attended: None, #[cfg(feature = "desktop")] looked: None })
  }

  /// The arguments `fsr serve` takes for the run: the shell's app directory
  /// and, for a site under a shell, the mount that puts the site's tree in
  /// the shell's table.
  fn serve_args(&self) -> Vec<std::ffi::OsString> {
    let mut args = vec![std::ffi::OsString::from("serve"), self.shell().dir.clone().into_os_string()];
    if let Some((name, root)) = &self.mount {
      args.push("--mount".into());
      args.push(format!("{name}={}", root.display()).into());
    }
    if self.verbose {
      args.push("--verbose".into());
    }
    args
  }

  fn shell(&self) -> &App {
    &self.apps[0]
  }

  /// Where a changed path is reported relative to.
  fn root(&self) -> PathBuf {
    self.cargo.clone().unwrap_or_else(|| crate::serve::project_root(&self.shell().dir))
  }

  /// Asks the binary `built` holds for the `#[service]` contract when the
  /// project has one and the kept answer is stale. `Ok(true)` when it asked:
  /// the first launch of a new binary is when macOS scans it, so the restart
  /// after this one does not pay that again.
  fn ask_linked(&self, built: &CargoBuilt) -> Result<bool, BuildError> {
    let Some(cargo) = &self.cargo else { return Ok(false) };
    let app = &self.shell().dir;
    if crate::native::read(&cargo.join("src"))?.services.is_empty() || crate::linked::fresh(app, cargo).is_some() {
      return Ok(false);
    }
    let executable = crate::linked::executable_of(cargo, &built.executables)?;
    crate::linked::ask(app, cargo, &executable)?;
    Ok(true)
  }

  /// [`cargo_build_in`] over the project, or nothing built when there is no Cargo project.
  fn cargo_build(&self) -> Result<CargoBuilt, BuildError> {
    match &self.cargo {
      Some(cargo) => cargo_build_in(cargo),
      None => Ok(CargoBuilt::default()),
    }
  }

  /// The binary cargo just built when it built exactly one, else `cargo run` over the project,
  /// else this binary's `serve` over the shell. Running the binary itself keeps cargo from
  /// looking at the build script's inputs a second time, which a script that wrote one of them
  /// makes a rebuild.
  fn spawn(&self, executable: Option<&Path>, held: Option<i32>, handoff: Option<&Path>) -> Result<Child, BuildError> {
    let named = match (&self.cargo, executable) {
      (Some(_), Some(executable)) => executable.display().to_string(),
      (Some(_), None) => "cargo run".to_owned(),
      (None, _) => "fsr serve".to_owned(),
    };
    let mut command = self.host_command(executable);
    command.env(snapfire_fsr_host::LIFELINE, "1").stdin(Stdio::piped());
    if let Some(handoff) = handoff {
      command.env(snapfire_fsr_host::HANDOFF, handoff);
    }
    #[cfg(unix)]
    if let Some(fd) = held {
      use std::os::unix::process::CommandExt;
      command.env(snapfire_fsr_host::LISTEN_FD, fd.to_string());
      // SAFETY: runs in the child between fork and exec and calls only `fcntl`, which is async-signal-safe.
      unsafe {
        command.pre_exec(move || {
          if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
            return Err(std::io::Error::last_os_error());
          }
          Ok(())
        });
      }
    }
    #[cfg(not(unix))]
    let _ = held;
    crate::owned::spawn(&mut command).map_err(|e| BuildError::Dev(format!("{named}: {e}")))
  }

  /// The command `spawn` runs. A server whose window the dev loop holds over the scheme is told so.
  fn host_command(&self, executable: Option<&Path>) -> Command {
    #[cfg_attr(not(feature = "desktop"), allow(unused_mut))]
    let mut command = self.server_command(executable);
    #[cfg(feature = "desktop")]
    if let Some(attended) = self.attended.as_ref().or(self.looked.as_ref()) {
      command.env(crate::desktop::ATTENDED, attended.environment());
    }
    command
  }

  fn server_command(&self, executable: Option<&Path>) -> Command {
    match (&self.cargo, executable) {
      (Some(cargo), Some(executable)) => {
        let mut command = Command::new(executable);
        command.current_dir(cargo);
        command
      }
      (Some(cargo), None) => {
        let mut command = Command::new("cargo");
        command.arg("run").env(OWNS_BUILD, "1").current_dir(cargo);
        command
      }
      (None, _) => {
        let mut command = Command::new(std::env::current_exe().unwrap_or_else(|_| PathBuf::from("fsr")));
        command.args(self.serve_args());
        if self.shell_wants_a_key() {
          command.env(SESSION_KEY_VAR, dev_session_key());
        }
        command
      }
    }
  }

  /// Whether the shell a site is served under is built for production and has no session key, as a shell artifact or a deploy tree is: its host refuses to start without one.
  fn shell_wants_a_key(&self) -> bool {
    self.mount.is_some() && Config::read(crate::serve::project_root(&self.shell().dir)).is_ok_and(|config| !config.dev() && config.session.key.is_none())
  }

  /// What to watch besides the applications: the Cargo project's sources or the configuration the stock host reads.
  fn watched(&self) -> Vec<PathBuf> {
    let mut watched: Vec<PathBuf> = match &self.cargo {
      Some(cargo) => ["src", "config", "build.rs", "Cargo.toml"].iter().map(|name| cargo.join(name)).collect(),
      None => {
        let root = crate::serve::project_root(&self.shell().dir);
        ["config", "fsr.common.toml", "fsr.common.yaml"].iter().map(|name| root.join(name)).collect()
      }
    };
    for program in self.programs.before.iter().chain(&self.programs.after) {
      watched.extend(["src", "build.rs", "Cargo.toml"].iter().map(|name| program.join(name)));
    }
    watched
  }

  /// Which application each changed path belongs to, else a program's declared input, else the project around them.
  fn classify(&self, changed: &[PathBuf], declared: &[PathBuf]) -> Change {
    let watched = self.watched();
    let mut change = Change { apps: vec![None; self.apps.len()], project: false, programs: false, counted: Vec::new(), restart: false, quiet: false };
    for path in changed {
      let owner = self.apps.iter().enumerate().filter(|(_, app)| path.starts_with(&app.dir)).max_by_key(|(_, app)| app.dir.as_os_str().len());
      match owner {
        Some((_, app)) if app.served => {}
        Some((i, app)) => {
          let rel = path.strip_prefix(&app.dir).expect("a prefix");
          if !ignored(rel) {
            change.apps[i].get_or_insert_with(Vec::new).push(path.clone());
            change.counted.push(path.clone());
          }
        }
        None if !watched.iter().any(|root| path.starts_with(root)) && declared.iter().any(|input| path.starts_with(input)) => {
          change.programs = true;
          change.counted.push(path.clone());
        }
        None => {
          change.project = true;
          change.counted.push(path.clone());
        }
      }
    }
    // The build reads the configuration and the crate's own sources too, so a
    // change outside every application rebuilds each of them whole.
    if change.project {
      for (i, app) in self.apps.iter().enumerate() {
        if !app.served {
          change.apps[i] = Some(Vec::new());
        }
      }
    }
    change
  }
}

fn ignored(rel: &Path) -> bool {
  let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
  IGNORED.contains(&first.as_str()) || first == crate::FSR_DIR || first.starts_with(".fsr-")
}

/// A test source: under `tests/` or a `.test.ts` anywhere. The typecheck reads it and the bundle does not.
fn test_source(rel: &Path) -> bool {
  rel.components().next().is_some_and(|first| first.as_os_str() == "tests") || rel.to_string_lossy().ends_with(".test.ts")
}

/// The shell a site runs under, when it runs under one: `--under` as given, a
/// directory holding a shell's configuration, which a project and a deploy
/// tree both are, or a shell's app directory; else the shell `[site] shell`
/// points into when that is a tree with a configuration. `None` for an
/// application that is not a site, for `--alone` and for a site whose shell is
/// a bare `shell.json`.
fn shell_under(app: &Path, options: &DevOptions) -> Result<Option<PathBuf>, BuildError> {
  if options.alone {
    return Ok(None);
  }
  let Some(site) = crate::site_beside(app) else {
    if options.under.is_some() {
      return Err(BuildError::Dev(format!("{} is not a site; --under runs a site under a shell", app.display())));
    }
    return Ok(None);
  };
  let given = match &options.under {
    Some(under) => under.clone(),
    None => {
      let Some(root) = site.shell.as_deref().and_then(|json| json.parent()).and_then(|generated| generated.parent()).map(crate::serve::project_root) else {
        return Ok(None);
      };
      let shell_root = root.canonicalize().unwrap_or(root);
      if !Config::read(&shell_root).is_ok() {
        return Ok(None);
      }
      return Ok(Some(shell_root));
    }
  };
  if !given.is_dir() {
    return Err(BuildError::Dev(format!("--under {}: not a directory; a shell's project or the deploy tree `fsr bundle` writes", given.display())));
  }
  let root = if given.join("config").is_dir() || given.join("fsr.common.toml").is_file() { given.clone() } else { crate::serve::project_root(&given) };
  Config::read(&root).map_err(|e| BuildError::Dev(format!("--under {}: {e}", given.display())))?;
  Ok(Some(root.canonicalize().unwrap_or(root)))
}

/// The app directory of every site the shell's configuration mounts from a path: those are
/// working trees the loop builds. A `name@version` row is a release and is served as it is.
/// The sites `shell`'s `[sites]` table mounts from a working tree, `version = "path"`, by name with each one's app directory. A site mounted by version is already packed and is not listed.
pub fn path_sites(shell: &Path) -> Vec<(String, PathBuf)> {
  let root = crate::serve::project_root(shell);
  let Ok(config) = Config::read(&root) else { return Vec::new() };
  let resolved = match snapfire_fsr_sites::resolve(&config) {
    Ok(resolved) => resolved,
    Err(e) => {
      eprintln!("sites not built: {e}");
      return Vec::new();
    }
  };
  resolved
    .into_iter()
    .filter(|site| site.version == "path")
    .filter_map(|site| match Config::read(&site.artifact) {
      Ok(config) => Some((site.name, config.app)),
      Err(e) => {
        eprintln!("site {} not built: {e}", site.name);
        None
      }
    })
    .collect()
}

enum Msg {
  Fs(notify::Result<notify::Event>),
  Stop,
}

#[derive(Default)]
pub(crate) struct CargoBuilt {
  /// What the project's build scripts declared they read.
  pub(crate) declared: Vec<PathBuf>,
  /// The one binary the build produced, when it produced exactly one.
  pub(crate) executable: Option<PathBuf>,
  /// Every binary the build produced.
  pub(crate) executables: Vec<PathBuf>,
}

#[derive(Default)]
struct Change {
  /// Per application, index aligned with `Project::apps`: untouched or the sources that
  /// changed, none of them meaning everything.
  apps: Vec<Option<Vec<PathBuf>>>,
  project: bool,
  /// A path a `[build] before` or `after` program declared it reads changed, and nothing else
  /// outside the applications did.
  programs: bool,
  /// The changed paths that caused the rest, build output and served applications left out.
  counted: Vec<PathBuf>,
  /// The server is started again though nothing changed.
  restart: bool,
  /// Built without the `[build]` programs, since the sources it names are ones they kept rewriting.
  quiet: bool,
}

impl Change {
  fn everything(apps: usize) -> Self {
    Self { apps: vec![Some(Vec::new()); apps], project: true, programs: false, counted: Vec::new(), restart: false, quiet: false }
  }

  fn any(&self) -> bool {
    self.project || self.restart || self.programs || self.apps.iter().any(Option::is_some)
  }
}

/// What every watched file held the last time the loop looked, so an event for a file whose
/// content is what it was is not a change: a build that rewrote its own output byte for byte,
/// an editor that touched a file it did not alter. A file the loop has never looked at counts
/// as changed; so does one that is gone.
#[derive(Default)]
struct Seen {
  hashes: HashMap<PathBuf, u64>,
}

impl Seen {
  fn changed(&mut self, paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.into_iter().filter(|path| self.differs(path)).collect()
  }

  /// Whether any of `paths` holds something other than what the loop last saw, without recording it.
  fn would_change(&self, paths: &HashSet<PathBuf>) -> Vec<PathBuf> {
    paths.iter().filter(|path| match std::fs::read(path) {
      Ok(bytes) => {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut hasher);
        self.hashes.get(*path) != Some(&hasher.finish())
      }
      Err(_) => !path.is_dir(),
    }).cloned().collect()
  }

  fn differs(&mut self, path: &Path) -> bool {
    match std::fs::read(path) {
      Ok(bytes) => {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut hasher);
        let hash = hasher.finish();
        self.hashes.insert(path.to_path_buf(), hash) != Some(hash)
      }
      Err(_) if path.is_dir() => false,
      Err(_) => {
        self.hashes.remove(path);
        true
      }
    }
  }
}

/// What answers the compiler when it reports references the map does not name: defines each
/// on the resolver and rewrites the map, so the compiler reads it again.
type Reconcile<'a> = dyn FnMut(&[String]) -> Result<(), BuildError> + 'a;

/// The reconciler for one build: every path the compiler reports is defined on the build's
/// resolver, remembered in `adopted` when a loop keeps one; then the map is rewritten.
fn reconciler<'a>(app: &'a Path, built: &'a Built, mut adopted: Option<&'a mut std::collections::BTreeSet<String>>) -> impl FnMut(&[String]) -> Result<(), BuildError> + 'a {
  move |paths: &[String]| {
    built.resolver.reconcile(paths)?;
    if let Some(adopted) = adopted.as_deref_mut() {
      adopted.extend(paths.iter().cloned());
    }
    crate::assets::write_map(app, &built.resolver, &built.assets.fonts)
  }
}

/// The compiler held open for the life of `fsr dev`, told which paths changed and answering once it
/// has compiled them. One process means one resolved configuration and one selection, so a change
/// recompiles what changed instead of everything. Starting it is itself the first build. The
/// protocol is `snapfire_compiler_wire::driven`: the compiler announces its version first, and
/// when a batch named an asset the map does not define it lists the paths and waits for the map.
pub(crate) struct Driven {
  child: Child,
  /// Taken when the child is gone, which is what tells a failed batch from a lost compiler.
  stdin: Option<ChildStdin>,
  stdout: BufReader<ChildStdout>,
  snapfirec: PathBuf,
  /// The arguments it was started with, before `--driven`.
  started_with: Vec<std::ffi::OsString>,
  /// The compiler's own lines, held rather than printed, for a caller that shows them only when a
  /// batch fails.
  held: Option<Vec<String>>,
  /// The compiler's stderr, read beside stdout so a failed batch can name what it wrote there.
  #[cfg(unix)]
  stderr: Option<Stderr>,
}

/// What the compiler writes to stderr, kept for the batch under way and printed as it arrives when `live`.
#[cfg(unix)]
struct Stderr {
  pipe: std::process::ChildStderr,
  partial: Vec<u8>,
  batch: Vec<String>,
  live: bool,
  /// The compiler closed its end; what it wrote is still in `batch`.
  closed: bool,
}

#[cfg(unix)]
impl Stderr {
  fn new(pipe: std::process::ChildStderr, live: bool) -> Self {
    use std::os::fd::AsRawFd;
    let fd = pipe.as_raw_fd();
    // SAFETY: `fd` is the open pipe `pipe` owns; F_GETFL and F_SETFL only change its flags.
    unsafe {
      let flags = libc::fcntl(fd, libc::F_GETFL);
      libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
    Self { pipe, partial: Vec::new(), batch: Vec::new(), live, closed: false }
  }

  /// Reads what the pipe holds now without waiting. `false` once the compiler closed it.
  fn drain(&mut self) -> bool {
    use std::io::Read;
    if self.closed {
      return false;
    }
    let mut buf = [0u8; 8192];
    loop {
      match self.pipe.read(&mut buf) {
        Ok(0) => {
          self.line_out(true);
          self.closed = true;
          return false;
        }
        Ok(n) => {
          self.partial.extend_from_slice(&buf[..n]);
          self.line_out(false);
        }
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return true,
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
        Err(_) => {
          self.closed = true;
          return false;
        }
      }
    }
  }

  fn line_out(&mut self, all: bool) {
    while let Some(at) = self.partial.iter().position(|b| *b == b'\n') {
      let line: Vec<u8> = self.partial.drain(..=at).collect();
      self.keep(String::from_utf8_lossy(&line[..line.len() - 1]).into_owned());
    }
    if all && !self.partial.is_empty() {
      let line = String::from_utf8_lossy(&std::mem::take(&mut self.partial)).into_owned();
      self.keep(line);
    }
  }

  fn keep(&mut self, line: String) {
    if self.live {
      eprintln!("{line}");
    }
    self.batch.push(line);
  }
}

impl Driven {
  fn start(app: &App, reconcile: &mut Reconcile<'_>, plugins: &mut Plugins) -> Result<Self, BuildError> {
    Self::spawn(Self::command_for(app), &app.snapfirec, reconcile, plugins, !app.options.verbose)
  }

  /// The compiler `app` starts as things stand on disk: the classes file, the vendor tree, the plugins and the overlay are read now.
  fn command_for(app: &App) -> Command {
    let mut command = app.compiler();
    if app.dir.join(BUNDLE_OVERLAY).is_dir() {
      command.args(["--overlay", BUNDLE_OVERLAY]);
    }
    command
  }

  /// Whether `command` is what this compiler was started with, so a batch to it builds what a new one would.
  fn started_as(&self, command: &Command) -> bool {
    command.get_program() == self.snapfirec.as_os_str() && command.get_args().eq(self.started_with.iter().map(std::ffi::OsString::as_os_str))
  }

  /// Starts `command`, a snapfirec invocation, under `--driven` and settles the build it starts
  /// with, answering its plugin requests from `plugins`.
  pub(crate) fn spawn(mut command: Command, snapfirec: &Path, reconcile: &mut Reconcile<'_>, plugins: &mut Plugins, quiet: bool) -> Result<Self, BuildError> {
    crate::install::ensure(&crate::install::COMPILER, snapfirec)?;
    let started_with: Vec<std::ffi::OsString> = command.get_args().map(std::ffi::OsStr::to_os_string).collect();
    command.arg("--driven");
    #[cfg(unix)]
    command.stderr(Stdio::piped());
    let mut child = crate::owned::spawn(command.stdin(Stdio::piped()).stdout(Stdio::piped()))
      .map_err(|e| BuildError::Dev(format!("{}: {e}; pass --snapfirec or put it on PATH", snapfirec.display())))?;
    let stdin = child.stdin.take();
    let stdout = BufReader::new(child.stdout.take().expect("a piped stdout"));
    #[cfg(unix)]
    let stderr = child.stderr.take().map(|pipe| Stderr::new(pipe, !quiet));
    let mut driven = Self {
      child,
      stdin,
      stdout,
      snapfirec: snapfirec.to_path_buf(),
      started_with,
      held: quiet.then(Vec::new),
      #[cfg(unix)]
      stderr,
    };
    driven.hello()?;
    match driven.settled(reconcile, plugins) {
      Ok(()) => Ok(driven),
      Err(e) if driven.alive() => Err(e),
      Err(e) => match driven.child.wait().ok().filter(|status| !status.success()) {
        Some(status) => {
          let (said, _) = driven.batch_errors();
          let said = if said.is_empty() { String::new() } else { format!(":\n{}", said.join("\n")) };
          Err(BuildError::Dev(format!("{} exited with {status} before its first build{said}", snapfirec.display())))
        }
        None => Err(e),
      },
    }
  }

  /// The compiler's first line names the protocol it speaks; any other first line is an older
  /// compiler, which would compile without the map and place assets of its own.
  fn hello(&mut self) -> Result<(), BuildError> {
    let mut line = String::new();
    let read = self.stdout.read_line(&mut line).map_err(|e| BuildError::Dev(format!("snapfirec: {e}")))?;
    if read == 0 {
      let _ = self.child.wait();
      let (said, _) = self.batch_errors();
      if !said.is_empty() {
        return Err(BuildError::Tool(format!("{} exited before announcing the driven protocol:\n{}", self.snapfirec.display(), said.join("\n"))));
      }
    }
    let theirs = if read == 0 { None } else { protocol::parse_hello(&line) };
    match theirs {
      Some(version) if version == protocol::PROTOCOL => Ok(()),
      Some(version) => Err(BuildError::Tool(format!(
        "{} speaks driven protocol {version} and this fsr needs {}; `{}`",
        self.snapfirec.display(),
        protocol::PROTOCOL,
        crate::install::COMPILER.command()
      ))),
      None => Err(BuildError::Tool(format!(
        "{} does not announce the driven protocol this fsr needs ({}), so it is older than the asset map; `{}`",
        self.snapfirec.display(),
        protocol::PROTOCOL,
        crate::install::COMPILER.command()
      ))),
    }
  }

  fn alive(&self) -> bool {
    self.stdin.is_some()
  }

  fn rebuild(&mut self, paths: &[PathBuf], reconcile: &mut Reconcile<'_>, plugins: &mut Plugins) -> Result<(), BuildError> {
    let mut batch: String = paths.iter().map(|path| format!("{}\n", path.display())).collect();
    batch.push('\n');
    self.send(&batch)?;
    self.settled(reconcile, plugins)
  }

  fn send(&mut self, text: &str) -> Result<(), BuildError> {
    let Some(stdin) = self.stdin.as_mut() else {
      return Err(BuildError::Dev("snapfirec is gone".to_owned()));
    };
    if let Err(e) = stdin.write_all(text.as_bytes()).and_then(|()| stdin.flush()) {
      self.stdin = None;
      return Err(BuildError::Dev(format!("snapfirec: {e}")));
    }
    Ok(())
  }

  /// Waits until stdout has something to read, printing and keeping what stderr gets meanwhile.
  #[cfg(unix)]
  fn await_stdout(&mut self) {
    use std::os::fd::AsRawFd;
    while self.stdout.buffer().is_empty() {
      let Some(stderr) = self.stderr.as_mut().filter(|stderr| !stderr.closed) else { return };
      let mut fds = [
        libc::pollfd { fd: self.stdout.get_ref().as_raw_fd(), events: libc::POLLIN, revents: 0 },
        libc::pollfd { fd: stderr.pipe.as_raw_fd(), events: libc::POLLIN, revents: 0 },
      ];
      // SAFETY: `fds` is two valid pollfd entries for descriptors this process holds open.
      let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
      if ready < 0 {
        if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
          continue;
        }
        return;
      }
      if fds[1].revents != 0 {
        stderr.drain();
      }
      if fds[0].revents != 0 {
        return;
      }
    }
  }

  /// What the compiler wrote to stderr for the batch that just ended, everything it wrote before
  /// its answer on stdout included. The flag is whether those lines were printed as they came.
  fn batch_errors(&mut self) -> (Vec<String>, bool) {
    #[cfg(unix)]
    if let Some(stderr) = self.stderr.as_mut() {
      stderr.drain();
      return (std::mem::take(&mut stderr.batch), stderr.live);
    }
    (Vec::new(), true)
  }

  fn line(&mut self, line: &mut String) -> Result<(), BuildError> {
    line.clear();
    #[cfg(unix)]
    self.await_stdout();
    match self.stdout.read_line(line) {
      Ok(0) => {
        self.stdin = None;
        Err(BuildError::Dev("snapfirec exited".to_owned()))
      }
      Ok(_) => Ok(()),
      Err(e) => {
        self.stdin = None;
        Err(BuildError::Dev(format!("snapfirec: {e}")))
      }
    }
  }

  /// Forwards the compiler's own output until it says the batch is compiled. A references list
  /// is answered by defining each path and rewriting the map, a plugin request from `plugins`.
  fn settled(&mut self, reconcile: &mut Reconcile<'_>, plugins: &mut Plugins) -> Result<(), BuildError> {
    let mut line = String::new();
    loop {
      self.line(&mut line)?;
      match line.trim_end() {
        REBUILT => {
          if let Some(held) = self.held.as_mut() {
            held.clear();
          }
          let (warnings, printed) = self.batch_errors();
          if !printed {
            for line in warnings {
              eprintln!("{line}");
            }
          }
          return Ok(());
        }
        FAILED => {
          let (errors, _) = self.batch_errors();
          if let Some(held) = self.held.as_mut() {
            held.clear();
          }
          return Err(BuildError::Dev(match errors.is_empty() {
            false => format!("snapfirec failed:\n{}", errors.join("\n")),
            true => "snapfirec failed; see the errors above".to_owned(),
          }));
        }
        REFERENCES => {
          let mut paths = Vec::new();
          loop {
            self.line(&mut line)?;
            let path = line.trim_end();
            if path.is_empty() {
              break;
            }
            paths.push(path.to_owned());
          }
          reconcile(&paths)?;
          self.send(&format!("{MAPPED}\n"))?;
        }
        PLUGIN => {
          self.line(&mut line)?;
          let request = serde_json::from_str(line.trim_end()).map_err(|e| BuildError::Dev(format!("snapfirec asked for a plugin in a shape this fsr does not read: {e}")))?;
          let answer = serde_json::to_string(&plugins.answer(request)).expect("an answer serializes");
          self.send(&format!("{answer}\n"))?;
        }
        text => match self.held.as_mut() {
          Some(held) => held.push(text.to_owned()),
          None => println!("{text}"),
        },
      }
    }
  }
}

impl Drop for Driven {
  fn drop(&mut self) {
    drop(self.stdin.take());
    let _ = self.child.kill();
    let _ = self.child.wait();
  }
}

/// The compiler, started on the first bundle so the overlay it reads is already written.
#[derive(Default)]
enum Bundler {
  #[default]
  Idle,
  Running(Driven),
}

impl Bundler {
  fn bundle(&mut self, app: &App, paths: &[PathBuf], reconcile: &mut Reconcile<'_>, plugins: &mut Plugins) -> Result<(), BuildError> {
    if let Self::Running(driven) = self {
      if driven.alive() && driven.started_as(&Driven::command_for(app)) {
        let outcome = driven.rebuild(paths, reconcile, plugins);
        if driven.alive() {
          return outcome;
        }
      }
    }
    *self = Self::Running(Driven::start(app, reconcile, plugins)?);
    Ok(())
  }
}

/// An application with what the loop knows of its last build.
struct Tracked<'a> {
  app: &'a App,
  /// The generated files of the last build that generated, which tell a change the host has to
  /// reload for from one it only has to be told about.
  files: Option<Vec<(String, String)>>,
  bundler: Bundler,
  /// The plugin workers the build reads components through and the compiler compiles them with.
  plugins: Plugins,
  /// The last build's type errors, which do not stop it landing.
  types: String,
  /// Sources the compiler has not compiled yet, kept across a failed batch so the next carries them.
  pending: HashSet<PathBuf>,
  /// The asset manifest of the last build, derived under `dist/` once the bundle has run.
  last: Option<snapfire_fsr_host::assets::AssetsManifest>,
  /// Asset paths the compiler reported and the loop defined, carried into every later build so
  /// the map names them before the compiler asks again.
  adopted: std::collections::BTreeSet<String>,
  /// What the host read from the last bundle's facts at boot: its stylesheets and its import map entries.
  bundled: Option<Bundled>,
}

impl<'a> Tracked<'a> {
  fn new(app: &'a App) -> Self {
    Self { app, files: None, bundler: Bundler::default(), plugins: Plugins::new(), types: String::new(), pending: HashSet::new(), last: None, adopted: std::collections::BTreeSet::new(), bundled: None }
  }

  /// Generates and bundles, `sources` naming what changed and none of them meaning everything.
  /// Test sources alone are typechecked and not bundled, unless the build rewrote something.
  fn rebuild(&mut self, sources: Vec<PathBuf>) -> Result<Rebuilt, BuildError> {
    let catalogs = self.app.dir.join(crate::catalogs::DIR);
    let recatalogued = sources.iter().any(|source| source.starts_with(&catalogs));
    let (tests, compiled): (Vec<PathBuf>, Vec<PathBuf>) = sources.into_iter().partition(|source| source.strip_prefix(&self.app.dir).is_ok_and(test_source));
    let tests_alone = compiled.is_empty() && !tests.is_empty();
    self.pending.extend(compiled);
    let adopted: Vec<String> = self.adopted.iter().cloned().collect();
    let mut built = self.app.generate(&adopted, &mut self.plugins)?;
    if self.files.as_ref() != Some(&built.files) {
      print_report(&built.report, self.app.options.verbose);
    }
    self.pending.extend(rewritten(&self.app.dir, self.files.as_deref(), &built.files));
    if tests_alone && self.pending.is_empty() && self.files.as_ref() == Some(&built.files) {
      let checked = typecheck::run(&self.app.dir, &self.app.options.typecheck)?;
      report_types(checked.as_ref(), self.app.options.verbose);
      self.types = type_errors(checked.as_ref());
      return Ok(Rebuilt::Checked);
    }
    let batch: Vec<PathBuf> = self.pending.iter().cloned().collect();
    let checked = {
      let mut reconcile = reconciler(&self.app.dir, &built, Some(&mut self.adopted));
      self.app.compile_with(|| self.bundler.bundle(self.app, &batch, &mut reconcile, &mut self.plugins))?
    };
    self.pending.clear();
    report_types(checked.as_ref(), self.app.options.verbose);
    self.types = type_errors(checked.as_ref());
    for (rel, content) in built.refresh_assets() {
      let path = self.app.dir.join(&rel);
      std::fs::write(&path, content).map_err(|e| BuildError::Io(path, e))?;
    }
    let bundled = bundled(&self.app.dir.join("dist"));
    let rebundled = self.bundled.as_ref().is_some_and(|before| *before != bundled);
    self.bundled = Some(bundled);
    let changed = self.files.as_ref() != Some(&built.files) || rebundled || recatalogued;
    self.last = Some(built.assets.clone());
    if changed {
      self.files = Some(built.files);
    }
    if let Some(built) = self.last.as_ref() {
      report_derived(crate::assets::derive(&self.app.dir, &self.app.dir.join("dist"), built)?, self.app.options.verbose);
    }
    Ok(Rebuilt::Bundled { changed })
  }
}

/// What one [`Tracked::rebuild`] did.
enum Rebuilt {
  /// Typechecked only: test sources alone changed and the build rewrote nothing.
  Checked,
  /// Bundled, `changed` when the host has to reload for what the build wrote.
  Bundled { changed: bool },
}

/// What the host reads from the bundle's facts file: the document's stylesheets and the import map entries it adds.
#[derive(Debug, Default, PartialEq)]
struct Bundled {
  /// The `.css` outputs, sorted.
  sheets: Vec<String>,
  /// The bare specifiers the bundle carries, sorted.
  externals: Vec<String>,
}

/// The facts file `dist` holds, as [`Bundled`]; empty when the bundle has not run.
fn bundled(dist: &Path) -> Bundled {
  let Ok(Some(facts)) = snapfire_fsr_host::config::BuildFacts::read(dist) else { return Bundled::default() };
  let mut sheets: Vec<String> = facts.outputs.into_iter().filter(|o| o.ends_with(".css")).collect();
  sheets.sort();
  let mut externals = facts.externals;
  externals.sort();
  Bundled { sheets, externals }
}

/// Answers every request on the app's port with a refused build's message, for as long as there is no server to carry it.
struct RefusalPage {
  message: Arc<Mutex<String>>,
  stop: Arc<AtomicBool>,
  serving: Option<std::thread::JoinHandle<()>>,
}

impl RefusalPage {
  const RECHECK_SECONDS: u32 = 2;

  fn start(listen: &str, message: &str) -> std::io::Result<Self> {
    Self::on(std::net::TcpListener::bind(listen)?, message)
  }

  fn on(listener: std::net::TcpListener, message: &str) -> std::io::Result<Self> {
    listener.set_nonblocking(true)?;
    let held = Arc::new(Mutex::new(message.to_owned()));
    let stop = Arc::new(AtomicBool::new(false));
    let serving = {
      let (held, stop) = (held.clone(), stop.clone());
      std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
          match listener.accept() {
            Ok((stream, _)) => Self::answer(stream, &held.lock()),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
          }
        }
      })
    };
    Ok(Self { message: held, stop, serving: Some(serving) })
  }

  fn set(&self, message: &str) {
    *self.message.lock() = message.to_owned();
  }

  fn answer(mut stream: std::net::TcpStream, message: &str) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let mut request = [0u8; 8192];
    let _ = std::io::Read::read(&mut stream, &mut request);
    let shown = message.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let page = format!(
      "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"{}\"><title>fsr dev: refused</title></head><body style=\"margin:0;padding:16px;background:#2b0f0f;color:#ffd7d7\"><pre style=\"font:13px/1.5 ui-monospace,monospace;white-space:pre-wrap\">fsr dev: the last build was refused\n\n{shown}</pre></body></html>",
      Self::RECHECK_SECONDS
    );
    let response = format!("HTTP/1.1 503 Service Unavailable\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}", page.len());
    let _ = std::io::Write::write_all(&mut stream, response.as_bytes());
  }
}

impl Drop for RefusalPage {
  fn drop(&mut self) {
    self.stop.store(true, Ordering::Relaxed);
    if let Some(serving) = self.serving.take() {
      let _ = serving.join();
    }
  }
}

struct Server {
  child: Option<Child>,
  /// Holds the port while there is no child to.
  refusal: Option<RefusalPage>,
  /// Why the child stopped, until the port shows it.
  exited: Option<String>,
  /// The paths the desktop window granted, which every child is told on its lifeline as it starts and as they change.
  grants: Option<snapfire_fsr_host::ext::FileGrants>,
  /// The running child's lifeline, which `grants` writes to.
  lifeline: Arc<parking_lot::Mutex<Option<ChildStdin>>>,
  /// A copy of the socket a child listens on `server.listen` with, which it handed over when it bound it. The next child serves it and the refusal page answers on it between them, so the port stays open across a restart.
  held: Arc<Mutex<Option<std::net::TcpListener>>>,
  /// The Unix socket children hand their listening socket to.
  handoff: Option<PathBuf>,
  /// When the running child was started with `held`, so one that fails on start is started again without it.
  given: Option<std::time::Instant>,
}

impl Server {
  fn new(grants: Option<snapfire_fsr_host::ext::FileGrants>) -> Self {
    let lifeline: Arc<parking_lot::Mutex<Option<ChildStdin>>> = Arc::default();
    if let Some(grants) = &grants {
      let told = lifeline.clone();
      grants.on_change(move |path, granted| {
        if let Some(stdin) = told.lock().as_mut() {
          let _ = stdin.write_all(snapfire_fsr_host::grant_line(path, granted).as_bytes()).and_then(|()| stdin.flush());
        }
      });
    }
    Self { child: None, refusal: None, exited: None, grants, lifeline, held: Arc::default(), handoff: None, given: None }
  }

  /// Takes the listening socket a child hands over when it binds `listen`. A child that binds the port some other way hands nothing over and is started as before.
  #[cfg(unix)]
  fn take_handoffs(&mut self, listen: &str) {
    let Ok(wanted) = std::net::ToSocketAddrs::to_socket_addrs(listen).map(Iterator::collect::<Vec<_>>) else { return };
    let path = std::env::temp_dir().join(format!("fsr-dev-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let socket = match std::os::unix::net::UnixListener::bind(&path) {
      Ok(socket) => socket,
      Err(e) => {
        eprintln!("dev: the port will close while the server restarts: {e}");
        return;
      }
    };
    let held = self.held.clone();
    std::thread::spawn(move || {
      for stream in socket.incoming().flatten() {
        if let Some(listener) = received(&stream).filter(|listener| listener.local_addr().is_ok_and(|addr| wanted.contains(&addr))) {
          *held.lock() = Some(listener);
        }
      }
    });
    self.handoff = Some(path);
  }

  fn restart(&mut self, project: &Project, executable: Option<&Path>) {
    self.stop();
    self.refusal = None;
    #[cfg(unix)]
    let held = self.held.lock().as_ref().map(std::os::fd::AsRawFd::as_raw_fd);
    #[cfg(not(unix))]
    let held = None;
    self.given = held.map(|_| std::time::Instant::now());
    match project.spawn(executable, held, self.handoff.as_deref()) {
      Ok(mut child) => {
        if project.verbose {
          println!("dev: server started, pid {}", child.id());
        }
        if let Some(grants) = &self.grants {
          if let Some(mut stdin) = child.stdin.take() {
            let told = grants.granted().iter().map(|path| snapfire_fsr_host::grant_line(path, true)).collect::<String>();
            let _ = stdin.write_all(told.as_bytes()).and_then(|()| stdin.flush());
            *self.lifeline.lock() = Some(stdin);
          }
        }
        self.child = Some(child);
      }
      Err(e) => eprintln!("dev: {e}"),
    }
  }

  /// Waits until the server just started answers a request, so what it writes while it boots is on disk. Returns once it answers, once it exits or after [`REACH`].
  fn await_answer(&mut self, shell: &App) {
    use std::io::Read;
    let Ok(config) = Config::read(crate::serve::project_root(&shell.dir)) else { return };
    let listen = config.server.listen;
    let until = std::time::Instant::now() + REACH;
    let gone = |server: &mut Self| server.child.as_mut().is_none_or(|child| !matches!(child.try_wait(), Ok(None)));
    let mut stream = loop {
      if gone(self) || std::time::Instant::now() >= until {
        return;
      }
      match std::net::TcpStream::connect(&listen) {
        Ok(stream) => break stream,
        Err(_) => std::thread::sleep(Duration::from_millis(50)),
      }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
    if write!(stream, "HEAD /__fsr/ready HTTP/1.1\r\nHost: {listen}\r\nConnection: close\r\n\r\n").is_err() {
      return;
    }
    let mut byte = [0u8; 1];
    while !gone(self) && std::time::Instant::now() < until {
      match stream.read(&mut byte) {
        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {}
        _ => return,
      }
    }
  }

  /// Closes the child's lifeline, which stops it the way SIGTERM does: it stops accepting and answers what it accepted. It is killed if it is still running after [`STOP_GRACE`].
  fn stop(&mut self) {
    drop(self.lifeline.lock().take());
    if let Some(mut child) = self.child.take() {
      drop(child.stdin.take());
      let until = std::time::Instant::now() + STOP_GRACE;
      while matches!(child.try_wait(), Ok(None)) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
      }
      let _ = child.kill();
      let _ = child.wait();
    }
  }

  fn kill(&mut self) {
    drop(self.lifeline.lock().take());
    if let Some(mut child) = self.child.take() {
      let _ = child.kill();
      let _ = child.wait();
    }
  }

  /// Notices a server that exited on its own. One that failed is started again by the next
  /// change, so a fix brings it back. One that exited 0 finished as a program does, which a
  /// server never does, so `fsr dev` stops on it. `true` when it is to be started again now:
  /// it was handed the port and failed on start, as a server that binds its port itself does.
  fn poll(&mut self) -> Result<bool, BuildError> {
    if let Some(child) = &mut self.child {
      if let Ok(Some(status)) = child.try_wait() {
        self.child = None;
        if self.given.take().is_some_and(|at| at.elapsed() < GIVEN_START) && !status.success() {
          eprintln!("dev: the server did not take the port it was handed; starting it again with the port its own");
          *self.held.lock() = None;
          return Ok(true);
        }
        if status.success() {
          return Err(BuildError::Dev("dev: the app exited 0; fsr dev runs it as the server and a server listens until it is stopped. A program that writes files and exits is named in `[build] before` or `after`, not `src/main.rs`".to_owned()));
        }
        let message = format!("dev: server exited with {status}; the next change starts it again");
        eprintln!("{message}");
        self.exited = Some(message);
      }
    }
    Ok(false)
  }

  /// With a server running it carries the refusal to open documents. Without one, the port shows it.
  fn show_refusal(&mut self, shell: &App, message: &str) {
    match (&self.child, &self.refusal) {
      (Some(_), _) => shell.notify_failed(message),
      (None, Some(page)) => page.set(message),
      (None, None) => {
        let held = self.held.lock().as_ref().map(std::net::TcpListener::try_clone);
        self.refusal = match held {
          Some(Ok(listener)) => RefusalPage::on(listener, message).map_err(|e| eprintln!("dev: could not show the refusal: {e}")).ok(),
          Some(Err(e)) => {
            eprintln!("dev: could not show the refusal: {e}");
            None
          }
          None => shell.refusal_page(message),
        }
      }
    }
  }
}

impl Drop for Server {
  fn drop(&mut self) {
    self.kill();
    if let Some(path) = &self.handoff {
      let _ = std::fs::remove_file(path);
    }
  }
}

/// How soon after it starts a child that was handed the port and failed is taken not to have used it.
const GIVEN_START: Duration = Duration::from_secs(10);

/// The listening socket a child sent on `stream`.
#[cfg(unix)]
fn received(stream: &std::os::unix::net::UnixStream) -> Option<std::net::TcpListener> {
  use std::os::fd::{AsRawFd, FromRawFd};
  let mut byte = [0u8; 1];
  let mut iov = libc::iovec { iov_base: byte.as_mut_ptr().cast(), iov_len: 1 };
  // SAFETY: CMSG_SPACE computes a size from a constant.
  let space = unsafe { libc::CMSG_SPACE(std::mem::size_of::<libc::c_int>() as u32) } as usize;
  let mut control = vec![0u8; space];
  // SAFETY: `msghdr` is plain data; its pointers outlive `recvmsg`. A descriptor is read only from a header the kernel filled as SCM_RIGHTS.
  unsafe {
    let mut message: libc::msghdr = std::mem::zeroed();
    message.msg_iov = &mut iov;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr().cast();
    message.msg_controllen = space as _;
    if libc::recvmsg(stream.as_raw_fd(), &mut message, 0) <= 0 {
      return None;
    }
    let header = libc::CMSG_FIRSTHDR(&message);
    if header.is_null() || (*header).cmsg_level != libc::SOL_SOCKET || (*header).cmsg_type != libc::SCM_RIGHTS {
      return None;
    }
    let fd = std::ptr::read_unaligned(libc::CMSG_DATA(header).cast::<libc::c_int>());
    libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
    Some(std::net::TcpListener::from_raw_fd(fd))
  }
}

/// How long a restart waits for the child it stops: the host's own exit after its lifeline closes plus a little more.
const STOP_GRACE: Duration = Duration::from_secs(6);

/// A complete artifact: what `build` and `write` produced, plus the paths
/// they wrote. The browser bundle is in `dist/` beside them.
#[non_exhaustive]
pub struct Emitted {
  pub built: Built,
  pub written: Vec<PathBuf>,
  /// What the typechecker found, when one ran and found no error.
  pub checked: Option<Checked>,
}

/// The directory under the app holding the sources the build rewrote for the
/// browser, read by snapfirec in place of the originals at the same path.
pub const BUNDLE_OVERLAY: &str = ".fsr/bundle";

/// Whether `emit` bundles for production: unless `app`'s configuration writes `server.dev = true`.
fn production(app: &Path) -> bool {
  crate::config_beside(app).is_none_or(|config| config.server.dev != Some(true))
}

/// Everything a host reads: the plan and the generated modules, then the
/// browser bundle. `build` and `write` alone leave `dist/` at whatever the
/// last bundle wrote, which a host cannot tell from a current one, so this
/// is what a build script calls. A build script under `fsr dev` leaves it to
/// the loop; see [`owns_build`]. An application whose crate has a
/// `#[service]` is refused: its contract comes from the built binary, which
/// does not exist yet while the crate's build script runs. [`assemble`] is
/// the same build for `fsr build`.
pub fn emit(app: &Path, options: DevOptions) -> Result<Emitted, BuildError> {
  if let Some(project) = crate::linked::project_of(app) {
    if !crate::native::read(&project.join("src"))?.services.is_empty() {
      return Err(BuildError::Linked(format!(
        "{} has a `#[service]`, whose contract is asked of the built binary, so a build script cannot build its application; run `fsr build`",
        project.display()
      )));
    }
  }
  emit_from(app, options, crate::types::NPM_REGISTRY)
}

/// `emit` for `fsr build`: the `#[service]` contract is refreshed first,
/// building the crate and asking its binary when the kept answer is stale.
pub fn assemble(app: &Path, options: DevOptions) -> Result<Emitted, BuildError> {
  refresh_linked(app)?;
  emit_from(app, options, crate::types::NPM_REGISTRY)
}

/// Builds the Cargo project around `app` and asks its binary for the
/// `#[service]` contract, unless the project has none or the kept answer is
/// fresh. `Ok(true)` when it asked.
pub fn refresh_linked(app: &Path) -> Result<bool, BuildError> {
  let Some(project) = crate::linked::project_of(app) else { return Ok(false) };
  if crate::native::read(&project.join("src"))?.services.is_empty() || crate::linked::fresh(app, &project).is_some() {
    return Ok(false);
  }
  let built = cargo_build_in(&project)?;
  let executable = crate::linked::executable_of(&project, &built.executables)?;
  crate::linked::ask(app, &project, &executable)?;
  Ok(true)
}

/// `emit` with the declarations it lacks fetched from `registry`.
/// The report as `--verbose` asks for it.
pub fn print_report(report: &crate::Report, verbose: bool) {
  if verbose {
    print!("{}", report.verbose());
  } else {
    print!("{report}");
  }
}

pub(crate) fn emit_from(app: &Path, options: DevOptions, registry: &str) -> Result<Emitted, BuildError> {
  let mut app = App::open(app, options)?;
  app.production = production(&app.dir);
  let fetched = crate::types::fetch_missing_from(&app.dir, registry);
  let mut plugins = Plugins::new();
  let mut built = crate::build_with(&app.dir, &app.options.build, &mut plugins)?;
  let rest = (|| -> Result<(Vec<PathBuf>, Option<Checked>), BuildError> {
    let mut written = write(&app.dir, &built)?;
    if let Some((_, plan)) = built.files.iter().find(|(rel, _)| rel == crate::PLAN_FILE) {
      written.extend(crate::bodies::write(&app.dir, plan, app.production)?);
    }
    let missing = built.missing_declarations.clone();
    if !missing.is_empty() {
      let failure = match &fetched {
        Err(e) => format!(" ({e})"),
        Ok(_) => String::new(),
      };
      return Err(BuildError::Types(format!("no declarations for {}; run `fsr types`{failure}", missing.join(", "))));
    }
    // A terminal app has no browser half, so there is no bundle and no import map for one.
    let checked = if crate::is_terminal_app(&app.dir) { app.compile_with(|| Ok(()))? } else { app.compile(&built, &mut plugins)? };
    if let Some(checked) = &checked {
      if checked.errors() > 0 {
        let lines: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
        return Err(BuildError::Typecheck(format!("{}\n{}", checked.row(), lines.join("\n"))));
      }
    }
    for (rel, content) in built.refresh_assets() {
      let path = app.dir.join(&rel);
      std::fs::write(&path, content).map_err(|e| BuildError::Io(path.clone(), e))?;
      if !written.contains(&path) {
        written.push(path);
      }
    }
    report_derived(crate::assets::derive(&app.dir, &app.dir.join("dist"), &built.assets)?, app.options.verbose);
    Ok((written, checked))
  })();
  match rest {
    Ok((written, checked)) => Ok(Emitted { built, written, checked }),
    // The report is complete before the bundle runs and it holds the rows that
    // say why: a missing plugin is a `plugins` row here and an unresolvable
    // import there. Returning the error alone loses the half that names a fix.
    Err(e) => {
      print_report(&built.report, app.options.verbose);
      Err(e)
    }
  }
}

#[cfg(feature = "desktop")]
type Window = crate::desktop::Window;
#[cfg(not(feature = "desktop"))]
type Window = std::convert::Infallible;

/// Runs the loop until Ctrl-C or until its window closes under `--desktop`.
pub fn run(app: &Path, options: DevOptions) -> Result<(), BuildError> {
  #[cfg(feature = "terminal")]
  if options.terminal || crate::is_terminal_app(app) {
    return crate::terminal::run(app, &options.args);
  }
  #[cfg(not(feature = "terminal"))]
  if crate::is_terminal_app(app) {
    return Err(BuildError::Dev(format!("{}: the root page draws with Ink but this fsr is built without the `terminal` feature", app.display())));
  }
  #[cfg(feature = "desktop")]
  if options.desktop {
    let app = app.to_path_buf();
    let size = crate::desktop::size(&app);
    let grants = snapfire_fsr_host::ext::FileGrants::default();
    let (attended, handler) = crate::desktop::attended(&app, options.verbose)?.unzip();
    let diagnostics = crate::desktop::diag::Diagnostics::new(crate::window::dir(&app));
    return crate::desktop::run_diagnosed(&crate::desktop::name(&app), handler, Vec::new(), size, grants.clone(), diagnostics, move |window| watching(&app, options, Some((window, grants, attended))));
  }
  watching(app, options, None)
}

#[cfg(feature = "desktop")]
type Attended = crate::desktop::Attended;
#[cfg(not(feature = "desktop"))]
type Attended = std::convert::Infallible;

fn watching(app: &Path, options: DevOptions, window: Option<(Window, snapfire_fsr_host::ext::FileGrants, Option<Attended>)>) -> Result<(), BuildError> {
  crate::owned::watch();
  let grants = window.as_ref().map(|(_, grants, _)| grants.clone());
  #[cfg_attr(not(feature = "desktop"), allow(unused_mut))]
  let mut project = Project::open(app, options)?;
  let (tx, rx) = unbounded::<Msg>();
  #[cfg(feature = "desktop")]
  let mut _looks: Option<snapfire_fsr_host::window::Looks> = None;
  #[cfg(feature = "desktop")]
  if let Some((window, _, attended)) = window {
    let config = Config::read(&crate::serve::project_root(&project.shell().dir)).map_err(|e| BuildError::Dev(format!("dev: {e}")))?;
    let mut stop = tx.clone();
    window.on_close(move || {
      let _ = stop.send(Msg::Stop);
      crate::owned::stop();
    });
    match attended {
      Some(attended) => {
        println!("dev: the window is on {} and the server fsr dev starts answers it", crate::desktop::SCHEME_URL);
        project.attended = Some(attended);
      }
      None => {
        let looking = crate::desktop::Attended::new(None, false);
        _looks = Some(looking.relay(crate::desktop::address(&config.server.listen)?).looks());
        project.looked = Some(looking);
        window.open(crate::desktop::url(&config.server.listen, false)?);
      }
    }
  }
  #[cfg(not(feature = "desktop"))]
  let _ = window;
  let mut stop: UnboundedSyncSender<Msg> = tx.clone();
  ctrlc::set_handler(move || {
    let _ = stop.send(Msg::Stop);
    crate::owned::stop();
  })
  .map_err(|e| BuildError::Dev(format!("signal handler: {e}")))?;
  let mut fs = tx;
  let mut watcher = RecommendedWatcher::new(move |event| {
    let _ = fs.send(Msg::Fs(event));
  }, notify::Config::default())
  .map_err(|e| BuildError::Dev(format!("watcher: {e}")))?;
  let mut watching: HashSet<PathBuf> = HashSet::new();
  for app in project.apps.iter().filter(|app| !app.served) {
    watch(&mut watcher, &mut watching, app.dir.clone())?;
  }
  for path in project.watched() {
    watch(&mut watcher, &mut watching, path)?;
  }

  let mut server = Server::new(grants);
  #[cfg(feature = "desktop")]
  let attended = project.attended.is_some();
  #[cfg(not(feature = "desktop"))]
  let attended = false;
  #[cfg(unix)]
  if !attended {
    if let Ok(config) = Config::read(&crate::serve::project_root(&project.shell().dir)) {
      server.take_handoffs(&config.server.listen);
    }
  }
  #[cfg(not(unix))]
  let _ = attended;
  let mut told_types = String::new();
  let root = project.root();
  let sites: Vec<String> = project.apps[1..].iter().map(|app| app.dir.strip_prefix(&root).unwrap_or(&app.dir).display().to_string()).collect();
  let shell = project.shell().dir.display();
  match (&project.cargo, sites.is_empty()) {
    _ if project.mount.is_some() => println!("dev: watching {}, served under the shell at {shell} by the stock host; press Ctrl-C to stop", sites.join(", ")),
    (Some(cargo), true) => println!("dev: watching {shell} and the project at {}; press Ctrl-C to stop", cargo.display()),
    (Some(cargo), false) => println!("dev: watching {shell}, the sites {} and the project at {}; press Ctrl-C to stop", sites.join(", "), cargo.display()),
    (None, true) => println!("dev: watching {shell} and its configuration, served by the stock host; press Ctrl-C to stop"),
    (None, false) => println!("dev: watching {shell}, the sites {} and its configuration, served by the stock host; press Ctrl-C to stop", sites.join(", ")),
  }

  let mut tracked: Vec<Tracked> = project.apps.iter().map(Tracked::new).collect();
  let mut seen = Seen::default();
  let mut loops = Loops::default();
  let mut rewritten: HashSet<PathBuf> = HashSet::new();
  let mut want = Change::everything(project.apps.len());
  let mut declared: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
  let mut declared_watched: HashSet<PathBuf> = HashSet::new();
  let mut held: HashSet<PathBuf> = HashSet::new();
  let mut again = 0;
  loop {
    if want.any() {
      let mut restart = want.project || want.restart || server.child.is_none();
      let mut bundled = false;
      let mut reload = false;
      let mut failed = false;
      let mut refusals: Vec<String> = Vec::new();
      let mut rewrites = Rewrites::of(&want.counted);
      let programs = if want.quiet { Programs::default() } else { project.programs.clone() };
      if let Err(e) = rewrites.around(|| run_programs("before", &programs.before, &programs, &mut declared)) {
        if crate::owned::stopping() {
          return Ok(());
        }
        eprintln!("{e}");
        refusals.push(e.to_string());
        failed = true;
      }
      let mut built = None;
      if !failed && restart {
        match rewrites.around(|| project.cargo_build().and_then(|cargo| project.ask_linked(&cargo).map(|asked| (cargo, asked)))) {
          Ok((cargo, asked)) => {
            for path in &cargo.declared {
              watch(&mut watcher, &mut watching, path.clone())?;
            }
            if asked {
              for (state, sources) in tracked.iter().zip(want.apps.iter_mut()) {
                if !state.app.served {
                  sources.get_or_insert_with(Vec::new);
                }
              }
            }
            built = Some(cargo);
          }
          Err(e) => {
            if crate::owned::stopping() {
              return Ok(());
            }
            eprintln!("{e}");
            refusals.push(e.to_string());
            failed = true;
          }
        }
      }
      for (state, sources) in tracked.iter_mut().zip(want.apps.iter_mut()) {
        let Some(sources) = sources.take() else { continue };
        if state.app.served {
          continue;
        }
        if failed {
          state.pending.extend(sources);
          continue;
        }
        match state.rebuild(sources) {
          Ok(Rebuilt::Checked) => {}
          Ok(Rebuilt::Bundled { changed }) => {
            bundled = true;
            reload |= changed;
          }
          Err(e) => {
            if crate::owned::stopping() {
              return Ok(());
            }
            eprintln!("{e}");
            refusals.push(e.to_string());
            failed = true;
          }
        }
      }
      if !failed && reload && !restart {
        match project.shell().reload() {
          Ok(report) if project.verbose => print!("{report}"),
          Ok(_) => {}
          Err(e) => {
            println!("dev: reload refused ({e}); restarting");
            restart = true;
          }
        }
      }
      if !failed && restart && built.is_some() && again < LOOP_LIMIT {
        if !drain(&rx, &mut held) {
          return Ok(());
        }
        let inputs: Vec<PathBuf> = declared.values().flatten().cloned().collect();
        if project.classify(&seen.would_change(&held), &inputs).project {
          println!("dev: the project changed while cargo built; building again before restarting");
          again += 1;
          want = project.classify(&seen.changed(held.drain().collect()), &inputs);
          continue;
        }
      }
      again = 0;
      if !failed && restart {
        match built.take().map_or_else(|| rewrites.around(|| project.cargo_build()), Ok) {
          Ok(built) => {
            for path in built.declared {
              watch(&mut watcher, &mut watching, path)?;
            }
            let verifying = rewrites.watching();
            rewrites.around(|| {
              server.restart(&project, built.executable.as_deref());
              if verifying {
                server.await_answer(project.shell());
              }
            });
          }
          Err(e) => {
            if crate::owned::stopping() {
              return Ok(());
            }
            eprintln!("{e}");
            refusals.push(e.to_string());
            failed = true;
          }
        }
      } else if !failed && !reload && bundled {
        project.shell().notify_changed();
      }
      if !failed {
        if let Err(e) = rewrites.around(|| run_programs("after", &programs.after, &programs, &mut declared)) {
          if crate::owned::stopping() {
            return Ok(());
          }
          eprintln!("{e}");
          refusals.push(e.to_string());
          failed = true;
        }
      }
      rewritten = rewrites.rewritten;
      rewatch(&mut watcher, &mut watching, &mut declared_watched, declared.values().flatten())?;
      if failed {
        server.show_refusal(project.shell(), &refusals.join("\n\n"));
        println!("dev: waiting for changes");
      } else {
        let types = tracked.iter().map(|state| state.types.as_str()).filter(|types| !types.is_empty()).collect::<Vec<_>>().join("\n");
        if types != told_types || (restart && !types.is_empty()) {
          project.shell().notify_types(&types, restart);
          told_types = types;
        }
      }
    }
    let Some(batch) = collect(&rx, &mut server, project.shell(), std::mem::take(&mut held))? else {
      if project.verbose {
        println!("dev: stopping");
      }
      return Ok(());
    };
    if batch.restart {
      want = Change { apps: vec![None; project.apps.len()], restart: true, ..Change::default() };
      continue;
    }
    let changed = seen.changed(batch.paths);
    let inputs: Vec<PathBuf> = declared.values().flatten().cloned().collect();
    want = project.classify(&changed, &inputs);
    if !want.any() {
      continue;
    }
    let looping = loops.looping(&want.counted, &std::mem::take(&mut rewritten));
    if !looping.is_empty() {
      let (sources, dropped): (Vec<PathBuf>, Vec<PathBuf>) = looping.iter().cloned().partition(|path| {
        let alone = project.classify(std::slice::from_ref(path), &inputs);
        !alone.project && !alone.programs && alone.apps.iter().any(Option::is_some)
      });
      if !sources.is_empty() {
        eprintln!("dev: {} changed during each of the last {LOOP_LIMIT} builds, rewritten each time by a [build] program, the project's crate or the server it restarted; building the applications once without the [build] programs", describe(&root, &sources));
      }
      if !dropped.is_empty() {
        eprintln!("dev: {} changed during each of the last {LOOP_LIMIT} builds, rewritten each time by a [build] program, the project's crate or the server it restarted; it builds again on a change none of them made", describe(&root, &dropped));
      }
      let rest: Vec<PathBuf> = changed.iter().filter(|path| !looping.contains(path)).cloned().collect();
      let others = project.classify(&rest, &inputs);
      let quiet = !others.any();
      want = project.classify(&rest.iter().chain(&sources).cloned().collect::<Vec<_>>(), &inputs);
      want.quiet = quiet;
      if !want.any() {
        continue;
      }
    }
    if project.verbose {
      println!("dev: changed {}", describe(&root, &want.counted));
    }
  }
}

/// Up to a few of the changed paths, relative to the project, plus how many more there were.
fn describe(root: &Path, changed: &[PathBuf]) -> String {
  const SHOWN: usize = 6;
  let shown: Vec<String> = changed.iter().take(SHOWN).map(|path| path.strip_prefix(root).unwrap_or(path).display().to_string()).collect();
  match changed.len().saturating_sub(SHOWN) {
    0 => shown.join(", "),
    more => format!("{} and {more} more", shown.join(", ")),
  }
}

/// Watches a path once, recursively. Anything under a watched path is already covered and a
/// path that is not there yet is nothing to watch.
fn watch(watcher: &mut RecommendedWatcher, watching: &mut HashSet<PathBuf>, path: PathBuf) -> Result<bool, BuildError> {
  if !path.exists() || watching.iter().any(|root| path.starts_with(root)) {
    return Ok(false);
  }
  watcher
    .watch(&path, RecursiveMode::Recursive)
    .map_err(|e| BuildError::Dev(format!("watch {}: {e}", path.display())))?;
  watching.insert(path);
  Ok(true)
}

/// Makes the programs' declared inputs the watched set they add: watches each new one and stops
/// watching each that no program declares any more. `added` holds the paths watched for a
/// declaration alone, so a path the project watches anyway is never unwatched. A declared path
/// that does not exist yet is watched once a later run declares it again and it does.
fn rewatch<'a>(watcher: &mut RecommendedWatcher, watching: &mut HashSet<PathBuf>, added: &mut HashSet<PathBuf>, declared: impl Iterator<Item = &'a PathBuf>) -> Result<(), BuildError> {
  let wanted: HashSet<&PathBuf> = declared.collect();
  for gone in added.iter().filter(|path| !wanted.contains(path)).cloned().collect::<Vec<_>>() {
    let _ = watcher.unwatch(&gone);
    watching.remove(&gone);
    added.remove(&gone);
  }
  for path in wanted {
    if watch(watcher, watching, path.clone())? {
      added.insert(path.clone());
    }
  }
  Ok(())
}

/// What one cargo message says a build script reads, when it is a build script of the project
/// itself rather than of a dependency. Cargo writes the declarations beside the script's output
/// directory, so the message's `out_dir` is what leads to them.
fn inputs_of(cargo: &Path, message: &str) -> Vec<PathBuf> {
  let Ok(json) = serde_json::from_str::<serde_json::Value>(message) else { return Vec::new() };
  if json["reason"].as_str() != Some("build-script-executed") {
    return Vec::new();
  }
  // A dependency's build script reads files under the registry, which no edit ever touches. Only a
  // path source is the project's own.
  if !json["package_id"].as_str().is_some_and(|id| id.starts_with("path+")) {
    return Vec::new();
  }
  let Some(out_dir) = json["out_dir"].as_str() else { return Vec::new() };
  let Some(declarations) = Path::new(out_dir).parent().map(|dir| dir.join("output")) else { return Vec::new() };
  let Ok(text) = std::fs::read_to_string(declarations) else { return Vec::new() };
  text
    .lines()
    .filter_map(|line| line.strip_prefix("cargo:rerun-if-changed=").or_else(|| line.strip_prefix("cargo::rerun-if-changed=")))
    .map(|path| cargo.join(path))
    .collect()
}

/// A path dependency's sources, from one cargo message, since the binary is rebuilt from them too.
fn sources_of(message: &str) -> Vec<PathBuf> {
  let Ok(json) = serde_json::from_str::<serde_json::Value>(message) else { return Vec::new() };
  if json["reason"].as_str() != Some("compiler-artifact") || !json["package_id"].as_str().is_some_and(|id| id.starts_with("path+")) {
    return Vec::new();
  }
  let Some(manifest) = json["manifest_path"].as_str().map(Path::new) else { return Vec::new() };
  let Some(crate_dir) = manifest.parent() else { return Vec::new() };
  vec![crate_dir.join("src"), manifest.to_path_buf()]
}

/// Builds the Cargo project at `cargo` and returns what its build scripts declared they read and
/// the binary it produced. Cargo renders the diagnostics itself, so the JSON on stdout is the
/// artifact messages alone.
pub(crate) fn cargo_build_in(cargo: &Path) -> Result<CargoBuilt, BuildError> {
  let mut child = crate::owned::spawn(Command::new("cargo").args(["build", "--message-format=json-render-diagnostics"]).env(OWNS_BUILD, "1").current_dir(cargo).stdout(Stdio::piped()))
    .map_err(|e| BuildError::Dev(format!("cargo build: {e}")))?;
  let stdout = child.stdout.take().expect("a piped stdout");
  let mut built = CargoBuilt::default();
  let mut executables = Vec::new();
  for line in BufReader::new(stdout).lines().map_while(Result::ok) {
    built.declared.extend(inputs_of(cargo, &line));
    built.declared.extend(sources_of(&line));
    executables.extend(executable_of(&line));
  }
  let status = child.wait().map_err(|e| BuildError::Dev(format!("cargo build: {e}")))?;
  if !status.success() {
    return Err(BuildError::Dev(format!("cargo build exited with {status}")));
  }
  if let [executable] = executables.as_slice() {
    built.executable = Some(executable.clone());
  }
  built.executables = executables;
  Ok(built)
}

/// The binary one cargo message says the project's own package produced.
fn executable_of(message: &str) -> Option<PathBuf> {
  let json = serde_json::from_str::<serde_json::Value>(message).ok()?;
  if json["reason"].as_str() != Some("compiler-artifact") || !json["package_id"].as_str()?.starts_with("path+") {
    return None;
  }
  json["executable"].as_str().map(PathBuf::from)
}

/// The sources whose rewritten copy under the overlay differs from the last build's, each named by
/// the path the compiler knows it as. A build can rewrite a module no edit touched, so the overlay
/// is what says which ones the compiler has to read again. The compiler's own config joins them when
/// it changed: its `include` is the compiler's selection, and the held compiler starts over only for
/// a batch that names its config or a file outside that selection.
fn rewritten(app: &Path, before: Option<&[(String, String)]>, after: &[(String, String)]) -> Vec<PathBuf> {
  let config = |files: &[(String, String)]| files.iter().find(|(rel, _)| rel == BUILD_CONFIG).map(|(_, body)| body.clone());
  let reselected = before.is_some_and(|before| config(before) != config(after));
  let after = overlay(after);
  let before = before.map(overlay).unwrap_or_default();
  let gone = before.keys().filter(|rel| !after.contains_key(*rel));
  let differs = after.iter().filter(|(rel, body)| before.get(*rel) != Some(body)).map(|(rel, _)| rel);
  differs.chain(gone).map(|rel| app.join(rel)).chain(reselected.then(|| app.join(BUILD_CONFIG))).collect()
}

fn overlay(files: &[(String, String)]) -> HashMap<&str, &str> {
  files
    .iter()
    .filter_map(|(rel, body)| {
      let source = Path::new(rel).strip_prefix(BUNDLE_OVERLAY).ok()?;
      Some((source.to_str()?, body.as_str()))
    })
    .collect()
}

/// One line for what the derive pass wrote under `dist/`, when it wrote anything.
fn report_derived(derived: crate::assets::Derived, verbose: bool) {
  if verbose && !derived.written.is_empty() {
    println!("{:<9} {} files under dist/, {} already there", "derived", derived.written.len(), derived.kept);
  }
}

/// A type error is printed and the server keeps running: the bundle carries
/// no types, so what is served is what the sources say either way.
/// The type errors of a build, one per line, as the terminal shows them.
fn type_errors(checked: Option<&Checked>) -> String {
  let Some(checked) = checked else { return String::new() };
  checked.diagnostics.iter().filter(|d| d.is_error()).map(|d| d.to_string()).collect::<Vec<_>>().join("\n")
}

fn report_types(checked: Option<&Checked>, verbose: bool) {
  let Some(checked) = checked else { return };
  for diagnostic in &checked.diagnostics {
    eprintln!("{diagnostic}");
  }
  if verbose || !checked.diagnostics.is_empty() {
    println!("typecheck {}", checked.row());
  }
}

/// How many builds in a row each path started and a writer then rewrote. A writer is a `[build]`
/// program, the project's crate or the server it restarts. A path a writer rewrites on every build
/// keeps counting up; a path someone else changed, however often, starts its count over.
#[derive(Default)]
struct Loops(HashMap<PathBuf, u32>);

impl Loops {
  /// Counts `changed`, a batch, against `rewritten`, the paths that started the last build and a
  /// writer rewrote during it, and answers the paths that have now done so in [`LOOP_LIMIT`] builds in a row.
  fn looping(&mut self, changed: &[PathBuf], rewritten: &HashSet<PathBuf>) -> Vec<PathBuf> {
    self.0.retain(|path, _| changed.contains(path) && rewritten.contains(path));
    let mut looping = Vec::new();
    for path in changed.iter().filter(|path| rewritten.contains(*path)) {
      let count = self.0.entry(path.clone()).or_insert(0);
      *count += 1;
      if *count >= LOOP_LIMIT {
        looping.push(path.clone());
      }
    }
    looping
  }
}

/// Which of the paths that started a build a writer rewrote during it, read by hashing each one
/// before and after every writer step rather than from when its event arrived.
struct Rewrites {
  paths: Vec<PathBuf>,
  rewritten: HashSet<PathBuf>,
}

impl Rewrites {
  fn of(paths: &[PathBuf]) -> Self {
    Self { paths: paths.to_vec(), rewritten: HashSet::new() }
  }

  /// Whether any path is followed, so a step that costs time only for this can be skipped.
  fn watching(&self) -> bool {
    !self.paths.is_empty()
  }

  /// Runs one writer step and records which paths it left holding something else.
  fn around<T>(&mut self, step: impl FnOnce() -> T) -> T {
    let before: Vec<Option<u64>> = self.paths.iter().map(|path| content_hash(path)).collect();
    let out = step();
    for (path, hash) in self.paths.iter().zip(before) {
      if content_hash(path) != hash {
        self.rewritten.insert(path.clone());
      }
    }
    out
  }
}

fn content_hash(path: &Path) -> Option<u64> {
  let bytes = std::fs::read(path).ok()?;
  let mut hasher = std::collections::hash_map::DefaultHasher::new();
  bytes.hash(&mut hasher);
  Some(hasher.finish())
}

/// One batch of changed paths.
struct Batch {
  paths: Vec<PathBuf>,
  /// The server is to be started again with nothing changed.
  restart: bool,
}

/// Moves into `held` whatever events are queued and, when there were any, the rest of their burst
/// until the filesystem has been quiet for `SETTLE`. `false` on a stop signal or once the watcher
/// has hung up.
fn drain(rx: &UnboundedSyncReceiver<Msg>, held: &mut HashSet<PathBuf>) -> bool {
  let mut any = false;
  loop {
    match rx.try_recv() {
      Ok(Msg::Fs(event)) => {
        absorb(event, held);
        any = true;
      }
      Ok(Msg::Stop) | Err(TryRecvError::Disconnected) => return false,
      Err(TryRecvError::Empty) => break,
    }
  }
  while any {
    match rx.recv_timeout(SETTLE) {
      Ok(Msg::Fs(event)) => absorb(event, held),
      Ok(Msg::Stop) | Err(RecvErrorTimeout::Disconnected) => return false,
      Err(RecvErrorTimeout::Timeout) => break,
    }
  }
  true
}

/// Takes `held` and whatever is already queued, else blocks for the first event, polling the server
/// meanwhile, then keeps draining until the filesystem has been quiet for `SETTLE`. `None` on a
/// stop signal or once the watcher has hung up.
fn collect(rx: &UnboundedSyncReceiver<Msg>, server: &mut Server, shell: &App, held: HashSet<PathBuf>) -> Result<Option<Batch>, BuildError> {
  let mut paths = held;
  loop {
    match rx.try_recv() {
      Ok(Msg::Fs(event)) => absorb(event, &mut paths),
      Ok(Msg::Stop) | Err(TryRecvError::Disconnected) => return Ok(None),
      Err(TryRecvError::Empty) => break,
    }
  }
  while paths.is_empty() {
    match rx.recv_timeout(POLL) {
      Ok(Msg::Fs(event)) => absorb(event, &mut paths),
      Ok(Msg::Stop) | Err(RecvErrorTimeout::Disconnected) => return Ok(None),
      Err(RecvErrorTimeout::Timeout) => {
        if server.poll()? {
          return Ok(Some(Batch { paths: Vec::new(), restart: true }));
        }
        if let Some(message) = server.exited.take() {
          server.show_refusal(shell, &message);
        }
      }
    }
  }
  loop {
    match rx.recv_timeout(SETTLE) {
      Ok(Msg::Fs(event)) => absorb(event, &mut paths),
      Ok(Msg::Stop) | Err(RecvErrorTimeout::Disconnected) => return Ok(None),
      Err(RecvErrorTimeout::Timeout) => break,
    }
  }
  Ok(Some(Batch { paths: paths.into_iter().collect(), restart: false }))
}

fn absorb(event: notify::Result<notify::Event>, paths: &mut HashSet<PathBuf>) {
  match event {
    Ok(event) => paths.extend(event.paths),
    Err(e) => eprintln!("dev: watch error: {e}"),
  }
}

/// The `[build] before` and `after` projects of one application, resolved against its project
/// root, with the root they run from and the application they are told about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Programs {
  pub root: PathBuf,
  pub app: PathBuf,
  pub before: Vec<PathBuf>,
  pub after: Vec<PathBuf>,
  /// `--verbose`: each program's `before` or `after` row is printed before it runs.
  pub verbose: bool,
}

/// `[build] before` and `after` of the configuration beside `app`; both empty when there is no
/// `[build]` section. The root and the application are absolute, since a program runs from the
/// root and a relative `app` names a path from where `fsr` ran.
pub fn programs_of(app: &Path) -> Programs {
  let root = crate::serve::project_root(app);
  let app = &app.canonicalize().unwrap_or_else(|_| app.to_path_buf());
  let Some(build) = crate::config_beside(app).and_then(|config| config.build) else { return Programs { root, app: app.to_path_buf(), ..Programs::default() } };
  Programs {
    before: build.before.iter().map(|project| root.join(project)).collect(),
    after: build.after.iter().map(|project| root.join(project)).collect(),
    root,
    app: app.to_path_buf(),
    verbose: false,
  }
}

/// The line a program prints to declare a path it reads, relative to `FSR_ROOT` or absolute.
pub const DECLARE: &str = "fsr:watch=";

/// Runs each of `projects`, the `[build] <key>` list of `programs`, with [`run_program`] in order,
/// stopping at the first that fails. Each that succeeds replaces what it declared in `declared`;
/// one that fails keeps what it declared last.
pub fn run_programs(key: &str, projects: &[PathBuf], programs: &Programs, declared: &mut BTreeMap<PathBuf, Vec<PathBuf>>) -> Result<(), BuildError> {
  for project in projects {
    if programs.verbose {
      println!("{key:<9} {}", project.strip_prefix(&programs.root).unwrap_or(project).display());
    }
    let inputs = run_program(&programs.root, key, project, &programs.app)?;
    declared.insert(project.clone(), inputs);
  }
  Ok(())
}

/// Builds `project`, named in `[build] <key>`, and runs its binary to completion from `root`,
/// with `FSR_ROOT` and `FSR_APP` naming the project and the application. The build runs with
/// [`OWNS_BUILD`] set, since `fsr` builds the application itself. Returns the paths the program
/// declared with [`DECLARE`] lines, which are not printed; every other line is.
pub fn run_program(root: &Path, key: &str, project: &Path, app: &Path) -> Result<Vec<PathBuf>, BuildError> {
  let shown = project.strip_prefix(root).unwrap_or(project).display().to_string();
  let fail = |why: String| BuildError::Dev(format!("[build] {key} {shown}: {why}"));
  if !project.join("Cargo.toml").is_file() {
    return Err(fail("no Cargo.toml there".to_owned()));
  }
  let mut child = crate::owned::spawn(Command::new("cargo").args(["build", "--message-format=json-render-diagnostics"]).env(OWNS_BUILD, "1").current_dir(project).stdout(Stdio::piped()))
    .map_err(|e| fail(format!("cargo build: {e}")))?;
  let stdout = child.stdout.take().expect("a piped stdout");
  let executables: Vec<PathBuf> = BufReader::new(stdout).lines().map_while(Result::ok).filter_map(|line| executable_of(&line)).collect();
  let status = child.wait().map_err(|e| fail(format!("cargo build: {e}")))?;
  if !status.success() {
    return Err(fail(format!("cargo build exited with {status}")));
  }
  let [executable] = executables.as_slice() else {
    return Err(fail(format!("cargo build made {} binaries; a program is one", executables.len())));
  };
  let mut child = crate::owned::spawn(Command::new(executable).current_dir(root).env("FSR_ROOT", root).env("FSR_APP", app).stdout(Stdio::piped()))
    .map_err(|e| fail(format!("{}: {e}", executable.display())))?;
  let mut stdout = BufReader::new(child.stdout.take().expect("a piped stdout"));
  let mut inputs = Vec::new();
  let mut line = Vec::new();
  while stdout.read_until(b'\n', &mut line).map_err(|e| fail(format!("reading its output: {e}")))? > 0 {
    let text = String::from_utf8_lossy(&line);
    match declared_input(root, text.trim_end_matches(['\n', '\r'])) {
      Some(input) => inputs.push(input),
      None => print!("{text}"),
    }
    line.clear();
  }
  let status = child.wait().map_err(|e| fail(format!("{}: {e}", executable.display())))?;
  if !status.success() {
    return Err(fail(format!("exited with {status}")));
  }
  Ok(inputs)
}

/// The path a [`DECLARE`] line names, resolved against `root`.
fn declared_input(root: &Path, line: &str) -> Option<PathBuf> {
  let path = line.strip_prefix(DECLARE)?.trim();
  (!path.is_empty()).then(|| root.join(path))
}

#[cfg(test)]
mod tests {
  #[test]
  fn a_path_no_writer_rewrote_is_never_taken_for_a_loop_however_often_it_changes() {
    let mut loops = Loops::default();
    let edit = PathBuf::from("app/src/edit.ts");
    for _ in 0..5 {
      assert!(loops.looping(&[edit.clone()], &HashSet::new()).is_empty());
    }
  }

  #[test]
  fn a_path_a_writer_rewrote_in_each_of_the_last_builds_is_set_aside_alone() {
    let mut loops = Loops::default();
    let stamp = PathBuf::from("app/src/stamp.ts");
    let edit = PathBuf::from("app/src/edit.ts");
    let by_writer: HashSet<PathBuf> = [stamp.clone()].into();
    for _ in 0..2 {
      assert!(loops.looping(&[stamp.clone(), edit.clone()], &by_writer).is_empty());
    }
    assert_eq!(loops.looping(&[stamp.clone(), edit.clone()], &by_writer), [stamp.clone()], "only the path the writer rewrote is set aside");
    assert!(loops.looping(&[stamp.clone()], &HashSet::new()).is_empty(), "a change no writer made starts the count over");
    assert!(loops.looping(&[stamp.clone()], &by_writer).is_empty());
  }

  #[test]
  fn a_step_that_changes_a_followed_path_is_seen_and_one_that_does_not_is_not() {
    let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-rewrites-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.ts"), dir.join("b.ts"));
    std::fs::write(&a, "one").unwrap();
    std::fs::write(&b, "one").unwrap();
    let mut rewrites = Rewrites::of(&[a.clone(), b.clone()]);
    rewrites.around(|| std::fs::write(&a, "two").unwrap());
    rewrites.around(|| std::fs::write(&b, "one").unwrap());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(rewrites.rewritten, [a].into());
  }

  use super::*;

  fn app(dir: &Path) -> App {
    App { dir: dir.to_path_buf(), layout: Layout::default(), snapfirec: PathBuf::from("snapfirec"), options: DevOptions::default(), production: false, served: false }
  }

  fn scaffold(tag: &str, server: &str) -> PathBuf {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-dev-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::new::create(&root, crate::new::NewOptions { fetch: false, ..crate::new::NewOptions::default() }).unwrap();
    let config = root.join("config/fsr.common.toml");
    let text = std::fs::read_to_string(&config).unwrap().replacen("[server]\n", &format!("[server]\n{server}"), 1);
    std::fs::write(&config, text).unwrap();
    std::fs::remove_file(root.join("config/fsr.development.toml")).unwrap();
    root
  }

  /// A stand-in for snapfirec that announces the protocol, prints a progress line, writes `error` to stderr and fails its first build.
  fn failing_compiler(dir: &Path, error: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("snapfirec");
    let script = format!(
      "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo \"snapfirec 99.0.0\"; exit 0; fi\necho \"{}\"\necho \"compiled 3 modules\"\necho \"{error}\" >&2\necho \"{FAILED}\"\ncat > /dev/null\n",
      protocol::hello()
    );
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
  }

  #[test]
  fn a_compiler_that_refuses_an_argument_is_named_with_what_it_wrote() {
    use std::os::unix::fs::PermissionsExt;
    let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-dev-refusing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let compiler = dir.join("snapfirec");
    std::fs::write(&compiler, "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo \"snapfirec 99.0.0\"; exit 0; fi\necho \"error: unexpected argument '--locale-from' found\" >&2\nexit 2\n").unwrap();
    std::fs::set_permissions(&compiler, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut plugins = Plugins::new();
    let error = match Driven::spawn(Command::new(&compiler), &compiler, &mut |_: &[String]| Ok(()), &mut plugins, true) {
      Err(e) => e.to_string(),
      Ok(_) => panic!("the compiler refused its arguments"),
    };
    assert!(error.contains("unexpected argument '--locale-from'") && !error.contains("asset map"), "{error}");
    let _ = std::fs::remove_dir_all(&dir);
  }

  /// DEFECTS 1.212.
  #[test]
  fn the_compiler_restarts_when_what_it_is_started_with_changes() {
    use std::os::unix::fs::PermissionsExt;
    let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-dev-restarts-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("generated")).unwrap();
    let starts = dir.join("starts.log");
    let compiler = dir.join("snapfirec");
    let script = format!(
      "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo \"snapfirec 99.0.0\"; exit 0; fi\necho \"$*\" >> {}\necho \"{}\"\necho \"{REBUILT}\"\nwhile read line; do if [ -z \"$line\" ]; then echo \"{REBUILT}\"; fi; done\n",
      starts.display(),
      protocol::hello()
    );
    std::fs::write(&compiler, script).unwrap();
    std::fs::set_permissions(&compiler, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut app = app(&dir);
    app.snapfirec = compiler;
    let mut plugins = Plugins::new();
    let mut bundler = Bundler::default();
    bundler.bundle(&app, &[], &mut |_: &[String]| Ok(()), &mut plugins).unwrap();
    bundler.bundle(&app, &[], &mut |_: &[String]| Ok(()), &mut plugins).unwrap();
    std::fs::write(dir.join(crate::tailwind::CLASSES_FILE), "w-56\n").unwrap();
    bundler.bundle(&app, &[], &mut |_: &[String]| Ok(()), &mut plugins).unwrap();
    let started: Vec<String> = std::fs::read_to_string(&starts).unwrap().lines().map(str::to_owned).collect();
    assert_eq!(started.len(), 2, "one start, a rebuild with nothing changed, then a start for the classes file: {started:?}");
    assert!(!started[0].contains("--tailwind-classes") && started[1].contains("--tailwind-classes generated/tailwind.classes"), "{started:?}");
    let _ = std::fs::remove_dir_all(&dir);
  }

  /// DEFECTS 1.168.
  #[test]
  fn a_failed_build_names_what_the_compiler_wrote_to_stderr() {
    let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-dev-failing-{}", std::process::id()));
    let compiler = failing_compiler(&dir, "snapfirec-vue is not installed");
    let mut plugins = Plugins::new();
    let error = match Driven::spawn(Command::new(&compiler), &compiler, &mut |_: &[String]| Ok(()), &mut plugins, true) {
      Err(e) => e.to_string(),
      Ok(_) => panic!("the build failed"),
    };
    assert!(error.contains("snapfirec-vue is not installed"), "{error}");
    assert!(!error.contains("compiled 3 modules"), "progress is not the cause: {error}");
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn a_compiler_that_exits_before_its_first_build_is_named_with_what_it_wrote() {
    use std::os::unix::fs::PermissionsExt;
    let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-dev-exits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let compiler = dir.join("snapfirec");
    let script = format!("#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo \"snapfirec 99.0.0\"; exit 0; fi\necho \"{}\"\necho \"Error: Failed to read importmap.json\" >&2\nexit 1\n", protocol::hello());
    std::fs::write(&compiler, script).unwrap();
    std::fs::set_permissions(&compiler, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut plugins = Plugins::new();
    let error = match Driven::spawn(Command::new(&compiler), &compiler, &mut |_: &[String]| Ok(()), &mut plugins, true) {
      Err(e) => e.to_string(),
      Ok(_) => panic!("the compiler exited"),
    };
    assert!(error.contains("before its first build") && error.contains("Failed to read importmap.json"), "{error}");
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn a_build_is_for_production_unless_server_dev_is_written_true() {
    for (tag, server, expected) in [("false", "dev = false\n", true), ("true", "dev = true\n", false), ("unwritten", "", true)] {
      let root = scaffold(tag, server);
      assert_eq!(production(&root.join("app")), expected, "server.dev {tag}");
      std::fs::remove_dir_all(&root).unwrap();
    }
  }

  fn args(app: &App) -> Vec<String> {
    app.compiler().get_args().map(|a| a.to_string_lossy().into_owned()).collect()
  }

  #[test]
  fn the_compiler_checks_imports_against_the_map_the_host_serves() {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-dev-served-map-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("importmap.json"), r#"{"imports":{"react":"/v/react.js"}}"#).unwrap();
    let args = args(&app(&root));
    let at = args.iter().position(|a| a == "--import-map").expect("--import-map is passed");
    let map = std::fs::read_to_string(root.join(&args[at + 1])).unwrap();
    assert!(map.contains("\"@snapfire/fsr/client/intl\"") && map.contains("\"react\""), "{map}");
    assert!(map.contains("\"@snapfire/fsr/desktop\""), "a page built for a desktop window compiles: {map}");
    std::fs::remove_dir_all(&root).unwrap();
  }

  #[test]
  fn a_bundle_importing_another_client_module_is_a_change_the_host_reloads_for() {
    let dist = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-dev-bundled-{}", std::process::id()));
    std::fs::create_dir_all(&dist).unwrap();
    let facts = |externals: &str| std::fs::write(dist.join(".snapfire-build.json"), format!(r#"{{"outputs":["b.css","a.css","x.js"],"externals":{externals}}}"#)).unwrap();
    facts(r#"["@snapfire/fsr/client"]"#);
    let before = bundled(&dist);
    assert_eq!(before.sheets, vec!["a.css".to_owned(), "b.css".to_owned()]);
    facts(r#"["@snapfire/fsr/desktop","@snapfire/fsr/client"]"#);
    let after = bundled(&dist);
    assert_eq!(after.externals, vec!["@snapfire/fsr/client".to_owned(), "@snapfire/fsr/desktop".to_owned()]);
    assert_ne!(before, after);
    std::fs::remove_dir_all(&dist).unwrap();
  }

  #[test]
  fn an_app_serving_its_own_client_compiles_against_its_own_map() {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-dev-own-client-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("app")).unwrap();
    std::fs::create_dir_all(root.join("config")).unwrap();
    std::fs::write(root.join("config/fsr.common.toml"), "[[static]]\nroute = \"/static/js/fsr\"\ndir = \"client\"\n").unwrap();
    std::fs::write(root.join("app/importmap.json"), r#"{"imports":{"react":"/v/react.js"}}"#).unwrap();
    let args = args(&app(&root.join("app")));
    let at = args.iter().position(|a| a == "--import-map").expect("--import-map is passed");
    let map = std::fs::read_to_string(root.join("app").join(&args[at + 1])).unwrap();
    assert!(!map.contains("@snapfire/fsr/client") && map.contains("\"react\""), "{map}");
    std::fs::remove_dir_all(&root).unwrap();
  }

  #[test]
  fn the_compiler_gives_a_formatter_written_without_a_locale_the_pages() {
    let args = args(&app(Path::new("/p/app")));
    let at = args.iter().position(|a| a == "--locale-from").expect("--locale-from is passed");
    assert_eq!(args[at + 1], "@snapfire/fsr/client/intl");
  }

  #[test]
  fn a_production_bundle_is_minified_and_any_other_is_not() {
    let mut built = app(Path::new("/p/app"));
    assert!(!args(&built).iter().any(|a| a == "--minify"));
    built.production = true;
    let args = args(&built);
    let at = args.iter().position(|a| a == "--minify").expect("--minify is passed");
    assert_eq!(args[at + 1], "compact");
  }

  #[test]
  fn a_vendor_tree_is_named_to_the_compiler_for_tailwind_and_none_is_not() {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-dev-vendor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    assert!(!args(&app(&root)).iter().any(|a| a == "--tailwind-vendor"), "no vendor directory, no flag");
    std::fs::create_dir_all(root.join("vendor")).unwrap();
    let args = args(&app(&root));
    let at = args.iter().position(|a| a == "--tailwind-vendor").expect("--tailwind-vendor is passed");
    assert_eq!(&args[at + 1..at + 4], ["vendor", "--tailwind-vendor-base", "/static/js/vendor"]);
    std::fs::remove_dir_all(&root).unwrap();
  }

  #[test]
  fn a_vendored_svelte_compiler_is_named_to_the_compiler() {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-dev-svelte-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("vendor")).unwrap();
    assert!(!args(&app(&root)).iter().any(|a| a == "--plugin-compiler"), "nothing vendored, no flag");
    std::fs::create_dir_all(root.join(".fsr/compilers/svelte/5.57.2")).unwrap();
    std::fs::write(root.join(".fsr/compilers/svelte/5.57.2/index.js"), "globalThis.svelte = {};\n").unwrap();
    std::fs::write(root.join("vendor/.fsr-vendor.json"), r#"{"packages":{"svelte":{"version":"5.57.2","published":true}}}"#).unwrap();
    let args = args(&app(&root));
    let at = args.iter().position(|a| a == "--plugin-compiler").expect("--plugin-compiler is passed");
    assert_eq!(args[at + 1], format!("svelte={}", root.join(".fsr/compilers/svelte/5.57.2/index.js").display()));
    std::fs::remove_dir_all(&root).unwrap();
  }

  fn project(shell: &Path) -> Project {
    Project { apps: vec![app(shell)], cargo: Some(shell.parent().unwrap().to_path_buf()), mount: None, programs: Programs::default(), verbose: false, #[cfg(feature = "desktop")] attended: None, #[cfg(feature = "desktop")] looked: None }
  }

  fn with_site(shell: &Path, site: &Path) -> Project {
    Project { apps: vec![app(shell), app(site)], cargo: Some(shell.parent().unwrap().to_path_buf()), mount: None, programs: Programs::default(), verbose: false, #[cfg(feature = "desktop")] attended: None, #[cfg(feature = "desktop")] looked: None }
  }

  #[cfg(feature = "desktop")]
  #[test]
  fn a_server_whose_window_the_dev_loop_holds_over_the_scheme_is_told_so_each_time_it_is_started() {
    let mut p = project(Path::new("/p/app"));
    let told = |project: &Project| project.host_command(Some(Path::new("/p/target/debug/app"))).get_envs().find(|(name, _)| *name == crate::desktop::ATTENDED).and_then(|(_, value)| value.map(|value| value.to_string_lossy().into_owned()));
    assert_eq!(told(&p), None, "a server for a window on loopback is told nothing");
    let attended = crate::desktop::Attended::new(Some(PathBuf::from("/p/app/.fsr/window-cookies.json")), true);
    p.attended = Some(attended.clone());
    assert_eq!(told(&p).and_then(|value| serde_json::from_str::<crate::desktop::Attended>(&value).ok()), Some(attended.clone()));
    assert_eq!(told(&p), Some(attended.environment()), "a server started again is told the same token and cookies");
  }

  #[cfg(feature = "desktop")]
  #[test]
  fn a_server_whose_window_loads_it_over_http_is_told_of_the_window_so_it_can_ask_for_a_look() {
    let mut p = project(Path::new("/p/app"));
    let told = |project: &Project| project.host_command(Some(Path::new("/p/target/debug/app"))).get_envs().find(|(name, _)| *name == crate::desktop::ATTENDED).and_then(|(_, value)| value.map(|value| value.to_string_lossy().into_owned()));
    let looking = crate::desktop::Attended::new(None, false);
    p.looked = Some(looking.clone());
    assert_eq!(told(&p), Some(looking.environment()));
    assert!(p.attended.is_none(), "the window still loads the server over HTTP, so the server keeps its handoffs");
  }

  #[test]
  fn generated_output_is_never_a_reason_to_rebuild() {
    let p = project(Path::new("/p/app"));
    let change = p.classify(&[PathBuf::from("/p/app/generated/plan.json"), PathBuf::from("/p/app/dist/src/main.js"), PathBuf::from("/p/app/types/react/index.d.ts"), PathBuf::from("/p/app/tsconfig.json"), PathBuf::from("/p/app/.fsr-dev")], &[]);
    assert!(!change.any());
  }

  #[test]
  fn a_test_source_is_its_application_s_change_since_the_typecheck_reads_it() {
    let p = project(Path::new("/p/app"));
    let tests = vec![PathBuf::from("/p/app/tests/cart/loader.test.ts"), PathBuf::from("/p/app/routes/cart/loader.test.ts")];
    let change = p.classify(&tests, &[]);
    assert_eq!(change.apps, vec![Some(tests)]);
    assert!(!change.project);
    assert!(test_source(Path::new("tests/cart/loader.test.ts")) && test_source(Path::new("tests/fixtures/cart.json")) && test_source(Path::new("routes/cart/loader.test.ts")));
    assert!(!test_source(Path::new("routes/cart/page.tsx")) && !test_source(Path::new("src/tests.ts")));
  }

  #[test]
  fn app_sources_and_project_sources_are_told_apart() {
    let p = project(Path::new("/p/app"));
    let change = p.classify(&[PathBuf::from("/p/app/routes/index/page.tsx")], &[]);
    assert!(change.apps[0].is_some() && !change.project);
    let change = p.classify(&[PathBuf::from("/p/src/main.rs"), PathBuf::from("/p/config/fsr.common.toml")], &[]);
    assert!(change.apps[0] == Some(Vec::new()) && change.project);
    let change = p.classify(&[PathBuf::from("/p/app/.fsr-something"), PathBuf::from("/p/app/importmap.json")], &[]);
    assert!(change.apps[0].is_some());
  }

  #[test]
  fn a_batch_names_only_the_paths_that_rebuild() {
    let p = project(Path::new("/p/app"));
    let change = p.classify(&[PathBuf::from("/p/app/dist/src/main.js"), PathBuf::from("/p/app/.fsr/bundle/routes/page.tsx"), PathBuf::from("/p/app/routes/index/page.tsx"), PathBuf::from("/p/config/fsr.common.toml")], &[]);
    assert_eq!(change.counted, vec![PathBuf::from("/p/app/routes/index/page.tsx"), PathBuf::from("/p/config/fsr.common.toml")]);
  }

  #[test]
  fn a_changed_source_is_named_for_the_compiler() {
    let p = project(Path::new("/p/app"));
    let change = p.classify(&[PathBuf::from("/p/app/routes/index/page.tsx"), PathBuf::from("/p/app/dist/src/main.js")], &[]);
    assert_eq!(change.apps[0], Some(vec![PathBuf::from("/p/app/routes/index/page.tsx")]));
  }

  #[test]
  fn a_site_source_is_the_site_s_change_and_its_output_is_nobody_s() {
    let p = with_site(Path::new("/p/app"), Path::new("/p/sites/learn/app"));
    let change = p.classify(&[PathBuf::from("/p/sites/learn/app/src/ui/Prose.tsx")], &[]);
    assert_eq!(change.apps, vec![None, Some(vec![PathBuf::from("/p/sites/learn/app/src/ui/Prose.tsx")])]);
    assert!(!change.project);
    let change = p.classify(&[PathBuf::from("/p/sites/learn/app/types/react/index.d.ts"), PathBuf::from("/p/sites/learn/app/generated/plan.sexp"), PathBuf::from("/p/sites/learn/app/dist/src/main.js")], &[]);
    assert!(!change.any());
    let change = p.classify(&[PathBuf::from("/p/sites/learn/content/010.md")], &[]);
    assert!(change.project && change.apps.iter().all(|a| *a == Some(Vec::new())));
  }

  #[test]
  fn a_path_a_program_declared_reruns_the_programs_and_rebuilds_nothing() {
    let p = project(Path::new("/p/app"));
    let declared = [PathBuf::from("/p/guide")];
    let change = p.classify(&[PathBuf::from("/p/guide/010.md")], &declared);
    assert!(change.programs && !change.project && change.apps.iter().all(Option::is_none));
    let change = p.classify(&[PathBuf::from("/p/guide/010.md")], &[]);
    assert!(change.project, "undeclared, it is the project's");
    let change = p.classify(&[PathBuf::from("/p/config/fsr.common.toml")], &[PathBuf::from("/p/config")]);
    assert!(change.project, "a path the project watches anyway rebuilds the project");
  }

  #[test]
  fn a_declaration_is_a_path_against_the_root_and_any_other_line_is_output() {
    assert_eq!(declared_input(Path::new("/p"), "fsr:watch=guide"), Some(PathBuf::from("/p/guide")));
    assert_eq!(declared_input(Path::new("/p"), "fsr:watch=/elsewhere/guide"), Some(PathBuf::from("/elsewhere/guide")));
    assert_eq!(declared_input(Path::new("/p"), "fsr:watch="), None);
    assert_eq!(declared_input(Path::new("/p"), "wrote site/index.html"), None);
  }

  #[test]
  fn a_configuration_change_rebuilds_every_application_whole() {
    let p = with_site(Path::new("/p/app"), Path::new("/p/sites/learn/app"));
    let change = p.classify(&[PathBuf::from("/p/config/fsr.common.toml")], &[]);
    assert!(change.project);
    assert_eq!(change.apps, vec![Some(Vec::new()), Some(Vec::new())], "every application, no source named, which is a whole build");
    let change = p.classify(&[PathBuf::from("/p/app/routes/page.tsx"), PathBuf::from("/p/config/fsr.production.toml")], &[]);
    assert_eq!(change.apps[0], Some(Vec::new()), "a source saved beside it does not narrow the build");
  }

  #[test]
  fn everything_touches_every_app_with_no_source_named() {
    let change = Change::everything(3);
    assert!(change.project);
    assert_eq!(change.apps, vec![Some(Vec::new()); 3]);
    assert!(!Change::default().any());
  }

  #[test]
  fn a_file_that_holds_what_it_held_is_not_a_change() {
    let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-seen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.ts");
    std::fs::write(&file, "one").unwrap();

    let mut seen = Seen::default();
    assert_eq!(seen.changed(vec![file.clone()]), vec![file.clone()]);
    std::fs::write(&file, "one").unwrap();
    assert!(seen.changed(vec![file.clone()]).is_empty());
    std::fs::write(&file, "two").unwrap();
    assert_eq!(seen.changed(vec![file.clone()]), vec![file.clone()]);
    assert!(seen.changed(vec![dir.clone()]).is_empty());
    std::fs::remove_file(&file).unwrap();
    assert_eq!(seen.changed(vec![file.clone()]), vec![file.clone()]);
    let never = dir.join("never.ts");
    assert_eq!(seen.changed(vec![never.clone()]), vec![never]);

    std::fs::remove_dir_all(&dir).unwrap();
  }

  #[test]
  fn a_change_is_described_relative_to_the_project_and_capped() {
    let root = Path::new("/p");
    let few = [PathBuf::from("/p/app/a.ts"), PathBuf::from("/elsewhere/b.ts")];
    assert_eq!(describe(root, &few), "app/a.ts, /elsewhere/b.ts");
    let many: Vec<PathBuf> = (0..8).map(|i| PathBuf::from(format!("/p/{i}.ts"))).collect();
    assert_eq!(describe(root, &many), "0.ts, 1.ts, 2.ts, 3.ts, 4.ts, 5.ts and 2 more");
  }

  fn overlay_file(rel: &str, body: &str) -> (String, String) {
    (format!("{BUNDLE_OVERLAY}/{rel}"), body.to_owned())
  }

  #[test]
  fn a_rewritten_module_is_named_by_its_source_path() {
    let app = Path::new("/p/app");
    let before = vec![overlay_file("src/a.ts", "one"), overlay_file("src/b.ts", "two"), overlay_file("src/c.ts", "three")];
    let after = vec![overlay_file("src/a.ts", "one"), overlay_file("src/b.ts", "changed")];
    let mut changed = rewritten(app, Some(&before), &after);
    changed.sort();
    assert_eq!(changed, vec![app.join("src/b.ts"), app.join("src/c.ts")]);
  }

  fn message(reason: &str, package: &str, out_dir: &Path) -> String {
    format!(r#"{{"reason":"{reason}","package_id":"{package}","out_dir":"{}"}}"#, out_dir.display())
  }

  #[test]
  fn a_path_dependency_is_watched_like_the_crate_itself() {
    let artifact = |id: &str, manifest: &str| serde_json::json!({ "reason": "compiler-artifact", "package_id": id, "manifest_path": manifest }).to_string();
    let sources = sources_of(&artifact("path+file:///p/query#beedrill_query@0.1.0", "/p/query/Cargo.toml"));
    assert_eq!(sources, vec![PathBuf::from("/p/query/src"), PathBuf::from("/p/query/Cargo.toml")]);
    assert!(sources_of(&artifact("registry+https://x#serde@1.0.0", "/registry/serde/Cargo.toml")).is_empty());
    assert!(sources_of(&serde_json::json!({ "reason": "build-script-executed", "package_id": "path+file:///p/query#q@0.1.0", "manifest_path": "/p/query/Cargo.toml" }).to_string()).is_empty());
    assert!(sources_of("not json at all").is_empty());
  }

  #[test]
  fn a_build_script_declares_what_the_watcher_has_to_watch() {
    let dir = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-declared-{}", std::process::id()));
    let out = dir.join("build/www-abc/out");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(
      dir.join("build/www-abc/output"),
      "cargo:rerun-if-changed=build.rs\ncargo::rerun-if-changed=/abs/sites/learn/content\ncargo:rustc-env=X=1\n",
    )
    .unwrap();

    let cargo = Path::new("/p");
    let declared = inputs_of(cargo, &message("build-script-executed", "path+file:///p#www@0.1.0", &out));
    assert_eq!(declared, vec![PathBuf::from("/p/build.rs"), PathBuf::from("/abs/sites/learn/content")]);

    assert!(inputs_of(cargo, &message("build-script-executed", "registry+https://x#serde@1.0.0", &out)).is_empty());
    assert!(inputs_of(cargo, &message("compiler-artifact", "path+file:///p#www@0.1.0", &out)).is_empty());
    assert!(inputs_of(cargo, "not json at all").is_empty());

    std::fs::remove_dir_all(&dir).unwrap();
  }

  #[test]
  fn the_binary_cargo_built_is_what_runs() {
    let own = r#"{"reason":"compiler-artifact","package_id":"path+file:///p#www@0.1.0","executable":"/p/target/debug/www"}"#;
    assert_eq!(executable_of(own), Some(PathBuf::from("/p/target/debug/www")));
    let lib = r#"{"reason":"compiler-artifact","package_id":"path+file:///p#www@0.1.0","executable":null}"#;
    assert_eq!(executable_of(lib), None);
    let dependency = r#"{"reason":"compiler-artifact","package_id":"registry+https://x#serde@1.0.0","executable":"/p/target/debug/build/serde"}"#;
    assert_eq!(executable_of(dependency), None);
    assert_eq!(executable_of(r#"{"reason":"build-script-executed","package_id":"path+file:///p#www@0.1.0"}"#), None);
  }

  #[test]
  fn a_regenerated_compiler_config_joins_the_batch_so_a_newly_imported_module_is_compiled() {
    let app = Path::new("/p/app");
    let config = |include: &str| ("tsconfig.build.json".to_owned(), format!(r#"{{"include":[{include}]}}"#));
    let before = vec![config(r#""src/a.ts""#), overlay_file("src/a.ts", "one")];
    let after = vec![config(r#""src/a.ts","src/b.ts""#), overlay_file("src/a.ts", "import './b.js'")];
    let mut changed = rewritten(app, Some(&before), &after);
    changed.sort();
    assert_eq!(changed, vec![app.join("src/a.ts"), app.join("tsconfig.build.json")]);
    let unchanged = vec![config(r#""src/a.ts""#), overlay_file("src/a.ts", "two")];
    assert_eq!(rewritten(app, Some(&before), &unchanged), vec![app.join("src/a.ts")], "the same selection is no reason to start over");
  }

  #[test]
  fn only_the_overlay_says_a_module_was_rewritten() {
    let app = Path::new("/p/app");
    let after = vec![("generated/plan.sexp".to_owned(), "(plan)".to_owned()), overlay_file("src/a.ts", "one")];
    assert_eq!(rewritten(app, None, &after), vec![app.join("src/a.ts")]);
  }

  /// The npm registry as `fsr types` reads it, holding `htmx.org` 2.0.4 alone, whose tarball carries `dist/htmx.d.ts`.
  /// A registry serving `htmx.org`; `@htmx/core` at 1.0.0, 1.2.0 and 2.0.0, `latest` 2.0.0; and `@htmx/ext`, typed only through `exports` and asking for `@htmx/core` at `~1.0.0`.
  fn npm_stub() -> String {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let pack = |files: &[(&str, String)]| {
      let mut tarball = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default()));
      for (path, text) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tarball.append_data(&mut header, format!("package/{path}"), text.as_bytes()).unwrap();
      }
      tarball.into_inner().unwrap().finish().unwrap()
    };
    let core = |version: &str| (version.to_owned(), serde_json::json!({ "name": "@htmx/core", "types": "index.d.ts" }), vec![("index.d.ts", format!("export declare const core: \"{version}\";\n"))]);
    let registry: Vec<(&str, &str, Vec<(String, serde_json::Value, Vec<(&str, String)>)>)> = vec![
      ("htmx.org", "2.0.4", vec![("2.0.4".to_owned(), serde_json::json!({ "name": "htmx.org", "types": "dist/htmx.d.ts" }), vec![("dist/htmx.d.ts", "export declare const version: string;\n".to_owned())])]),
      ("@htmx/core", "2.0.0", vec![core("1.0.0"), core("1.2.0"), core("2.0.0")]),
      (
        "@htmx/ext",
        "1.0.0",
        vec![(
          "1.0.0".to_owned(),
          serde_json::json!({ "name": "@htmx/ext", "exports": { ".": { "types": "./lib/index.d.ts", "default": "./lib/index.js" } }, "dependencies": { "@htmx/core": "~1.0.0" } }),
          vec![("lib/index.d.ts", "export * from '@htmx/core';\n".to_owned())],
        )],
      ),
    ];
    let mut routes: std::collections::HashMap<String, Vec<u8>> = std::collections::HashMap::new();
    for (name, latest, versions) in registry {
      let encoded = name.replace('/', "%2f");
      let listed: serde_json::Map<String, serde_json::Value> = versions.iter().map(|(v, _, _)| (v.clone(), serde_json::json!({}))).collect();
      routes.insert(format!("/{encoded}"), serde_json::json!({ "dist-tags": { "latest": latest }, "versions": listed }).to_string().into_bytes());
      for (version, manifest, files) in versions {
        let tarball = format!("/tgz/{encoded}-{version}.tgz");
        let mut doc = manifest.clone();
        doc["version"] = serde_json::Value::String(version.clone());
        doc["dist"] = serde_json::json!({ "tarball": format!("{host}{tarball}") });
        routes.insert(format!("/{encoded}/{version}"), doc.to_string().into_bytes());
        let mut packed = vec![("package.json", doc.to_string())];
        packed.extend(files);
        routes.insert(tarball, pack(&packed));
      }
    }
    std::thread::spawn(move || {
      for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let mut line = String::new();
        let mut reader = BufReader::new(&stream);
        if reader.read_line(&mut line).is_err() {
          continue;
        }
        loop {
          let mut header = String::new();
          if reader.read_line(&mut header).map(|n| n == 0).unwrap_or(true) || header == "\r\n" {
            break;
          }
        }
        let path = line.split(' ').nth(1).unwrap_or("").to_owned();
        let head = match routes.get(&path) {
          Some(body) => format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len()),
          None => "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_owned(),
        };
        let _ = stream.write_all(head.as_bytes());
        if let Some(body) = routes.get(&path) {
          let _ = stream.write_all(body);
        }
      }
    });
    host
  }

  /// A scaffold whose import map names `htmx.org`, built with no typecheck and a compiler that is not there, so the build stops at the bundle once the declarations are settled.
  fn htmx_app(tag: &str) -> (PathBuf, DevOptions) {
    let root = scaffold(tag, "");
    let app = root.join("app");
    let map = app.join("importmap.json");
    let mut json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&map).unwrap()).unwrap();
    json["imports"]["htmx.org"] = serde_json::Value::String("/static/js/vendor/htmx.org/htmx.mjs".to_owned());
    std::fs::write(&map, json.to_string()).unwrap();
    let mut options = DevOptions::beside(&app);
    options.typecheck.enabled = false;
    options.snapfirec = Some(root.join("no-snapfirec"));
    (app, options)
  }

  fn declares_htmx(app: &Path) -> bool {
    app.join("types/htmx.org/dist/htmx.d.ts").is_file() && crate::types::missing(app).unwrap().is_empty()
  }

  #[test]
  fn a_build_fetches_the_declarations_a_clean_checkout_lacks() {
    let (app, options) = htmx_app("fetch-clean");
    let _ = std::fs::remove_dir_all(app.join("types/htmx.org"));
    let result = emit_from(&app, options, &npm_stub());
    assert!(!matches!(&result, Err(BuildError::Types(_))), "{:?}", result.err());
    assert!(declares_htmx(&app), "the build fetched and recorded htmx.org");
  }

  /// A tree with the package directory committed and its entry missing.
  #[test]
  fn a_build_fetches_a_package_whose_directory_lacks_its_entry() {
    let (app, options) = htmx_app("fetch-entryless");
    std::fs::create_dir_all(app.join("types/htmx.org")).unwrap();
    std::fs::write(app.join("types/htmx.org/package.json"), r#"{"name":"htmx.org","types":"dist/htmx.d.ts"}"#).unwrap();
    let result = emit_from(&app, options, &npm_stub());
    assert!(!matches!(&result, Err(BuildError::Types(_))), "{:?}", result.err());
    assert!(declares_htmx(&app), "the build fetched htmx.org again");
  }

  /// `htmx.org`'s declarations kept from a fetch that did not follow what they import, as `vue`'s re-export of `@vue/runtime-dom` was before 0b1ccf9.
  fn keep_htmx_without_its_dependency(app: &Path) {
    keep_htmx_importing(app, &[("@htmx/core", "1")]);
  }

  /// `htmx.org`'s declarations kept, re-exporting each of `dependencies` at the range given, with none of them under `types/`.
  fn keep_htmx_importing(app: &Path, dependencies: &[(&str, &str)]) {
    let dir = app.join("types/htmx.org");
    std::fs::create_dir_all(dir.join("dist")).unwrap();
    let declared: serde_json::Map<String, serde_json::Value> = dependencies.iter().map(|(name, range)| ((*name).to_owned(), serde_json::Value::String((*range).to_owned()))).collect();
    std::fs::write(dir.join("package.json"), serde_json::json!({ "name": "htmx.org", "types": "dist/htmx.d.ts", "dependencies": declared }).to_string()).unwrap();
    std::fs::write(dir.join("dist/htmx.d.ts"), dependencies.iter().map(|(name, _)| format!("export * from '{name}';\n")).collect::<String>()).unwrap();
    let _ = std::fs::remove_dir_all(app.join("types/@htmx"));
    let mut manifest = crate::types::TypesManifest::read(app, &crate::layout::Layout::of(app).unwrap()).unwrap();
    manifest.packages.insert("htmx.org".to_owned(), crate::types::TypedPackage { version: "2.0.4".to_owned(), from: "htmx.org".to_owned(), entry: "dist/htmx.d.ts".to_owned(), ambient: false });
    manifest.write(app, &crate::layout::Layout::of(app).unwrap()).unwrap();
  }

  fn recorded(app: &Path, package: &str) -> Option<crate::types::TypedPackage> {
    crate::types::TypesManifest::read(app, &crate::layout::Layout::of(app).unwrap()).unwrap().packages.get(package).cloned()
  }

  /// `vue` 3.5.42 pins `@vue/runtime-dom` at 3.5.42 and was given 3.5.43, `latest`.
  #[test]
  fn a_build_fetches_a_dependency_at_the_range_its_dependent_declares() {
    let (app, options) = htmx_app("fetch-range");
    keep_htmx_importing(&app, &[("@htmx/core", "^1")]);
    let result = emit_from(&app, options, &npm_stub());
    assert!(!matches!(&result, Err(BuildError::Types(_))), "{:?}", result.err());
    assert_eq!(recorded(&app, "@htmx/core").map(|t| t.version), Some("1.2.0".to_owned()), "the highest ^1, not latest 2.0.0");
  }

  #[test]
  fn a_build_takes_the_highest_version_every_dependent_accepts() {
    let (app, options) = htmx_app("fetch-ranges");
    keep_htmx_importing(&app, &[("@htmx/core", "^1"), ("@htmx/ext", "1")]);
    let result = emit_from(&app, options, &npm_stub());
    assert!(!matches!(&result, Err(BuildError::Types(_))), "{:?}", result.err());
    assert_eq!(recorded(&app, "@htmx/core").map(|t| t.version), Some("1.0.0".to_owned()), "^1 from htmx.org and ~1.0.0 from @htmx/ext");
  }

  #[test]
  fn a_build_fetches_again_a_kept_dependency_its_dependent_does_not_accept() {
    let (app, options) = htmx_app("fetch-stale");
    keep_htmx_importing(&app, &[("@htmx/core", "^1")]);
    let core = app.join("types/@htmx/core");
    std::fs::create_dir_all(&core).unwrap();
    std::fs::write(core.join("package.json"), r#"{"name":"@htmx/core","version":"2.0.0","types":"index.d.ts"}"#).unwrap();
    std::fs::write(core.join("index.d.ts"), "export declare const core: \"2.0.0\";\n").unwrap();
    let layout = crate::layout::Layout::of(&app).unwrap();
    let mut manifest = crate::types::TypesManifest::read(&app, &layout).unwrap();
    manifest.packages.insert("@htmx/core".to_owned(), crate::types::TypedPackage { version: "2.0.0".to_owned(), from: "@htmx/core".to_owned(), entry: "index.d.ts".to_owned(), ambient: false });
    manifest.write(&app, &layout).unwrap();
    let result = emit_from(&app, options, &npm_stub());
    assert!(!matches!(&result, Err(BuildError::Types(_))), "{:?}", result.err());
    assert_eq!(recorded(&app, "@htmx/core").map(|t| t.version), Some("1.2.0".to_owned()));
    assert!(std::fs::read_to_string(core.join("index.d.ts")).unwrap().contains("1.2.0"));
  }

  #[test]
  fn a_range_no_version_meets_is_named_in_the_types_rows() {
    let (app, options) = htmx_app("fetch-unmet");
    keep_htmx_importing(&app, &[("@htmx/core", "^3")]);
    let result = emit_from(&app, options, &npm_stub());
    assert!(!matches!(&result, Err(BuildError::Types(_))), "{:?}", result.err());
    assert_eq!(recorded(&app, "@htmx/core").map(|t| t.version), Some("2.0.0".to_owned()), "latest, since nothing meets ^3");
    let rows = crate::types::status(&app).unwrap();
    assert!(rows.iter().any(|(package, row)| package == "@htmx/core" && row.contains("htmx.org asks ^3")), "{rows:?}");
  }

  /// `@babel/parser` 8 names its declarations only in `exports`.
  #[test]
  fn a_build_fetches_a_package_whose_types_only_exports_names() {
    let (app, options) = htmx_app("fetch-exports");
    keep_htmx_importing(&app, &[("@htmx/ext", "1")]);
    let result = emit_from(&app, options, &npm_stub());
    assert!(!matches!(&result, Err(BuildError::Types(_))), "{:?}", result.err());
    assert_eq!(recorded(&app, "@htmx/ext").map(|t| t.entry), Some("lib/index.d.ts".to_owned()));
    assert!(app.join("types/@htmx/core/index.d.ts").is_file(), "and what its declarations import");
  }

  #[cfg(feature = "terminal")]
  #[test]
  fn a_terminal_app_builds_without_an_import_map_or_a_bundle() {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-dev-{}-terminal-no-map", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let app = root.join("app");
    std::fs::create_dir_all(root.join("config")).unwrap();
    std::fs::write(root.join("config/fsr.common.toml"), "[app]\nruns = \"terminal\"\n").unwrap();
    std::fs::create_dir_all(app.join("routes")).unwrap();
    std::fs::write(app.join("routes/page.tsx"), "import { Text } from \"@snapfire/fsr/terminal/ink\";\n\nexport default function Page() {\n  return <Text>hi</Text>;\n}\n").unwrap();
    std::fs::create_dir_all(app.join("types/react")).unwrap();
    std::fs::write(app.join("types/react/package.json"), r#"{"name":"react","types":"index.d.ts"}"#).unwrap();
    std::fs::write(app.join("types/react/index.d.ts"), "export {};\n").unwrap();
    let layout = crate::layout::Layout::of(&app).unwrap();
    let mut manifest = crate::types::TypesManifest::read(&app, &layout).unwrap();
    manifest.packages.insert("react".to_owned(), crate::types::TypedPackage { version: "19.2.0".to_owned(), from: "react".to_owned(), entry: "index.d.ts".to_owned(), ambient: false });
    manifest.write(&app, &layout).unwrap();
    let mut options = DevOptions::beside(&app);
    options.typecheck.enabled = false;
    options.snapfirec = Some(root.join("no-snapfirec"));
    let result = emit_from(&app, options, &npm_stub());
    assert!(result.is_ok(), "{:?}", result.err());
    assert!(!app.join("dist").exists(), "a terminal app has no browser bundle");
    let _ = std::fs::remove_dir_all(&root);
  }

  #[test]
  fn a_build_fetches_what_the_declarations_it_keeps_import() {
    let (app, options) = htmx_app("fetch-dependency");
    keep_htmx_without_its_dependency(&app);
    let result = emit_from(&app, options, &npm_stub());
    assert!(!matches!(&result, Err(BuildError::Types(_))), "{:?}", result.err());
    assert!(app.join("types/@htmx/core/index.d.ts").is_file(), "the build fetched the package htmx.org's declarations re-export");
    assert_eq!(crate::types::missing(&app).unwrap(), Vec::<String>::new());
  }

  /// A package placed by hand has no manifest record to say where its declarations came from.
  #[test]
  fn a_build_fetches_what_an_unrecorded_packages_declarations_import() {
    let (app, options) = htmx_app("fetch-dependency-unrecorded");
    keep_htmx_without_its_dependency(&app);
    let layout = crate::layout::Layout::of(&app).unwrap();
    let mut manifest = crate::types::TypesManifest::read(&app, &layout).unwrap();
    manifest.packages.remove("htmx.org");
    manifest.write(&app, &layout).unwrap();
    std::fs::rename(app.join("types/htmx.org/dist/htmx.d.ts"), app.join("types/htmx.org/index.d.ts")).unwrap();
    let result = emit_from(&app, options, &npm_stub());
    assert!(!matches!(&result, Err(BuildError::Types(_))), "{:?}", result.err());
    assert!(app.join("types/@htmx/core/index.d.ts").is_file(), "the build fetched the package htmx.org's declarations re-export");
  }

  #[test]
  fn the_types_rows_name_a_dependency_a_kept_package_imports() {
    let (app, _) = htmx_app("status-dependency");
    keep_htmx_without_its_dependency(&app);
    let rows = crate::types::status(&app).unwrap();
    assert!(rows.iter().any(|(package, row)| package == "@htmx/core" && row.starts_with("missing")), "{rows:?}");
  }

  #[test]
  fn a_build_that_cannot_fetch_a_kept_packages_dependency_names_it() {
    let (app, options) = htmx_app("fetch-dependency-offline");
    keep_htmx_without_its_dependency(&app);
    match emit_from(&app, options, "http://127.0.0.1:1") {
      Err(BuildError::Types(message)) => assert!(message.contains("no declarations for @htmx/core; run `fsr types`"), "{message}"),
      other => panic!("the build went on to the typecheck: {:?}", other.err()),
    }
  }

  #[test]
  fn a_build_that_cannot_fetch_the_declarations_names_fsr_types_and_the_failure() {
    let (app, options) = htmx_app("fetch-offline");
    let _ = std::fs::remove_dir_all(app.join("types/htmx.org"));
    match emit_from(&app, options, "http://127.0.0.1:1") {
      Err(BuildError::Types(message)) => assert!(message.contains("no declarations for htmx.org; run `fsr types`") && message.contains("127.0.0.1:1"), "{message}"),
      other => panic!("{:?}", other.err()),
    }
  }

}

#[cfg(test)]
mod under_tests {
  use super::*;

  fn fresh(tag: &str) -> PathBuf {
    let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-under-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    root
  }

  /// A shell scaffold and a site scaffold linked into it, both with no fetch.
  fn shell_and_site(tag: &str) -> (PathBuf, PathBuf) {
    let shell = fresh(&format!("{tag}-shell"));
    crate::new::create(&shell, crate::new::NewOptions { fetch: false, shell: true, ..crate::new::NewOptions::default() }).unwrap();
    std::fs::create_dir_all(shell.join("app/generated")).unwrap();
    std::fs::write(shell.join("app/generated/shell.json"), r#"{"version":1}"#).unwrap();
    let site = fresh(&format!("{tag}-site"));
    crate::new::create(
      &site,
      crate::new::NewOptions { fetch: false, site: Some(crate::new::SiteScaffold { at: "/billing".to_owned(), name: Some("billing".to_owned()), into: Some(shell.clone()) }), ..crate::new::NewOptions::default() },
    )
    .unwrap();
    (shell, site)
  }

  #[test]
  fn a_site_finds_its_shell_through_the_contract_it_was_built_against_unless_told_to_run_alone() {
    let (shell, site) = shell_and_site("infer");
    let app = site.join("app");
    let found = shell_under(&app, &DevOptions::default()).unwrap().expect("the shell beside the contract");
    assert_eq!(found, shell.canonicalize().unwrap());
    let alone = DevOptions { alone: true, ..DevOptions::default() };
    assert_eq!(shell_under(&app, &alone).unwrap(), None);
    assert_eq!(shell_under(&shell.join("app"), &DevOptions::default()).unwrap(), None, "a shell is not under anything");
    let e = shell_under(&shell.join("app"), &DevOptions { under: Some(shell.clone()), ..DevOptions::default() }).unwrap_err().to_string();
    assert!(e.contains("is not a site"), "{e}");
  }

  #[test]
  fn under_takes_a_shells_root_or_its_app_directory_and_refuses_anything_else() {
    let (shell, site) = shell_and_site("given");
    let app = site.join("app");
    let by_root = shell_under(&app, &DevOptions { under: Some(shell.clone()), ..DevOptions::default() }).unwrap().unwrap();
    let by_app = shell_under(&app, &DevOptions { under: Some(shell.join("app")), ..DevOptions::default() }).unwrap().unwrap();
    assert_eq!(by_root, shell.canonicalize().unwrap());
    assert_eq!(by_app, by_root);
    let e = shell_under(&app, &DevOptions { under: Some(shell.join("app/importmap.json")), ..DevOptions::default() }).unwrap_err().to_string();
    assert!(e.contains("not a directory"), "{e}");
    let e = shell_under(&app, &DevOptions { under: Some(fresh("given-empty")), ..DevOptions::default() }).unwrap_err().to_string();
    assert!(e.contains("--under"), "{e}");
  }

  /// A site whose `[shell]` row names the shell scaffold packed at 1.0.0 and installed into `shells/`, with no `[site] shell`. Answers the site and the shell's package name.
  fn under_artifact(tag: &str) -> (PathBuf, String) {
    let (shell, site) = shell_and_site(tag);
    let packed = crate::sites::pack(&shell, "1.0.0", Some(&shell.parent().unwrap().to_path_buf())).unwrap();
    let config = site.join("config/fsr.common.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    let without: String = text.lines().filter(|line| !line.starts_with("shell = ")).map(|line| format!("{line}\n")).collect();
    let name = crate::sites::name_from(&shell.file_name().unwrap().to_string_lossy()).unwrap();
    std::fs::write(&config, format!("{without}\n[shell]\nartifact = \"{name}@1.0.0\"\nroot = \"shells\"\n")).unwrap();
    crate::sites::install(&site, &packed.out, None, None, true, None).unwrap();
    (site, name)
  }

  #[test]
  fn a_site_whose_shell_row_names_an_artifact_is_served_under_the_one_its_build_resolved() {
    let (site, name) = under_artifact("artifact");
    let found = shell_under(&site.join("app"), &DevOptions::default()).unwrap().expect("the installed shell");
    assert_eq!(found, site.join("shells").join(&name).join("1.0.0").canonicalize().unwrap());
  }

  #[test]
  fn a_shell_built_for_production_is_served_with_a_session_key_of_the_dev_loop_s_own() {
    let (site, _) = under_artifact("artifact-key");
    let project = Project::open(&site.join("app"), DevOptions::default()).unwrap();
    let command = project.server_command(None);
    let key = command.get_envs().find(|(name, _)| *name == SESSION_KEY_VAR).and_then(|(_, value)| value).map(|value| value.to_string_lossy().into_owned());
    assert!(key.is_some_and(|key| key.len() >= 32), "{:?}", command.get_envs().collect::<Vec<_>>());
    let (shell, site) = shell_and_site("checkout-key");
    let project = Project::open(&site.join("app"), DevOptions { under: Some(shell), ..DevOptions::default() }).unwrap();
    assert!(project.server_command(None).get_envs().all(|(name, _)| name != SESSION_KEY_VAR), "a development shell makes its own");
  }

  #[test]
  fn a_site_under_a_shell_runs_its_own_programs() {
    let (shell, site) = shell_and_site("programs");
    let config = site.join("config/fsr.common.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("{text}\n[build]\nbefore = [\"contents\"]\n")).unwrap();
    let project = Project::open(&site.join("app"), DevOptions { under: Some(shell.clone()), ..DevOptions::default() }).unwrap();
    let root = crate::serve::project_root(&site.join("app"));
    assert_eq!(project.programs.before, [root.join("contents")]);
    assert!(project.watched().contains(&root.join("contents/src")));
  }

  #[test]
  fn a_site_s_programs_run_from_the_site_and_are_told_the_site() {
    let (shell, site) = shell_and_site("programs-app");
    let app = site.join("app");
    let project = Project::open(&app, DevOptions { under: Some(shell.clone()), ..DevOptions::default() }).unwrap();
    assert_eq!(project.programs.root, crate::serve::project_root(&app));
    assert_eq!(project.programs.app, app.canonicalize().unwrap());
  }

  #[test]
  fn a_site_under_a_shell_is_the_one_app_built_and_the_shell_is_told_to_mount_it() {
    let (shell, site) = shell_and_site("project");
    let project = Project::open(&site.join("app"), DevOptions { under: Some(shell.clone()), ..DevOptions::default() }).unwrap();
    assert_eq!(project.apps.len(), 2);
    assert!(project.apps[0].served && !project.apps[1].served);
    assert_eq!(project.apps[0].dir, shell.join("app").canonicalize().unwrap());
    assert!(project.cargo.is_none());
    let args: Vec<String> = project.serve_args().iter().map(|a| a.to_string_lossy().into_owned()).collect();
    assert_eq!(args[0], "serve");
    assert_eq!(args[2], "--mount");
    assert_eq!(args[3], format!("billing={}", site.canonicalize().unwrap().display()));
    let change = project.classify(&[project.apps[0].dir.join("routes/page.tsx"), project.apps[1].dir.join("routes/page.tsx")], &[]);
    assert!(change.apps[0].is_none(), "nothing under a served shell is a change");
    assert!(change.apps[1].is_some() && !change.project);
  }
}

#[cfg(test)]
mod server_tests {
  use super::*;

  /// Polls until the child has been seen to exit, returning what `poll` said then.
  fn polled(command: &str) -> Result<bool, BuildError> {
    polled_on(Server::new(None), command).0
  }

  fn polled_on(mut server: Server, command: &str) -> (Result<bool, BuildError>, Server) {
    server.child = Some(Command::new(command).spawn().unwrap());
    for _ in 0..500 {
      let result = server.poll();
      if server.child.is_none() {
        return (result, server);
      }
      std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{command} did not exit");
  }

  #[test]
  fn an_app_that_exits_0_stops_dev() {
    let e = polled("true").expect_err("an exit 0 is an error");
    assert!(e.to_string().contains("exited 0") && e.to_string().contains("`[build] before` or `after`"), "{e}");
  }

  #[test]
  fn an_app_that_fails_waits_for_the_next_change() {
    assert!(!polled("false").expect("a failure is started again by the next change"));
  }

  #[test]
  fn an_app_that_fails_on_start_with_the_port_it_was_handed_starts_again_without_it() {
    let mut server = Server::new(None);
    *server.held.lock() = Some(std::net::TcpListener::bind("127.0.0.1:0").unwrap());
    server.given = Some(std::time::Instant::now());
    let (result, server) = polled_on(server, "false");
    assert!(result.unwrap(), "started again at once");
    assert!(server.held.lock().is_none(), "and without the port");
  }
}

