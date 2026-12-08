//! `--desktop`: the window `snapfire_fsr_desktop` opens, and what the CLI
//! decides about it: the address a loopback window opens and the
//! application's name.

use std::net::{IpAddr, ToSocketAddrs};
use std::path::Path;

pub use snapfire_fsr_desktop::*;
use snapfire_fsr_host::config::Config;

use crate::BuildError;

/// What `fsr serve --desktop` binds when no `--listen` is given.
pub const LOOPBACK: &str = "127.0.0.1:0";

/// The address this machine reaches a host listening on `listen` at: loopback for a wildcard address. Port 0 is refused, since the port is only known once something binds it.
pub fn address(listen: &str) -> Result<String, BuildError> {
  url(listen, false).map(|url| url.trim_start_matches("http://").trim_end_matches('/').to_owned())
}

/// What the server `fsr dev --desktop` starts is told and what carries the window to it, when `[desktop] serve = "scheme"`: the window is then served over `app://` by that server, as a packaged app's is by its own host. The window's cookies outlive each server: they are kept under the app's `.fsr` directory and with `[desktop] cookies = "disk"` in the application's data directory.
pub fn attended(app: &Path, verbose: bool) -> Result<Option<(Attended, Handler)>, BuildError> {
  let root = crate::serve::project_root(app);
  let config = Config::load(&root).map_err(|e| BuildError::Dev(format!("dev: {e}")))?;
  let Some(desktop) = config.desktop.as_ref().filter(|desktop| desktop.serve == snapfire_fsr_host::config::DesktopServe::Scheme) else { return Ok(None) };
  let cookies = match desktop.cookies {
    snapfire_fsr_host::config::DesktopCookies::Disk => cookie_file(&name(app)),
    snapfire_fsr_host::config::DesktopCookies::Memory => None,
  };
  let cookies = cookies.unwrap_or_else(|| app.join(crate::FSR_DIR).join("window-cookies.json"));
  let told = Attended::new(Some(cookies), verbose);
  let handler = told.relay(address(&config.server.listen)?).handler();
  Ok(Some((told, handler)))
}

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
