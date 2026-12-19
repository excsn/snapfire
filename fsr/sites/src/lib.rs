//! The `[sites]` table of a shell's configuration turned into mounts on the
//! stock host: each artifact resolved under the root or at its path, hashed
//! and refused when the table pins another hash, then the table watched so a
//! deploy is a pointer moved and a signal sent, with a poll noticing otherwise.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::{Host, HostBuilder, HostError, Loader, Mount};

pub mod artifact;
pub mod install;
pub mod layout;
pub mod serve;
pub mod sign;
pub mod table;

pub use artifact::{pack, pack_signed, parts, unpack, ArtifactError, Entry, Listing, Manifest, FORMAT, OLDEST_READABLE};
pub use layout::{layout, Layout, LayoutError, Placement, Row, Source};
pub use table::{table_of, TableRow};
pub use install::{ArchiveStore, Cache, InstallError, Installed, Store, TarStore};
#[cfg(feature = "http")]
pub use install::HttpStore;

/// This crate's version, which the `fsr-server` binary is built and cached at.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The environment variable a configured HTTP store reads one `Name: Value`
/// header from, which keeps a token out of the configuration.
pub const STORE_HEADER_ENV: &str = "FSR_SITES_STORE_HEADER";

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SitesError {
  #[error(transparent)]
  Host(#[from] HostError),
  #[error(transparent)]
  Content(#[from] ArtifactError),
  #[error("sites.{name}: {message}")]
  Artifact { name: String, message: String },
}

/// One row of the table, resolved: where the artifact is and what it hashes to.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Resolved {
  pub name: String,
  pub artifact: PathBuf,
  pub version: String,
  pub hash: String,
  pub allow_engine: bool,
}

/// Resolves every `[sites.<name>]` row naming an artifact: `name@version`
/// under `sites.root`, anything else a path against the configuration's root.
/// Hashes each directory and refuses one whose pinned `hash` differs.
pub fn resolve(config: &Config) -> Result<Vec<Resolved>, SitesError> {
  let Some(section) = &config.sites else {
    return Ok(Vec::new());
  };
  let table = table_of(config)?;
  let mut out = Vec::new();
  for (name, mount) in &section.mounts {
    let Some(spec) = &mount.artifact else { continue };
    let (artifact, version, table_hash) = match versioned(name, spec, table.as_ref(), config)? {
      Some((artifact_name, version, table_hash)) => {
        let root = section.root.as_deref().expect("the configuration checked the root");
        (config.root.join(root).join(&artifact_name).join(&version), version, table_hash)
      }
      None => (config.root.join(spec), "path".to_owned(), None),
    };
    if !artifact.is_dir() {
      return Err(SitesError::Artifact {
        name: name.clone(),
        message: format!("{} is not a directory", artifact.display()),
      });
    }
    let hash = hash_dir(&artifact).map_err(|e| SitesError::Artifact {
      name: name.clone(),
      message: e.to_string(),
    })?;
    if let Some(pinned) = mount.hash.as_ref().or(table_hash.as_ref()) {
      if *pinned != hash {
        return Err(SitesError::Artifact {
          name: name.clone(),
          message: format!("hash {hash} at {}, pinned {pinned}", artifact.display()),
        });
      }
    }
    sign::check(&artifact, &hash, &mount.trust, section.require_signed).map_err(|message| SitesError::Artifact { name: name.clone(), message })?;
    out.push(Resolved {
      name: name.clone(),
      artifact,
      version,
      hash,
      allow_engine: mount.allow_engine,
    });
  }
  Ok(out)
}

/// The other versions of the artifact cached at `dir`, `<root>/<name>/<version>`, oldest install first: the host serves their files with a hashed name, so a page one of them rendered still loads its modules.
fn earlier_beside(dir: &Path) -> Vec<PathBuf> {
  let (Some(package), Some(name), Some(version)) = (dir.parent(), dir.parent().and_then(Path::file_name), dir.file_name()) else { return Vec::new() };
  let Some(root) = package.parent() else { return Vec::new() };
  let cache = Cache::new(root);
  cache.versions(&name.to_string_lossy()).into_iter().filter(|held| held.as_str() != version).map(|held| cache.path(&name.to_string_lossy(), &held)).collect()
}

/// The artifact name, version and table hash a row's `artifact` names: `name@version` pins it in the row, a bare name takes its version from the deploy table when there is one. `None` for a path.
fn versioned(row: &str, spec: &str, table: Option<&std::collections::BTreeMap<String, TableRow>>, config: &Config) -> Result<Option<(String, String, Option<String>)>, SitesError> {
  if spec.contains('/') {
    return Ok(None);
  }
  if let Some((artifact, version)) = spec.split_once('@') {
    return Ok(Some((artifact.to_owned(), version.to_owned(), None)));
  }
  let Some(table) = table else { return Ok(None) };
  match table.get(spec) {
    Some(entry) => Ok(Some((spec.to_owned(), entry.version.clone(), entry.hash.clone()))),
    None => Err(SitesError::Artifact {
      name: row.to_owned(),
      message: format!("{} names no version for `{spec}`", config.sites.as_ref().and_then(|s| s.table.as_deref()).unwrap_or_default()),
    }),
  }
}

/// The content hash of the artifact at `dir`: xxh3 over the listing of every
/// file it ships, path, size and digest each. The set is derived from the
/// artifact's own configuration, so the hash of a working tree equals the hash
/// of what a release copied out of it.
pub fn hash_dir(dir: &Path) -> Result<String, ArtifactError> {
  Ok(Listing::of(dir)?.hash())
}

/// The store `[sites] store` names: a directory of archives against the
/// project root, or an HTTP store for a URL, carrying the header
/// [`STORE_HEADER_ENV`] holds. `None` when the table names none.
pub fn store_of(config: &Config) -> Result<Option<Box<dyn Store>>, SitesError> {
  store_named(config, config.sites.as_ref().and_then(|s| s.store.as_deref()))
}

/// The store `[shell] store` names, read the same way as `[sites] store`.
pub fn shell_store_of(config: &Config) -> Result<Option<Box<dyn Store>>, SitesError> {
  store_named(config, config.shell.as_ref().and_then(|s| s.store.as_deref()))
}

fn store_named(config: &Config, named: Option<&str>) -> Result<Option<Box<dyn Store>>, SitesError> {
  let Some(named) = named else {
    return Ok(None);
  };
  if named.starts_with("http://") || named.starts_with("https://") {
    #[cfg(feature = "http")]
    {
      let mut store = HttpStore::new(named);
      if let Ok(header) = std::env::var(STORE_HEADER_ENV) {
        let (name, value) = header.split_once(':').ok_or_else(|| SitesError::Artifact {
          name: "store".to_owned(),
          message: format!("{STORE_HEADER_ENV} must be `Name: Value`"),
        })?;
        store = store.header(name.trim(), value.trim());
      }
      return Ok(Some(Box::new(store)));
    }
    #[cfg(not(feature = "http"))]
    return Err(SitesError::Artifact {
      name: "store".to_owned(),
      message: format!("`{named}` is a URL and this host was built without the `http` feature of snapfire_fsr_sites"),
    });
  }
  Ok(Some(Box::new(TarStore::new(config.root.join(named)))))
}

/// Fetches every `name@version` row the cache under `[sites] root` does not
/// hold from `store`, verified before it is renamed into place. A row naming
/// a path, or a version already held, is left alone. The pinned hash is
/// checked when the row resolves, not here.
pub fn fetch_missing(config: &Config, store: &dyn Store) -> Result<Vec<Installed>, SitesError> {
  let Some(section) = &config.sites else {
    return Ok(Vec::new());
  };
  let Some(root) = section.root.as_deref() else {
    return Ok(Vec::new());
  };
  let cache = Cache::new(config.root.join(root));
  let table = table_of(config)?;
  let mut fetched = Vec::new();
  for (name, mount) in &section.mounts {
    let Some(spec) = mount.artifact.as_deref() else { continue };
    let Some((package, version, _)) = versioned(name, spec, table.as_ref(), config)? else { continue };
    let (package, version) = (package.as_str(), version.as_str());
    if cache.holds(package, version) {
      continue;
    }
    let installed = cache.install(store, package, package, version, None).map_err(|e| SitesError::Artifact {
      name: name.clone(),
      message: e.to_string(),
    })?;
    tracing::info!(target: "fsr::sites", "fetched {package}@{version} from {} into {}", store.describe(), installed.path.display());
    fetched.push(installed);
  }
  Ok(fetched)
}

/// Installs [`mount_all`] as the host's sites mounter, so `Host::reload_sites`
/// and `POST /__fsr/sites/reload` read the artifacts again while the shell
/// stays exactly as the process booted it.
///
/// An application opts in by calling this; a host that does not has no such
/// route and no such reload.
pub fn mountable(builder: HostBuilder) -> HostBuilder {
  builder.sites_mounter(|builder| mount_all(builder).map_err(|e| HostError::Value("sites".to_owned(), e.to_string())))
}

/// [`mountable`] over a store the application supplies, which every reload
/// fetches missing versions from before it mounts.
pub fn mountable_with(builder: HostBuilder, store: Arc<dyn Store>) -> HostBuilder {
  builder.sites_mounter(move |builder| {
    mount_all_with(builder, store.as_ref()).map_err(|e| HostError::Value("sites".to_owned(), e.to_string()))
  })
}

/// The collections the sites `config` mounts published, by the name
/// `content.collection` reads them by, each from its site's last build. A site
/// whose build wrote no collections file publishes none. Nothing is fetched.
pub fn published(config: &Config) -> Result<std::collections::BTreeMap<String, snapfire_fsr_core::Value>, SitesError> {
  let mut out = std::collections::BTreeMap::new();
  for site in resolve(config)? {
    let failed = |message: String| SitesError::Artifact { name: site.name.clone(), message };
    let site_config = Config::read(&site.artifact)?;
    let path = site_config.resolve(snapfire_fsr_host::config::COLLECTIONS_FILE);
    let text = match std::fs::read_to_string(&path) {
      Ok(text) => text,
      Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
      Err(e) => return Err(failed(format!("{}: {e}", path.display()))),
    };
    for (collection, entries) in snapfire_fsr_host::collections_of(&text).map_err(|e| failed(format!("{}: {e}", path.display())))? {
      out.insert(snapfire_fsr_host::collection_key(&site.name, &collection), entries);
    }
  }
  Ok(out)
}

/// Mounts every site the builder's configuration names, after fetching any
/// version the cache lacks from the store `[sites] store` names. Each is read
/// through `Loader::mount` on the builder's loader so its secrets decrypt the
/// way the shell's do; `Loader::at` when the builder has none.
pub fn mount_all(builder: HostBuilder) -> Result<HostBuilder, SitesError> {
  match store_of(builder.config())? {
    Some(store) => mount_all_with(builder, store.as_ref()),
    None => mount_resolved(builder),
  }
}

/// [`mount_all`] fetching from `store` rather than the configured one.
pub fn mount_all_with(builder: HostBuilder, store: &dyn Store) -> Result<HostBuilder, SitesError> {
  fetch_missing(builder.config(), store)?;
  mount_resolved(builder)
}

fn mount_resolved(builder: HostBuilder) -> Result<HostBuilder, SitesError> {
  let resolved = resolve(builder.config())?;
  let mut builder = builder;
  for site in resolved {
    let loader = match builder.loader() {
      Some(shell) => shell.mount(&site.artifact),
      None => Loader::at(&site.artifact),
    };
    let earlier = if site.version == "path" { Vec::new() } else { earlier_beside(&site.artifact) };
    let mount = Mount::new(&site.name, &site.version, &site.hash, site.allow_engine, loader.load()?).earlier(earlier);
    builder = builder.mount(mount);
  }
  Ok(builder)
}

/// What the table resolves to now, as one string, so a poll can tell whether
/// anything moved without building tables.
fn table_shape(root: &Path) -> Option<String> {
  let config = Config::read(root).ok()?;
  let resolved = resolve(&config).ok()?;
  Some(
    resolved
      .iter()
      .map(|r| format!("{} {} {} {}", r.name, r.artifact.display(), r.version, r.hash))
      .collect::<Vec<_>>()
      .join("\n"),
  )
}

/// Moves `host` onto the sites the table names now. With `[sites] table` the
/// table is a document apart from the shell's configuration, so this reads it
/// and the artifacts and rebuilds the shell from what it booted with:
/// `reload_sites_checked`. Without one the shell's configuration is the table
/// and a move is a change to it, so the whole host is read again:
/// `reload_checked`. `config` is the configuration the host booted from.
pub async fn reload(host: &Host, config: &Config) -> Result<Arc<snapfire_fsr_host::HostReport>, HostError> {
  if config.sites.as_ref().is_some_and(|s| s.table.is_some()) {
    host.reload_sites_checked().await
  } else {
    host.reload_checked().await
  }
}

/// Watches the table for `host`, read from `root`: `SIGHUP` reloads at
/// once and with `sites.poll` set the table is reread on that interval and
/// the host reloaded when a row moved, through [`reload`]. Runs until the
/// runtime stops.
pub fn watch(host: Arc<Host>, root: PathBuf, poll: Option<Duration>) {
  let Ok(booted) = Config::read(&root) else {
    tracing::warn!(target: "fsr::sites", "the configuration at {} does not load, so nothing watches the sites table", root.display());
    return;
  };
  let booted = Arc::new(booted);
  let sighup = host.clone();
  let config = booted.clone();
  tokio::spawn(async move {
    #[cfg(unix)]
    {
      let Ok(mut signal) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup()) else {
        return;
      };
      while signal.recv().await.is_some() {
        match reload(&sighup, &config).await {
          Ok(report) => tracing::info!(target: "fsr::sites", "reloaded on SIGHUP\n{report}"),
          Err(e) => tracing::warn!(target: "fsr::sites", error = %e, "reload on SIGHUP refused"),
        }
      }
    }
  });
  let Some(every) = poll else { return };
  let shape = |booted: &Config, root: &Path| match table::text_of(booted) {
    Ok(Some(text)) => Some(text),
    Ok(None) => table_shape(root),
    Err(_) => None,
  };
  let mut last = shape(&booted, &root);
  tokio::spawn(async move {
    let shape = |root: &Path| shape(&booted, root);
    loop {
      tokio::time::sleep(every).await;
      let now = shape(&root);
      if now != last {
        match reload(&host, &booted).await {
          Ok(report) => {
            tracing::info!(target: "fsr::sites", "the sites table moved; reloaded\n{report}");
            last = shape(&root).or(now);
          }
          Err(e) => tracing::warn!(target: "fsr::sites", error = %e, "the sites table moved; reload refused"),
        }
      }
    }
  });
}

