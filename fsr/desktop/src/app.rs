//! `Desktop`: a host the application built itself, opened in a window from
//! its own `main`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use snapfire_fsr_host::Host;
use snapfire_fsr_host::config::{Config, DesktopCookies, packaged_tree};

use crate::{Error, launch_files, scheme};

/// A host in a window of its own, answering `app://localhost` in process
/// with no port, whatever `[desktop] serve` says.
#[derive(Debug, Clone)]
pub struct Desktop {
  name: String,
  cookies: Option<PathBuf>,
  files: Vec<PathBuf>,
  log: bool,
}

impl Desktop {
  /// The window `config`'s `[desktop]` section describes. The name is
  /// `[desktop] name`, else the macOS app's when running from one, else the
  /// project directory's. The cookies stay for the run, or in the
  /// application's data directory under `cookies = "disk"`. The files are
  /// the ones this process's arguments name.
  pub fn from_config(config: &Config) -> Self {
    let section = config.desktop.clone().unwrap_or_default();
    let name = section.name.filter(|name| !name.trim().is_empty()).unwrap_or_else(|| default_name(&config.root));
    let cookies = match section.cookies {
      DesktopCookies::Memory => None,
      DesktopCookies::Disk => crate::cookie_file(&name),
    };
    Self { name, cookies, files: launch_files(std::env::args_os().skip(1)), log: false }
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

  /// Opens `host` in the window on this thread, which must be the main
  /// thread on macOS, and returns when the window closes. The host's
  /// requests run on a runtime of the window's own.
  pub fn run(self, host: Arc<Host>) -> Result<(), Error> {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| Error(format!("desktop: runtime: {e}")))?;
    self.run_on(host, runtime.handle().clone())
  }

  /// `run`, with the host's requests on `runtime`.
  pub fn run_on(self, host: Arc<Host>, runtime: tokio::runtime::Handle) -> Result<(), Error> {
    let handler = scheme(host, runtime, self.cookies, self.log);
    crate::run_opening(&self.name, Some(handler), self.files, |window| {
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
  let bundle = std::env::current_exe().ok().filter(|exe| packaged_tree(exe).is_some()).and_then(|exe| exe.ancestors().nth(3).and_then(Path::file_stem).map(|stem| stem.to_string_lossy().into_owned()));
  bundle.unwrap_or_else(|| root.file_name().map_or_else(|| "fsr".to_owned(), |name| name.to_string_lossy().into_owned()))
}
