//! `fsr-desktop [--app <dir>] [--verbose] [<file>...]`: the stock host for an
//! application with no crate of its own, in a window, in production. The app
//! directory defaults to the deploy tree of the macOS app the binary runs
//! from, else `app` beside the binary. The files reach the page's
//! `onOpenFiles`.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use snapfire_fsr_desktop::{Desktop, launch_files};
use snapfire_fsr_host::config::{Config, packaged_tree};

const USAGE: &str = "usage: fsr-desktop [--app <dir>] [--verbose] [<file>...]";

fn main() -> ExitCode {
  let mut app: Option<PathBuf> = None;
  let mut verbose = false;
  let mut files: Vec<OsString> = Vec::new();
  let mut args = std::env::args_os().skip(1);
  while let Some(arg) = args.next() {
    match arg.to_str() {
      Some("--app") => match args.next() {
        Some(dir) => app = Some(PathBuf::from(dir)),
        None => return refused("--app needs a directory"),
      },
      Some("--verbose") => verbose = true,
      Some("--help" | "-h") => {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
      }
      _ => files.push(arg),
    }
  }
  if std::env::var_os("RELEASE_ENV").is_none() {
    // Single-threaded here: nothing else reads the environment yet.
    unsafe { std::env::set_var("RELEASE_ENV", "production") };
  }
  let exe = std::env::current_exe().ok();
  let app = app.or_else(|| exe.as_deref().and_then(packaged_tree).map(|tree| tree.join("app"))).unwrap_or_else(|| exe.as_deref().and_then(|exe| exe.parent()).map_or_else(|| PathBuf::from("app"), |dir| dir.join("app")));
  let root = snapfire_fsr_sites::serve::project_root(&app);
  let config = match Config::load(&root) {
    Ok(config) if config.dev() => return refused("server.dev is on: fsr-desktop opens an application in production, and `fsr dev --desktop` or `fsr serve --desktop` opens one in development"),
    Ok(config) => config,
    Err(e) => return refused(&e.to_string()),
  };
  let (host, _traces, _logging) = match snapfire_fsr_sites::serve::host_of(&app, true, &[]) {
    Ok(built) => built,
    Err(e) => return refused(&e.to_string()),
  };
  let host = Arc::new(host);
  print!("{}", host.report().brief());
  let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
    Ok(runtime) => runtime,
    Err(e) => return refused(&format!("runtime: {e}")),
  };
  {
    let _entered = runtime.enter();
    snapfire_fsr_sites::watch(host.clone(), root.clone(), snapfire_fsr_sites::poll_of(&config));
  }
  let desktop = Desktop::from_config(&config).files(launch_files(files)).log(verbose);
  println!("{} window on {} through the host in process, with no port", desktop.app_name(), snapfire_fsr_desktop::SCHEME_URL);
  match desktop.run_on(host, runtime.handle().clone()) {
    Ok(()) => ExitCode::SUCCESS,
    Err(e) => refused(&e.to_string()),
  }
}

fn refused(message: &str) -> ExitCode {
  eprintln!("fsr-desktop: {message}");
  ExitCode::from(2)
}
