//! `Desktop`: a host the application built itself, opened in a window from
//! its own `main`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use snapfire_fsr_host::Host;
use snapfire_fsr_host::config::{Config, DesktopCookies, DesktopFolder, Loader, packaged_tree};

use crate::{Error, launch_files, scheme};

/// A host in a window of its own, answering `app://localhost` in process
/// with no port, whatever `[desktop] serve` says.
#[derive(Debug, Clone)]
pub struct Desktop {
  name: String,
  cookies: Option<PathBuf>,
  files: Vec<PathBuf>,
  log: bool,
  /// `server.listen` when `[tools] http` is on: where `/__fsr/mcp` answers while the pages stay on the scheme.
  mcp: Option<String>,
  mcp_token: String,
  folders: Vec<DesktopFolder>,
  size: crate::WindowSize,
}

impl Desktop {
  /// The window `config`'s `[desktop]` section describes. The name is
  /// `[desktop] name`, else the macOS app's when running from one, else the
  /// project directory's. The cookies stay for the run. Under
  /// `cookies = "disk"` they stay in the application's data directory. The
  /// files are the ones this process's arguments name.
  pub fn from_config(config: &Config) -> Self {
    let section = config.desktop.clone().unwrap_or_default();
    let size = crate::WindowSize::from_section(&section);
    let name = section.name.filter(|name| !name.trim().is_empty()).unwrap_or_else(|| default_name(&config.root));
    let cookies = match section.cookies {
      DesktopCookies::Memory => None,
      DesktopCookies::Disk => crate::cookie_file(&name),
    };
    let mcp = config.tools.http.then(|| config.server.listen.clone());
    let mcp_token = config.tools.token.clone().unwrap_or_default();
    Self { name, cookies, files: launch_files(std::env::args_os().skip(1)), log: false, mcp, mcp_token, folders: section.folders, size }
  }

  /// The name the window's title and the application menu lead with.
  pub fn name(mut self, name: impl Into<String>) -> Self {
    self.name = name.into();
    self
  }

  /// The files the page's `onOpenFiles` receives first, in place of the arguments'.
  pub fn files(mut self, files: Vec<PathBuf>) -> Self {
    self.files = files;
    self
  }

  /// Prints a line per request to standard error.
  pub fn log(mut self, log: bool) -> Self {
    self.log = log;
    self
  }

  pub fn app_name(&self) -> &str {
    &self.name
  }

  /// The size `[desktop]` gives the window and its minimum.
  pub fn window_size(&self) -> crate::WindowSize {
    self.size
  }

  /// Where the window serves MCP over HTTP, `None` unless `[tools] http` is on.
  pub fn mcp_listen(&self) -> Option<&str> {
    self.mcp.as_deref()
  }

  /// Opens `host` in the window on this thread, which must be the main
  /// thread on macOS. Returns when the window closes. The host's requests
  /// run on a runtime of the window's own.
  pub fn run(self, host: Arc<Host>) -> Result<(), Error> {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| Error(format!("desktop: runtime: {e}")))?;
    self.run_on(host, runtime.handle().clone())
  }

  /// `run`, with the host's requests on `runtime`.
  pub fn run_on(self, host: Arc<Host>, runtime: tokio::runtime::Handle) -> Result<(), Error> {
    if let Some(listen) = &self.mcp {
      let kept = crate::data_dir_here(&self.name).map(|dir| dir.join(crate::PORT_FILE));
      let port = Arc::new(crate::AgentPort::new(listen, &self.mcp_token, kept));
      port.start(host.clone(), runtime.clone())?;
      crate::port::serve(port);
    }
    crate::agents::given(self.folders.clone());
    #[cfg(target_os = "macos")]
    crate::scripting::install(host.tools(), runtime.clone());
    let grants = host.file_grants();
    let handler = scheme(host, runtime, self.cookies, self.log);
    crate::run_sized(&self.name, Some(handler), self.files, self.size, grants, |window| {
      let (closed, waiting) = std::sync::mpsc::channel::<()>();
      window.on_close(move || {
        let _ = closed.send(());
      });
      let _ = waiting.recv();
      Ok::<(), Error>(())
    })
  }
}

fn default_name(root: &Path) -> String {
  packaged_name().unwrap_or_else(|| root.file_name().map_or_else(|| "fsr".to_owned(), |name| name.to_string_lossy().into_owned()))
}

/// The name of the macOS app this process runs from, `Notes` for `Notes.app`.
pub fn packaged_name() -> Option<String> {
  let exe = std::env::current_exe().ok()?;
  packaged_tree(&exe)?;
  exe.ancestors().nth(3).and_then(Path::file_stem).map(|stem| stem.to_string_lossy().into_owned())
}