/// The poll interval the configuration names, if any.
pub fn poll_of(config: &Config) -> Option<Duration> {
  config
    .sites
    .as_ref()
    .and_then(|s| s.poll.as_deref())
    .and_then(snapfire_fsr_core::parse_duration)
}

/// The host a site's own process serves: built from the shell artifact its `[shell]` names, with the site at `site_root` mounted under it. Sealed values open with the keys in the site's own `config/private_keys` when it exists. The shell is checked before anything is built: its manifest's format is one this build reads, it is a shell and not a site, its content matches the pin and, when the builder builds, the site still fits the shell contract it was built against. The caller adds the site's own natives and services to the builder and serves on the site's own `server.listen`.
pub fn under_shell(site_root: &Path) -> Result<HostBuilder, SitesError> {
  let site_config = Config::read(site_root)?;
  let shell_dir = shell_dir(&site_config)?;
  let keys = site_config.config_dir().join(snapfire_fsr_host::config::PRIVATE_KEYS);
  let loader = match keys.is_dir() {
    true => Loader::at(&shell_dir).secrets(move |options| options.secret_keys_path = Some(keys.clone())),
    false => Loader::at(&shell_dir),
  };
  let cached = site_config.shell.as_ref().is_some_and(|shell| !shell.artifact.contains('/'));
  let builder = Host::from(loader.clone())?.earlier(if cached { earlier_beside(&shell_dir) } else { Vec::new() });
  let site = site_config.site.as_ref().ok_or_else(|| SitesError::Artifact { name: "shell".to_owned(), message: format!("{} has a [shell] and no [site]; a shell runs under nothing", site_root.display()) })?;
  let hash = hash_dir(site_root).map_err(|e| SitesError::Artifact { name: site.name.clone(), message: e.to_string() })?;
  let mount = Mount::new(&site.name, "path", &hash, false, loader.mount(site_root).load()?);
  Ok(builder.mount(mount))
}

