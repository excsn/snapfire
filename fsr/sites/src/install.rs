//! The cache under `[sites] root` and how a version lands in it.
//!
//! Where the bytes come from is a [`Store`], which a deployment implements
//! against whatever it already runs. What happens to them is not a seam: a
//! fetch stages under a dot-prefixed directory beside its destination, the
//! staged tree is verified against the manifest that came with it and only
//! then is it renamed into place. A fetch that dies leaves nothing a mount can
//! see and a fetch that arrives wrong leaves the running version serving.

use std::path::{Path, PathBuf};

use crate::artifact::{unpack, ArtifactError, Manifest};

/// The directory a fetch stages under, inside the cache so the rename that
/// installs never crosses a filesystem.
pub const STAGING: &str = ".staging";

/// The file a cache's installs and sweeps lock, beside the sites.
pub const LOCK: &str = ".lock";

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum InstallError {
  #[error(transparent)]
  Artifact(#[from] ArtifactError),
  #[error("{0}: {1}")]
  Io(PathBuf, #[source] std::io::Error),
  #[error("{name}@{version} is already installed at {path}")]
  Held {
    name: String,
    version: String,
    path: PathBuf,
  },
  #[error("{store} holds no {package} at {version}")]
  Absent {
    store: String,
    package: String,
    version: String,
  },
  #[error("fetching {0}: {1}")]
  Fetch(String, String),
  #[error("the artifact is {name}@{version} and {package}@{wanted} was asked for")]
  Mismatch {
    name: String,
    version: String,
    package: String,
    wanted: String,
  },
}

/// Where a version's bytes come from. Local sources ship here; a deployment
/// that fetches from a registry, an object store or its own artifact service
/// implements this and hands it to a [`Cache`].
pub trait Store: Send + Sync {
  /// How the store names itself in a report or an error.
  fn describe(&self) -> String;

  /// Writes the artifact for `package` at `version` into `into`, an empty
  /// directory the cache owns, leaving its manifest at the root. The cache
  /// verifies what lands, so a store is not required to.
  fn fetch(&self, package: &str, version: &str, into: &Path) -> Result<Manifest, InstallError>;
}

/// A directory of packed artifacts named `<package>-<version>.tar.gz`. A
/// synced folder, a mounted share or the output of a build job, which is the
/// smallest thing that is a store at all.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct TarStore {
  pub dir: PathBuf,
}

impl TarStore {
  pub fn new(dir: impl Into<PathBuf>) -> Self {
    Self { dir: dir.into() }
  }

  pub fn archive(&self, package: &str, version: &str) -> PathBuf {
    self.dir.join(format!("{package}-{version}.tar.gz"))
  }
}

impl Store for TarStore {
  fn describe(&self) -> String {
    self.dir.display().to_string()
  }

  fn fetch(&self, package: &str, version: &str, into: &Path) -> Result<Manifest, InstallError> {
    let archive = self.archive(package, version);
    if !archive.is_file() {
      return Err(InstallError::Absent {
        store: self.describe(),
        package: package.to_owned(),
        version: version.to_owned(),
      });
    }
    Ok(unpack(&archive, into)?)
  }
}

/// One artifact archive, wherever it sits, as a store of a single version.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ArchiveStore {
  pub archive: PathBuf,
}

impl ArchiveStore {
  pub fn new(archive: PathBuf) -> Self {
    Self { archive }
  }
}

impl Store for ArchiveStore {
  fn describe(&self) -> String {
    self.archive.display().to_string()
  }

  fn fetch(&self, _package: &str, _version: &str, into: &Path) -> Result<Manifest, InstallError> {
    Ok(unpack(&self.archive, into)?)
  }
}

/// A store served over HTTP: `GET <base>/<package>-<version>.tar.gz`, the
/// names a [`TarStore`] holds, so any server over such a directory is one.
/// `headers` ride on every request, which is where a token goes.
#[cfg(feature = "http")]
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct HttpStore {
  pub base: String,
  pub headers: Vec<(String, String)>,
}

#[cfg(feature = "http")]
impl HttpStore {
  pub fn new(base: impl Into<String>) -> Self {
    Self { base: base.into().trim_end_matches('/').to_owned(), headers: Vec::new() }
  }

  pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
    self.headers.push((name.into(), value.into()));
    self
  }

  pub fn url(&self, package: &str, version: &str) -> String {
    format!("{}/{package}-{version}.tar.gz", self.base)
  }
}

#[cfg(feature = "http")]
impl Store for HttpStore {
  fn describe(&self) -> String {
    self.base.clone()
  }

  fn fetch(&self, package: &str, version: &str, into: &Path) -> Result<Manifest, InstallError> {
    let url = self.url(package, version);
    let mut request = fibre_http::SyncClient::new().get(&url);
    for (name, value) in &self.headers {
      request = request.header(name, value);
    }
    let response = request.send().map_err(|e| InstallError::Fetch(url.clone(), e.to_string()))?;
    if response.status().as_u16() == 404 {
      return Err(InstallError::Absent { store: self.describe(), package: package.to_owned(), version: version.to_owned() });
    }
    let response = response.error_for_status().map_err(|e| InstallError::Fetch(url.clone(), e.to_string()))?;
    let archive = into.with_extension("tar.gz");
    let written = std::fs::File::create(&archive)
      .and_then(|mut file| std::io::copy(&mut response.into_body(), &mut file));
    let unpacked = written.map_err(|e| InstallError::Io(archive.clone(), e)).and_then(|_| Ok(unpack(&archive, into)?));
    let _ = std::fs::remove_file(&archive);
    unpacked
  }
}

/// What an install did.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Installed {
  /// The name the cache holds it under, which is what a `[sites.<name>]` row's
  /// `artifact` names and not always the site's own `[site] name`.
  pub name: String,
  pub version: String,
  pub hash: String,
  pub path: PathBuf,
  /// True when the version was already in the cache and nothing was fetched.
  pub held: bool,
  /// Versions the sweep removed.
  pub swept: Vec<String>,
}

/// The artifact cache: `<root>/<name>/<version>` per installed version, which
/// is where `artifact = "<name>@<version>"` already resolves.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Cache {
  pub root: PathBuf,
}

impl Cache {
  pub fn new(root: impl Into<PathBuf>) -> Self {
    Self { root: root.into() }
  }

  pub fn path(&self, name: &str, version: &str) -> PathBuf {
    self.root.join(name).join(version)
  }

  pub fn holds(&self, name: &str, version: &str) -> bool {
    self.path(name, version).is_dir()
  }

  /// Every version of `name` the cache holds, oldest install first.
  pub fn versions(&self, name: &str) -> Vec<String> {
    let Ok(read) = std::fs::read_dir(self.root.join(name)) else {
      return Vec::new();
    };
    let mut found: Vec<(std::time::SystemTime, String)> = Vec::new();
    for entry in read.flatten() {
      if !entry.path().is_dir() {
        continue;
      }
      let name = entry.file_name().to_string_lossy().into_owned();
      if name.starts_with('.') {
        continue;
      }
      let at = entry
        .metadata()
        .and_then(|m| m.modified())
        .unwrap_or(std::time::UNIX_EPOCH);
      found.push((at, name));
    }
    found.sort();
    found.into_iter().map(|(_, name)| name).collect()
  }

  /// Fetches `package` at `version` from `store` and installs it as `name`,
  /// then sweeps down to `keep` versions. A version the cache already holds is
  /// reported and not fetched, so an install is safe to repeat.
  pub fn install(
    &self,
    store: &dyn Store,
    name: &str,
    package: &str,
    version: &str,
    keep: Option<usize>,
  ) -> Result<Installed, InstallError> {
    let _held = self.held()?;
    let destination = self.path(name, version);
    if destination.is_dir() {
      let manifest = Manifest::read(&destination)?;
      let hash = match manifest {
        Some(manifest) => manifest.hash,
        None => crate::hash_dir(&destination)?,
      };
      return Ok(Installed {
        name: name.to_owned(),
        version: version.to_owned(),
        hash,
        path: destination,
        held: true,
        swept: Vec::new(),
      });
    }

    let staged = self.stage(name, version)?;
    let outcome = self.fill(store, package, version, &staged);
    let manifest = match outcome {
      Ok(manifest) => manifest,
      Err(e) => {
        let _ = std::fs::remove_dir_all(&staged);
        return Err(e);
      }
    };

    if let Some(parent) = destination.parent() {
      std::fs::create_dir_all(parent).map_err(|e| InstallError::Io(parent.to_path_buf(), e))?;
    }
    std::fs::rename(&staged, &destination).map_err(|e| {
      let _ = std::fs::remove_dir_all(&staged);
      InstallError::Io(destination.clone(), e)
    })?;

    let swept = match keep {
      Some(keep) => self.sweep_held(name, keep, &[version.to_owned()])?,
      None => Vec::new(),
    };
    Ok(Installed {
      name: name.to_owned(),
      version: manifest.version,
      hash: manifest.hash,
      path: destination,
      held: false,
      swept,
    })
  }