/// Opens the macOS app this process runs from in its window, by its path. macOS answers with the running one when it is
/// already open. `false` for a process that is not packaged, when macOS refuses and when it has not answered `within`.
#[cfg(target_os = "macos")]
pub(crate) fn open_packaged(within: std::time::Duration) -> bool {
  use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
  use objc2_foundation::{NSError, NSString, NSURL};
  let Ok(exe) = std::env::current_exe() else { return false };
  if packaged_tree(&exe).is_none() {
    return false;
  }
  let Some(bundle) = exe.ancestors().nth(3).and_then(Path::to_str) else { return false };
  let (sent, answered) = std::sync::mpsc::channel();
  let done = block2::RcBlock::new(move |app: *mut NSRunningApplication, _: *mut NSError| {
    let _ = sent.send(!app.is_null());
  });
  let configuration = NSWorkspaceOpenConfiguration::configuration();
  configuration.setActivates(true);
  NSWorkspace::sharedWorkspace().openApplicationAtURL_configuration_completionHandler(&NSURL::fileURLWithPath(&NSString::from_str(bundle)), &configuration, Some(&done));
  answered.recv_timeout(within).unwrap_or(false)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn open_packaged(_: std::time::Duration) -> bool {
  false
}

/// The session key this machine keeps for one app with the configuration
/// file holding it as `[session] key`.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct MachineSession {
  pub file: PathBuf,
  pub key: String,
  /// The bearer token `/__fsr/mcp` takes as `[tools] token`, which an AI client reads from `file`.
  pub mcp_token: String,
}

/// The session key and the MCP token kept in `dir`'s `session.toml`, which is
/// written, readable by its owner alone, with a fresh value for whichever it lacks.
pub fn machine_session(dir: &Path) -> Result<MachineSession, Error> {
  let file = dir.join("session.toml");
  let text = std::fs::read_to_string(&file).unwrap_or_default();
  let held = |name: &str| {
    let prefix = format!("{name} = \"");
    text.lines().find_map(|line| line.trim().strip_prefix(prefix.as_str()).and_then(|rest| rest.strip_suffix('"')).map(str::to_owned)).filter(|v| !v.is_empty())
  };
  let (key, token) = (held("key"), held("token"));
  if let (Some(key), Some(mcp_token)) = (key.clone(), token.clone()) {
    return Ok(MachineSession { file, key, mcp_token });
  }
  let key = key.unwrap_or_else(snapfire_fsr_session::random_token);
  let mcp_token = token.unwrap_or_else(snapfire_fsr_session::random_token);
  let failed = |e: std::io::Error| Error(format!("desktop: session key: {}: {e}", file.display()));
  std::fs::create_dir_all(dir).map_err(failed)?;
  let mut options = std::fs::OpenOptions::new();
  options.write(true).create(true).truncate(true);
  #[cfg(unix)]
  std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
  let written = format!("[session]\nkey = \"{key}\"\n\n[tools]\ntoken = \"{mcp_token}\"\n");
  std::io::Write::write_all(&mut options.open(&file).map_err(failed)?, written.as_bytes()).map_err(failed)?;
  Ok(MachineSession { file, key, mcp_token })
}

/// The loader an application's `main` builds its host from:
/// `Loader::packaged_or(dev)`. Inside a macOS app it also reads the
/// `machine_session` file in the app's data directory, so sessions are
/// signed with this machine's own key over any the app shipped with, and
/// restores the kept folders and files, again whenever a tool is refused a path.
/// In the App Sandbox it also tells the tools what the app reaches and how it asks
/// the user for a folder, which offers an AI client the `folders` and `folders_request` tools.
pub fn loader(dev: impl AsRef<Path>) -> Result<Loader, Error> {
  let loader = Loader::packaged_or(dev);
  let Some(name) = packaged_name() else { return Ok(loader) };
  let dir = crate::data_dir_here(&name).ok_or_else(|| Error("desktop: no home directory to keep the session key in".to_owned()))?;
  let folders = crate::Folders::at(&dir);
  folders.restore();
  if crate::sandboxed() {
    let kept = folders.clone();
    snapfire_fsr_host::tools::reaches(move || crate::reached(crate::bridge::user_home().as_deref(), &kept));
    let (dir, name) = (dir.clone(), name.clone());
    snapfire_fsr_host::tools::asks(move |asked| Box::pin(crate::ask::ask(dir.clone(), name.clone(), asked)));
  }
  snapfire_fsr_host::tools::on_denied(move || {
    folders.restore();
  });
  Ok(loader.extra(machine_session(&dir)?.file))
}
