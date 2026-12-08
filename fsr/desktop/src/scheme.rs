//! Where a desktop application keeps its own files on this machine and what a scheme window is served by, which the host carries.

use std::path::{Path, PathBuf};

pub use snapfire_fsr_host::window::{ATTENDED, Attended, CookieJar, Handler, Relay, SCHEME_URL, followable, scheme, streams, to_host};

use crate::Platform;

/// The directory an application named `name` keeps its own files in.
pub fn data_dir(platform: Platform, name: &str, home: &Path, appdata: Option<&Path>, xdg_data: Option<&Path>) -> PathBuf {
  match platform {
    Platform::MacOs => home.join("Library/Application Support").join(name),
    Platform::Windows => appdata.map_or_else(|| home.join("AppData/Roaming"), Path::to_path_buf).join(name),
    Platform::Linux => xdg_data.map_or_else(|| home.join(".local/share"), Path::to_path_buf).join(name),
  }
}

/// The directory the application named `name` keeps its own files in on this machine.
pub fn data_dir_here(name: &str) -> Option<PathBuf> {
  let home = PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?);
  let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
  let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
  Some(data_dir(Platform::CURRENT, name, &home, appdata.as_deref(), xdg.as_deref()))
}

/// Where `[desktop] cookies = "disk"` keeps the jar on this machine.
pub fn cookie_file(name: &str) -> Option<PathBuf> {
  data_dir_here(name).map(|dir| dir.join("cookies.json"))
}