/// Moves the site's own process at `site_root` onto the shell its `[shell]` names now, in place: the new shell with the site mounted, everything the host's builder was given installed again and the probes run before the swap. A refused shell leaves the running one serving.
pub async fn reload_shell(host: &Host, site_root: &Path) -> Result<Arc<snapfire_fsr_host::HostReport>, SitesError> {
  let builder = under_shell(site_root)?;
  Ok(host.reload_carrying(builder).await?)
}

/// Where the shell `config`'s `[shell]` names is, fetched from `[shell] store` into `[shell] root` when the cache lacks it, unchecked. The pin a table row carries comes with it. A site's build reads its shell contract from here; [`shell_dir`] checks what it finds.
pub fn shell_place(config: &Config) -> Result<(PathBuf, Option<String>), SitesError> {
  let refused = |message: String| SitesError::Artifact { name: "shell".to_owned(), message };
  let shell = config.shell.as_ref().ok_or_else(|| refused(format!("{} names no [shell]", config.root.display())))?;
  let spec = shell.artifact.as_str();
  if spec.contains('/') {
    return Ok((config.root.join(spec), None));
  }
  let root = shell.root.as_deref().ok_or_else(|| refused(format!("`{spec}` names a version, which needs shell.root")))?;
  let (name, version, table_hash) = match spec.split_once('@') {
    Some((name, version)) => (name.to_owned(), version.to_owned(), None),
    None => {
      let table = table::shell_table_of(config)?.ok_or_else(|| refused(format!("`{spec}` names no version and shell.table names no table")))?;
      let row = table.get(spec).ok_or_else(|| refused(format!("{} names no version for `{spec}`", shell.table.as_deref().unwrap_or_default())))?;
      (spec.to_owned(), row.version.clone(), row.hash.clone())
    }
  };
  let cache = Cache::new(config.root.join(root));
  if !cache.holds(&name, &version) {
    if let Some(store) = shell_store_of(config)? {
      let installed = cache.install(store.as_ref(), &name, &name, &version, None).map_err(|e| refused(e.to_string()))?;
      tracing::info!(target: "fsr::sites", "fetched the shell {name}@{version} from {} into {}", store.describe(), installed.path.display());
    }
  }
  Ok((cache.path(&name, &version), table_hash))
}

