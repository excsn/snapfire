//! `--desktop`: the window `snapfire_fsr_desktop` opens, and what the CLI
//! decides about it: the address a loopback window opens, the application's
//! name and what a scheme window takes away.

use std::net::{IpAddr, ToSocketAddrs};
use std::path::Path;

pub use snapfire_fsr_desktop::*;
use snapfire_fsr_host::config::Config;

use crate::BuildError;

/// What `fsr serve --desktop` binds when no `--listen` is given.
pub const LOOPBACK: &str = "127.0.0.1:0";

/// The URL a window opens for a host listening on `listen`. A wildcard
/// address opens on loopback; port 0 is refused, since the port is only
/// known once something binds it.
pub fn url(listen: &str, tls: bool) -> Result<String, BuildError> {
  let addr = listen.to_socket_addrs().ok().and_then(|mut addrs| addrs.next()).ok_or_else(|| BuildError::Serve(format!("desktop: {listen} is not an address a window can open")))?;
  if addr.port() == 0 {
    return Err(BuildError::Serve(format!("desktop: {listen} names port 0; give the server a fixed port to open it in a window")));
  }
  let host = match addr.ip() {
    IpAddr::V4(ip) if ip.is_unspecified() => "127.0.0.1",
    IpAddr::V6(ip) if ip.is_unspecified() => "[::1]",
    _ => listen.rsplit_once(':').map_or(listen, |(host, _)| host),
  };
  let scheme = if tls { "https" } else { "http" };
  Ok(format!("{scheme}://{host}:{}/", addr.port()))
}

/// The application's name: `[desktop] name`, else the project directory's.
pub fn name(app: &Path) -> String {
  let root = crate::serve::project_root(app);
  let configured = Config::load(&root).ok().and_then(|config| config.desktop).and_then(|desktop| desktop.name).filter(|name| !name.trim().is_empty());
  configured.unwrap_or_else(|| root.file_name().map_or_else(|| "fsr".to_owned(), |name| name.to_string_lossy().into_owned()))
}

/// The window's size and minimum from `[desktop]`, else 1280 by 800.
pub fn size(app: &Path) -> WindowSize {
  let root = crate::serve::project_root(app);
  Config::load(&root).ok().and_then(|config| config.desktop).map_or_else(WindowSize::default, |desktop| WindowSize::from_section(&desktop))
}

/// What `[desktop] serve = "scheme"` takes away from this application.
pub fn scheme_limits(manifest: &snapfire_fsr_plan::Manifest) -> Vec<String> {
  let mut limits: Vec<String> = crate::doctor::streaming_routes(manifest).iter().map(|pattern| format!("`{pattern}` has a loading boundary; it arrives whole once its loader finishes")).collect();
  limits.push("live topics, sockets and development refresh do not connect, since a scheme response cannot stream".to_owned());
  limits
}