  /// Fetches into `staged` and verifies what landed. Split out so every early
  /// return above discards the staging directory.
  fn fill(&self, store: &dyn Store, package: &str, version: &str, staged: &Path) -> Result<Manifest, InstallError> {
    let manifest = store.fetch(package, version, staged)?;
    if manifest.version != version {
      return Err(InstallError::Mismatch {
        name: manifest.name,
        version: manifest.version,
        package: package.to_owned(),
        wanted: version.to_owned(),
      });
    }
    manifest.verify(staged)?;
    Ok(manifest)
  }

  /// A directory under `<root>/.staging` no other install is using. Dot
  /// prefixed, so a crash leaves nothing that resolves as a version.
  fn stage(&self, name: &str, version: &str) -> Result<PathBuf, InstallError> {
    let staging = self.root.join(STAGING);
    std::fs::create_dir_all(&staging).map_err(|e| InstallError::Io(staging.clone(), e))?;
    for attempt in 0..64 {
      let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
      let path = staging.join(format!("{name}-{version}-{}-{nanos}-{attempt}", std::process::id()));
      match std::fs::create_dir(&path) {
        Ok(()) => return Ok(path),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
        Err(e) => return Err(InstallError::Io(path, e)),
      }
    }
    Err(InstallError::Io(
      staging,
      std::io::Error::other("no free staging directory"),
    ))
  }

  /// Removes installed versions of `name` past the `keep` most recent, never
  /// one named in `hold`. Returns what it removed.
  pub fn sweep(&self, name: &str, keep: usize, hold: &[String]) -> Result<Vec<String>, InstallError> {
    let _held = self.held()?;
    self.sweep_held(name, keep, hold)
  }

  /// The cache's lock: an install, a sweep and a staging sweep each hold it, so two processes sharing the cache never act on each other's half-finished work.
  fn held(&self) -> Result<snapfire_fsr_core::lock::Held, InstallError> {
    let path = self.root.join(LOCK);
    snapfire_fsr_core::lock::exclusive(&path).map_err(|e| InstallError::Io(path, e))
  }

  fn sweep_held(&self, name: &str, keep: usize, hold: &[String]) -> Result<Vec<String>, InstallError> {
    let versions = self.versions(name);
    let over = versions.len().saturating_sub(keep.max(1));
    let mut removed = Vec::new();
    for version in versions.into_iter().take(over) {
      if hold.contains(&version) {
        continue;
      }
      let path = self.path(name, &version);
      std::fs::remove_dir_all(&path).map_err(|e| InstallError::Io(path, e))?;
      removed.push(version);
    }
    Ok(removed)
  }

  /// Removes every staging directory left by a fetch that died. Run at boot,
  /// where nothing else is staging.
  pub fn sweep_staging(&self) -> Result<usize, InstallError> {
    let _held = self.held()?;
    let staging = self.root.join(STAGING);
    let Ok(read) = std::fs::read_dir(&staging) else {
      return Ok(0);
    };
    let mut swept = 0;
    for entry in read.flatten() {
      let path = entry.path();
      let outcome = if path.is_dir() {
        std::fs::remove_dir_all(&path)
      } else {
        std::fs::remove_file(&path)
      };
      outcome.map_err(|e| InstallError::Io(path, e))?;
      swept += 1;
    }
    Ok(swept)
  }
}