/// Where the shell `config`'s `[shell]` names is, as [`shell_place`] finds it, checked: a readable manifest of kind shell whose content matches the pin and whose signatures `[shell] trust` and `require_signed` accept.
pub fn shell_dir(config: &Config) -> Result<PathBuf, SitesError> {
  let refused = |message: String| SitesError::Artifact { name: "shell".to_owned(), message };
  let (dir, table_hash) = shell_place(config)?;
  let shell = config.shell.as_ref().expect("shell_place answers only for a [shell]");
  if !dir.is_dir() {
    return Err(refused(format!("{} is not a directory", dir.display())));
  }
  match Manifest::read(&dir)? {
    Some(manifest) if manifest.kind != artifact::ArtifactKind::Shell => return Err(refused(format!("{} is the site `{}`, not a shell", dir.display(), manifest.name))),
    _ => {}
  }
  let hash = hash_dir(&dir).map_err(|e| refused(e.to_string()))?;
  if let Some(pinned) = shell.hash.as_ref().or(table_hash.as_ref()) {
    if *pinned != hash {
      return Err(refused(format!("hash {hash} at {}, pinned {pinned}", dir.display())));
    }
  }
  sign::check(&dir, &hash, &shell.trust, shell.require_signed).map_err(refused)?;
  Ok(dir)
}

