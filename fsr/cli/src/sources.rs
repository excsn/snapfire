//! Where a package name is fetched from: the registry `[vendor] registry` names, else the public one, unless `[vendor.sources]` gives the name a registry of its own or reads it from disk.

use std::path::Path;

use snapfire_fsr_host::config::VendorSource;
pub use snapfire_registry::Registry;

use crate::BuildError;

/// What a package name is fetched from.
#[derive(Debug)]
#[non_exhaustive]
pub enum Source {
  /// A registry and the token sent to it.
  Registry(Registry),
  /// Nothing is fetched for the name. Its declarations are the vendor tree's.
  Disk,
}

/// The sources an application's configuration names.
#[derive(Debug, Clone)]
pub struct Sources {
  registry: String,
  token_env: Option<String>,
  by_prefix: Vec<(String, VendorSource)>,
}

impl Sources {
  /// The configuration beside `app`, with `fallback` as the registry when it names none.
  pub fn of(app: &Path, fallback: &str) -> Result<Self, BuildError> {
    let vendor = crate::config_beside(app).and_then(|config| config.vendor).unwrap_or_default();
    Ok(Self {
      registry: vendor.registry.clone().unwrap_or_else(|| fallback.to_owned()),
      token_env: vendor.token_env.clone(),
      by_prefix: vendor.sources.into_iter().collect(),
    })
  }

  /// Every name from `registry`, with no token and no source of its own.
  pub fn at(registry: &str) -> Self {
    Self { registry: registry.to_owned(), token_env: None, by_prefix: Vec::new() }
  }

  /// The registry `name` comes from and the variable naming its token, `None` when the name is read from disk: the longest `[vendor.sources]` key covering the name, else the configured registry.
  pub fn registry_of(&self, name: &str) -> Option<(&str, Option<&str>)> {
    let found = self.by_prefix.iter().filter(|(key, _)| covers(key, name)).max_by_key(|(key, _)| key.len()).map(|(_, source)| source);
    match found {
      Some(VendorSource::Disk) => None,
      Some(VendorSource::Registry { registry, token_env }) => Some((registry.as_str(), token_env.as_deref())),
      _ => Some((self.registry.as_str(), self.token_env.as_deref())),
    }
  }

  /// The source of `name` as [`Sources::registry_of`] names it, with the registry's token looked up.
  pub fn source(&self, name: &str) -> Result<Source, BuildError> {
    match self.registry_of(name) {
      None => Ok(Source::Disk),
      Some((url, token_env)) => Registry::with_login(url, token_env).map(Source::Registry).map_err(|e| BuildError::Http(url.to_owned(), e.to_string())),
    }
  }

  /// The registry of `name`. A name read from disk is a failure, since nothing may be fetched for it.
  pub fn registry(&self, name: &str) -> Result<Registry, BuildError> {
    match self.source(name)? {
      Source::Registry(registry) => Ok(registry),
      Source::Disk => Err(BuildError::Http(name.to_owned(), "[vendor.sources] reads this name from disk, so fsr fetches nothing for it".to_owned())),
    }
  }
}

/// Whether the source key `key` covers the package `name`: `*` covers every name, else the name itself or a key ending in `/` that the name starts with or that names the name's whole first segment.
fn covers(key: &str, name: &str) -> bool {
  if key == "*" {
    return true;
  }
  match key.strip_suffix('/') {
    Some(segment) => name.starts_with(key) || name == segment,
    None => name == key,
  }
}
