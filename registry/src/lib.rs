//! The package registry a snapfire tool fetches from, with the login its user keeps for it.
//!
//! A token comes from the environment variable an application's configuration names, else from the user's `credentials.toml`, else there is none. It is sent only to the registry's own origin.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The public npm registry, which needs no login.
pub const PUBLIC: &str = "https://registry.npmjs.org";

/// The file a user keeps registry tokens in, under `$XDG_CONFIG_HOME/snapfire/`, else `~/.config/snapfire/`.
pub const CREDENTIALS: &str = "credentials.toml";

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
  #[error("{path}: {source}", path = .0.display(), source = .1)]
  Io(PathBuf, std::io::Error),
  #[error("{path}: {why}", path = .0.display(), why = .1)]
  Credentials(PathBuf, String),
  #[error("{path} can be read by others and it holds registry tokens; `chmod 600 {path}` keeps it yours", path = .0.display())]
  Exposed(PathBuf),
  #[error("`{0}` names the token for {1} and is not set")]
  Unset(String, String),
  #[error("{0}: {1}")]
  Http(String, String),
}

/// A registry and the token sent to it. `Debug` never prints the token.
#[derive(Clone, PartialEq, Eq)]
pub struct Registry {
  url: String,
  token: Option<String>,
}

impl std::fmt::Debug for Registry {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Registry").field("url", &self.url).field("token", &self.token.as_ref().map(|_| "<set>")).finish()
  }
}

impl Registry {
  /// [`PUBLIC`], with no token.
  pub fn public() -> Self {
    Self::at(PUBLIC)
  }

  /// The registry at `url`, with no token.
  pub fn at(url: &str) -> Self {
    Self { url: url.trim_end_matches('/').to_owned(), token: None }
  }

  /// The registry at `url` with its token: the value of `token_env` when that names a variable, else the entry for `url` in the user's [`credentials_path`], else none.
  pub fn with_login(url: &str, token_env: Option<&str>) -> Result<Self, Error> {
    Self::with_login_from(url, token_env, credentials_path().as_deref())
  }

  /// [`Registry::with_login`] reading `credentials` for the file.
  pub fn with_login_from(url: &str, token_env: Option<&str>, credentials: Option<&Path>) -> Result<Self, Error> {
    let mut registry = Self::at(url);
    registry.token = match token_env.filter(|name| !name.is_empty()) {
      Some(name) => match std::env::var(name) {
        Ok(token) if !token.is_empty() => Some(token),
        _ => return Err(Error::Unset(name.to_owned(), registry.url)),
      },
      None => match credentials {
        Some(path) => token_in(path, &registry.url)?,
        None => None,
      },
    };
    Ok(registry)
  }

  pub fn url(&self) -> &str {
    &self.url
  }

  /// Whether a token is sent to this registry.
  pub fn has_token(&self) -> bool {
    self.token.is_some()
  }

  /// One GET of `url`. The token rides as `authorization: Bearer` only when `url` is on this registry's origin, so a tarball a registry document points elsewhere is fetched without it. `None` for a 404.
  pub fn get(&self, client: &fibre_http::SyncClient, url: &str) -> Result<Option<Vec<u8>>, Error> {
    self.get_with(client, url, &[])
  }

  /// [`Registry::get`] sending `headers` too, such as the `accept` that asks for a registry's abbreviated document.
  pub fn get_with(&self, client: &fibre_http::SyncClient, url: &str, headers: &[(&str, &str)]) -> Result<Option<Vec<u8>>, Error> {
    let mut request = client.get(url);
    for (name, value) in headers {
      request = request.header(name, value);
    }
    if let Some(token) = self.token.as_ref().filter(|_| origin(url) == origin(&self.url)) {
      request = request.header("authorization", &format!("Bearer {token}"));
    }
    let response = request.send().map_err(|e| Error::Http(url.to_owned(), e.to_string()))?;
    let status = response.status();
    if status.as_u16() == 404 {
      return Ok(None);
    }
    if !status.is_success() {
      return Err(Error::Http(url.to_owned(), format!("HTTP {status}")));
    }
    response.bytes().map(|bytes| Some(bytes.to_vec())).map_err(|e| Error::Http(url.to_owned(), e.to_string()))
  }
}

/// `scheme://host[:port]` of `url`, lowercased.
fn origin(url: &str) -> String {
  let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
  let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
  format!("{}://{}", scheme.to_ascii_lowercase(), authority.to_ascii_lowercase())
}

/// The user's credentials file: [`CREDENTIALS`] under `$XDG_CONFIG_HOME/snapfire/`, else under `.config/snapfire/` in `$HOME` or `%USERPROFILE%`. `None` when none of them is set.
pub fn credentials_path() -> Option<PathBuf> {
  let config = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).filter(|v| !v.is_empty()).map(|home| PathBuf::from(home).join(".config"))
  })?;
  Some(config.join("snapfire").join(CREDENTIALS))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credentials {
  #[serde(default)]
  registries: BTreeMap<String, Login>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
  token: String,
}

/// The token `path` holds for the registry at `url`, compared without a trailing slash. `None` when the file is not there or names no such registry. A file anyone but its owner can read is refused.
pub fn token_in(path: &Path, url: &str) -> Result<Option<String>, Error> {
  let text = match std::fs::read_to_string(path) {
    Ok(text) => text,
    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
    Err(e) => return Err(Error::Io(path.to_path_buf(), e)),
  };
  refuse_exposed(path)?;
  let credentials: Credentials = toml::from_str(&text).map_err(|e| Error::Credentials(path.to_path_buf(), e.to_string()))?;
  let want = url.trim_end_matches('/');
  Ok(credentials.registries.into_iter().find(|(named, _)| named.trim_end_matches('/') == want).map(|(_, login)| login.token))
}

#[cfg(unix)]
fn refuse_exposed(path: &Path) -> Result<(), Error> {
  use std::os::unix::fs::PermissionsExt;
  let mode = std::fs::metadata(path).map_err(|e| Error::Io(path.to_path_buf(), e))?.permissions().mode();
  match mode & 0o077 {
    0 => Ok(()),
    _ => Err(Error::Exposed(path.to_path_buf())),
  }
}

#[cfg(not(unix))]
fn refuse_exposed(_: &Path) -> Result<(), Error> {
  Ok(())
}