/// `shell.poll`, parsed: how often a site's own process rereads its `[shell]` row and the table it names.
pub fn shell_poll_of(config: &Config) -> Option<Duration> {
  config.shell.as_ref()?.poll.as_deref().and_then(snapfire_fsr_core::parse_duration)
}

/// Watches the shell a site's own process at `site_root` runs under: `SIGHUP` reloads it at once and with `poll` set the shell's table is reread on that interval and the shell swapped in when it moved, through [`reload_shell`]. Runs until the runtime stops.
pub fn watch_shell(host: Arc<Host>, site_root: PathBuf, poll: Option<Duration>) {
  let sighup = (host.clone(), site_root.clone());
  tokio::spawn(async move {
    #[cfg(unix)]
    {
      let Ok(mut signal) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup()) else {
        return;
      };
      while signal.recv().await.is_some() {
        match reload_shell(&sighup.0, &sighup.1).await {
          Ok(report) => tracing::info!(target: "fsr::sites", "the shell reloaded on SIGHUP\n{report}"),
          Err(e) => tracing::warn!(target: "fsr::sites", error = %e, "the shell reload on SIGHUP was refused"),
        }
      }
    }
  });
  let Some(every) = poll else { return };
  let shape = |root: &Path| {
    let config = Config::read(root).ok()?;
    let shell = config.shell.as_ref()?;
    let table = table::shell_text_of(&config).ok().flatten();
    Some(format!("{} {:?} {:?}", shell.artifact, shell.hash, table))
  };
  let mut last = shape(&site_root);
  tokio::spawn(async move {
    loop {
      tokio::time::sleep(every).await;
      let now = shape(&site_root);
      if now != last {
        match reload_shell(&host, &site_root).await {
          Ok(report) => {
            tracing::info!(target: "fsr::sites", "the shell moved; swapped in\n{report}");
            last = now;
          }
          Err(e) => tracing::warn!(target: "fsr::sites", error = %e, "the shell moved; the swap was refused"),
        }
      }
    }
  });
}

