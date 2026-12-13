//! The deploy table: which version each site runs, kept apart from the shell's configuration.

use std::collections::BTreeMap;

use snapfire_fsr_host::config::Config;

use crate::SitesError;

/// One site's row: the version a bare `[sites.<name>]` row takes and the hash it is pinned to.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct TableRow {
  pub version: String,
  #[serde(default)]
  pub hash: Option<String>,
}

/// The table `[sites] table` names, by the name a row's `artifact` gives; `None` without one.
pub fn table_of(config: &Config) -> Result<Option<BTreeMap<String, TableRow>>, SitesError> {
  let Some(text) = text_of(config)? else { return Ok(None) };
  let named = config.sites.as_ref().and_then(|s| s.table.clone()).unwrap_or_default();
  toml::from_str(&text).map(Some).map_err(|e| SitesError::Artifact { name: "table".to_owned(), message: format!("{named}: {e}") })
}

/// The table as written, which a poll compares to tell whether it moved.
pub(crate) fn text_of(config: &Config) -> Result<Option<String>, SitesError> {
  let Some(named) = config.sites.as_ref().and_then(|s| s.table.as_deref()) else { return Ok(None) };
  let refused = |message: String| SitesError::Artifact { name: "table".to_owned(), message };
  if named.starts_with("http://") || named.starts_with("https://") {
    #[cfg(feature = "http")]
    {
      let mut request = ureq::get(named);
      if let Ok(header) = std::env::var(crate::STORE_HEADER_ENV) {
        let (name, value) = header.split_once(':').ok_or_else(|| refused(format!("{} must be `Name: Value`", crate::STORE_HEADER_ENV)))?;
        request = request.header(name.trim(), value.trim());
      }
      let response = request.call().map_err(|e| refused(format!("{named}: {e}")))?;
      return response.into_body().read_to_string().map(Some).map_err(|e| refused(format!("{named}: {e}")));
    }
    #[cfg(not(feature = "http"))]
    return Err(refused(format!("`{named}` is a URL and this host was built without the `http` feature of snapfire_fsr_sites")));
  }
  let path = config.root.join(named);
  std::fs::read_to_string(&path).map(Some).map_err(|e| refused(format!("{}: {e}", path.display())))
}
