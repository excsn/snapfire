//! What a site artifact is: the files a mounted site ships, listed with a
//! digest each and the hash of that listing.
//!
//! The set is derived from the site's own configuration rather than named a
//! second time, so the hash of a working tree equals the hash of what a
//! release copied out of it and a pin written during development still holds
//! against the deployed directory. Nothing here knows about a registry: an
//! artifact is a directory or a gzipped tar of one, plus where either came from
//! is the caller's business.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use snapfire_fsr_host::config::Config;

/// The manifest a packed artifact carries at its root. Dot-prefixed and
/// outside every part, so it is never a member of the listing it describes.
pub const MANIFEST: &str = ".snapfire-site.json";

/// The manifest format this crate writes.
///
/// Raise it only together with a reader for the format it replaces, and leave
/// [`OLDEST_READABLE`] where it is: a host upgraded past this number still has
/// to install every site an older fsr published. Raise `OLDEST_READABLE` only
/// when a format is dropped on purpose, in a release that says so.
pub const FORMAT: u32 = 2;

/// The oldest manifest format this crate reads. Format 1 laid a tree out by
/// where each file sat in the project, which this crate no longer reads.
pub const OLDEST_READABLE: u32 = 2;

/// Whether this crate reads a manifest written in `format`.
fn readable(format: u32) -> bool {
  (OLDEST_READABLE..=FORMAT).contains(&format)
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ArtifactError {
  #[error("{0}: {1}")]
  Io(PathBuf, #[source] std::io::Error),
  #[error(transparent)]
  Config(#[from] snapfire_fsr_host::HostError),
  #[error("{0} has neither [site] nor [app] name: a site publishes under `[site] name` and a shell under `[app] name`")]
  NotASite(PathBuf),
  #[error("{path}: {message}")]
  Manifest { path: PathBuf, message: String },
  #[error("plain text in a key that holds a secret, which an artifact never ships: {0}. Set it from its C5_ variable where the artifact runs, or write it as a `.c5encval` value; `config/fsr.development.toml` may hold it plain")]
  PlainSecrets(String),
  #[error("a `[[static]]` row names a directory that does not exist, so its route would answer 404 for every path: {0}. Build it, create it empty or remove the row")]
  AbsentStatics(String),
  #[error("signing failed: {0}")]
  Signing(String),
  #[error("{0}: manifest format {1}, this build reads {OLDEST_READABLE} to {FORMAT}")]
  Format(PathBuf, u32),
  #[error("hash {found}, the manifest says {declared}")]
  Hash { found: String, declared: String },
  #[error("{path}: sha256 {found}, the manifest says {declared}")]
  Digest {
    path: String,
    found: String,
    declared: String,
  },
  #[error("{path} is listed and absent")]
  Missing { path: String },
  #[error("{path} is present and not listed")]
  Extra { path: String },
  #[error("{0}: {1}")]
  Archive(PathBuf, String),
  #[error(transparent)]
  Layout(#[from] crate::layout::LayoutError),
}

/// One file of an artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Entry {
  pub path: String,
  pub size: u64,
  pub sha256: String,
}

/// Every file an artifact ships, in path order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Listing {
  pub entries: Vec<Entry>,
}

impl Listing {
  /// The listing of the artifact at `dir`, read through its own configuration.
  pub fn of(dir: &Path) -> Result<Self, ArtifactError> {
    let config = Config::read(dir)?;
    Self::of_config(dir, &config)
  }

  /// The listing of the artifact at `root` whose configuration is already
  /// loaded, so a caller that has one does not parse it twice.
  pub fn of_config(root: &Path, config: &Config) -> Result<Self, ArtifactError> {
    Self::of_rows(&crate::layout::layout(root, config)?.rows()?)
  }

  /// The listing of a tree already laid out, which is what a bundle is about
  /// to write and what a pack is about to tar. Both hash the same rows, so a
  /// working tree and the archive taken from it agree without either walking
  /// the other.
  pub fn of_rows(rows: &[crate::layout::Row]) -> Result<Self, ArtifactError> {
    let mut entries = Vec::new();
    for row in rows {
      let bytes = row.bytes()?;
      entries.push(Entry {
        path: row.path.clone(),
        size: bytes.len() as u64,
        sha256: Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect(),
      });
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    entries.dedup_by(|a, b| a.path == b.path);
    Ok(Self { entries })
  }

  /// The artifact hash: xxh3 over the listing, path, size and digest of each
  /// entry in path order. Over the listing rather than the bytes, so a
  /// manifest alone yields it and a pin can be checked before a download.
  pub fn hash(&self) -> String {
    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    for entry in &self.entries {
      hasher.update(entry.path.as_bytes());
      hasher.update(&[0]);
      hasher.update(entry.size.to_string().as_bytes());
      hasher.update(&[0]);
      hasher.update(entry.sha256.as_bytes());
      hasher.update(&[0]);
    }
    format!("{:016x}", hasher.digest())
  }

  pub fn bytes(&self) -> u64 {
    self.entries.iter().map(|e| e.size).sum()
  }
}

/// What a site's deploy tree holds, in destination order: its configuration,
/// the plan and contracts the build wrote, whatever the application reads by
/// name and every static root under the route it serves.
///
/// These are paths in the tree rather than in the project. For an artifact,
/// which is a tree, they are also paths in the directory itself; for a
/// project about to be bundled they are where its files are going.
pub fn parts(root: &Path, config: &Config) -> Result<Vec<String>, ArtifactError> {
  Ok(crate::layout::layout(root, config)?.parts())
}

/// What an artifact is: a site a shell mounts, or a shell a site's own process runs under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArtifactKind {
  /// A manifest written before shells were packed names no kind and is a site.
  #[default]
  Site,
  Shell,
}

/// What the application at `dir` publishes as: a site under its `[site] name` and `at`, or a shell under its `[app] name` at `/`.
pub fn identity(dir: &Path, config: &Config) -> Result<(ArtifactKind, String, String), ArtifactError> {
  match &config.site {
    Some(site) => Ok((ArtifactKind::Site, site.name.clone(), site.at.clone())),
    None => {
      let name = config.name.clone().ok_or_else(|| ArtifactError::NotASite(dir.to_path_buf()))?;
      Ok((ArtifactKind::Shell, name, "/".to_owned()))
    }
  }
}

/// What a packed artifact carries at its root and an install reads back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Manifest {
  pub format: u32,
  #[serde(default)]
  pub kind: ArtifactKind,
  /// A site's own name, `[site] name`, which is not the name the shell
  /// mounts it under. A shell's is its `[app] name`.
  pub name: String,
  pub version: String,
  /// The prefix the site was built for, `[site] at`. `/` for a shell.
  pub at: String,
  pub hash: String,
  pub files: Vec<Entry>,
  /// Signatures over the kind, name, version and hash. The manifest is outside the hash, so signing changes no file the hash covers.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub signatures: Vec<crate::sign::Signature>,
}

impl Manifest {
  /// The manifest for the artifact at `dir` released as `version`.
  pub fn of(dir: &Path, version: &str) -> Result<Self, ArtifactError> {
    let config = Config::read(dir)?;
    let rows = crate::layout::layout(dir, &config)?.rows()?;
    Self::of_rows(dir, version, &config, &rows)
  }

  /// The manifest for a tree already laid out, so a pack hashes the rows it
  /// is about to write rather than walking the directory a second time.
  pub fn of_rows(
    dir: &Path,
    version: &str,
    config: &Config,
    rows: &[crate::layout::Row],
  ) -> Result<Self, ArtifactError> {
    let (kind, name, at) = identity(dir, config)?;
    let listing = Listing::of_rows(rows)?;
    Ok(Self {
      format: FORMAT,
      kind,
      name,
      version: version.to_owned(),
      at,
      hash: listing.hash(),
      files: listing.entries,
      signatures: Vec::new(),
    })
  }

  pub fn path(dir: &Path) -> PathBuf {
    dir.join(MANIFEST)
  }

  /// The manifest beside the artifact at `dir`, absent when the directory
  /// carries none, which a project directory never does.
  pub fn read(dir: &Path) -> Result<Option<Self>, ArtifactError> {
    let path = Self::path(dir);
    let text = match std::fs::read_to_string(&path) {
      Ok(text) => text,
      Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
      Err(e) => return Err(ArtifactError::Io(path, e)),
    };
    let manifest: Self = serde_json::from_str(&text).map_err(|e| ArtifactError::Manifest {
      path: path.clone(),
      message: e.to_string(),
    })?;
    if !readable(manifest.format) {
      return Err(ArtifactError::Format(path, manifest.format));
    }
    Ok(Some(manifest))
  }

  /// The manifest inside the gzipped tar at `archive`, read without unpacking
  /// it, so a caller can name a version before it commits to a fetch.
  pub fn read_archive(archive: &Path) -> Result<Self, ArtifactError> {
    let file = std::fs::File::open(archive).map_err(|e| ArtifactError::Io(archive.to_path_buf(), e))?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
    let entries = tar.entries().map_err(|e| ArtifactError::Io(archive.to_path_buf(), e))?;
    for entry in entries {
      let mut entry = entry.map_err(|e| ArtifactError::Io(archive.to_path_buf(), e))?;
      let path = entry
        .path()
        .map_err(|e| ArtifactError::Io(archive.to_path_buf(), e))?
        .into_owned();
      if slashed(&path) != MANIFEST {
        continue;
      }
      let mut bytes = Vec::new();
      entry
        .read_to_end(&mut bytes)
        .map_err(|e| ArtifactError::Io(archive.to_path_buf(), e))?;
      let read: Self = serde_json::from_slice(&bytes).map_err(|e| ArtifactError::Manifest {
        path: archive.to_path_buf(),
        message: e.to_string(),
      })?;
      if !readable(read.format) {
        return Err(ArtifactError::Format(archive.to_path_buf(), read.format));
      }
      return Ok(read);
    }
    Err(ArtifactError::Archive(
      archive.to_path_buf(),
      format!("no {MANIFEST} at its root"),
    ))
  }

  pub fn write(&self, dir: &Path) -> Result<(), ArtifactError> {
    let path = Self::path(dir);
    let text = serde_json::to_string_pretty(self).map_err(|e| ArtifactError::Manifest {
      path: path.clone(),
      message: e.to_string(),
    })?;
    std::fs::write(&path, format!("{text}\n")).map_err(|e| ArtifactError::Io(path, e))
  }

  /// Every listed file present with the digest listed, nothing present that is
  /// not listed and the whole listing hashing to what the manifest declares.
  /// What an install checks before a staged directory is renamed into place.
  pub fn verify(&self, dir: &Path) -> Result<(), ArtifactError> {
    let found = Listing::of(dir)?;
    let listed: std::collections::BTreeMap<&str, &Entry> = self.files.iter().map(|e| (e.path.as_str(), e)).collect();
    for entry in &found.entries {
      let Some(declared) = listed.get(entry.path.as_str()) else {
        return Err(ArtifactError::Extra {
          path: entry.path.clone(),
        });
      };
      if entry.sha256 != declared.sha256 {
        return Err(ArtifactError::Digest {
          path: entry.path.clone(),
          found: entry.sha256.clone(),
          declared: declared.sha256.clone(),
        });
      }
    }
    let present: std::collections::BTreeSet<&str> = found.entries.iter().map(|e| e.path.as_str()).collect();
    if let Some(missing) = self.files.iter().find(|e| !present.contains(e.path.as_str())) {
      return Err(ArtifactError::Missing {
        path: missing.path.clone(),
      });
    }
    let hash = found.hash();
    if hash != self.hash {
      return Err(ArtifactError::Hash {
        found: hash,
        declared: self.hash.clone(),
      });
    }
    Ok(())
  }
}

fn plain_secrets(rows: &[crate::layout::Row]) -> Result<(), ArtifactError> {
  let mut leaks = Vec::new();
  for row in rows {
    let shipped = Path::new(&row.path);
    let in_config = shipped.parent().is_some_and(|dir| dir == Path::new("config"));
    if !in_config || shipped.file_stem().is_some_and(|stem| stem == "fsr.development") {
      continue;
    }
    let crate::layout::Source::Path(from) = &row.from else { continue };
    let keys = snapfire_fsr_host::config::plain_secrets_in(from)?;
    if !keys.is_empty() {
      leaks.push(format!("{} has {}", row.path, keys.join(", ")));
    }
  }
  match leaks.is_empty() {
    true => Ok(()),
    false => Err(ArtifactError::PlainSecrets(leaks.join("; "))),
  }
}

/// Writes the artifact at `dir` as a gzipped tar at `out`, its manifest at the
/// archive root and returns the manifest. Entries carry no timestamp and no
/// owner, so packing the same tree twice produces the same bytes.
pub fn pack(dir: &Path, version: &str, out: &Path) -> Result<Manifest, ArtifactError> {
  pack_signed(dir, version, out, None)
}

/// `pack`, with the manifest signed by `signer` when given.
pub fn pack_signed(dir: &Path, version: &str, out: &Path, signer: Option<&crate::sign::Signer>) -> Result<Manifest, ArtifactError> {
  let config = Config::read(dir)?;
  let absent = config.absent_statics();
  if !absent.is_empty() {
    let rows: Vec<String> = absent.iter().map(|(route, at)| format!("{route} from {}", at.display())).collect();
    return Err(ArtifactError::AbsentStatics(rows.join(", ")));
  }
  let rows = crate::layout::layout(dir, &config)?.rows()?;
  let mut manifest = Manifest::of_rows(dir, version, &config, &rows)?;
  if let Some(signer) = signer {
    manifest.signatures.push(signer.sign(&manifest).map_err(ArtifactError::Signing)?);
  }
  plain_secrets(&rows)?;
  if let Some(parent) = out.parent() {
    if !parent.as_os_str().is_empty() {
      std::fs::create_dir_all(parent).map_err(|e| ArtifactError::Io(parent.to_path_buf(), e))?;
    }
  }
  let file = std::fs::File::create(out).map_err(|e| ArtifactError::Io(out.to_path_buf(), e))?;
  let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(file, flate2::Compression::default()));

  let text = serde_json::to_string_pretty(&manifest).map_err(|e| ArtifactError::Manifest {
    path: out.to_path_buf(),
    message: e.to_string(),
  })?;
  append(&mut builder, out, MANIFEST, format!("{text}\n").as_bytes())?;
  for row in &rows {
    append(&mut builder, out, &row.path, &row.bytes()?)?;
  }
  builder
    .into_inner()
    .and_then(|gz| gz.finish())
    .map_err(|e| ArtifactError::Io(out.to_path_buf(), e))?;
  Ok(manifest)
}

fn append<W: std::io::Write>(
  builder: &mut tar::Builder<W>,
  out: &Path,
  name: &str,
  bytes: &[u8],
) -> Result<(), ArtifactError> {
  let mut header = tar::Header::new_gnu();
  header.set_size(bytes.len() as u64);
  header.set_mode(0o644);
  header.set_mtime(0);
  header.set_uid(0);
  header.set_gid(0);
  header.set_entry_type(tar::EntryType::Regular);
  builder
    .append_data(&mut header, name, bytes)
    .map_err(|e| ArtifactError::Io(out.to_path_buf(), e))
}

/// Unpacks the gzipped tar at `archive` into `into`, which must not exist, and
/// returns its manifest without verifying it. A caller installs by verifying
/// the unpacked directory against the manifest this returns.
///
/// The archive is what a caller was handed rather than what it built, so an
/// entry that is absolute, that climbs out with `..` or that is not a regular
/// file is refused before anything is written.
pub fn unpack(archive: &Path, into: &Path) -> Result<Manifest, ArtifactError> {
  let file = std::fs::File::open(archive).map_err(|e| ArtifactError::Io(archive.to_path_buf(), e))?;
  let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
  let entries = tar.entries().map_err(|e| ArtifactError::Io(archive.to_path_buf(), e))?;
  let mut manifest = None;
  for entry in entries {
    let mut entry = entry.map_err(|e| ArtifactError::Io(archive.to_path_buf(), e))?;
    if entry.header().entry_type() != tar::EntryType::Regular {
      return Err(ArtifactError::Archive(
        archive.to_path_buf(),
        "an entry is not a regular file".to_owned(),
      ));
    }
    let path = entry
      .path()
      .map_err(|e| ArtifactError::Io(archive.to_path_buf(), e))?
      .into_owned();
    let name = slashed(&path);
    if path.is_absolute() || path.components().any(|c| c.as_os_str() == "..") {
      return Err(ArtifactError::Archive(
        archive.to_path_buf(),
        format!("{name} climbs out of the archive"),
      ));
    }
    let mut bytes = Vec::new();
    entry
      .read_to_end(&mut bytes)
      .map_err(|e| ArtifactError::Io(archive.to_path_buf(), e))?;
    if name == MANIFEST {
      let read: Manifest = serde_json::from_slice(&bytes).map_err(|e| ArtifactError::Manifest {
        path: archive.to_path_buf(),
        message: e.to_string(),
      })?;
      if !readable(read.format) {
        return Err(ArtifactError::Format(archive.to_path_buf(), read.format));
      }
      manifest = Some(read);
      continue;
    }
    let out = into.join(&name);
    if let Some(parent) = out.parent() {
      std::fs::create_dir_all(parent).map_err(|e| ArtifactError::Io(parent.to_path_buf(), e))?;
    }
    std::fs::write(&out, &bytes).map_err(|e| ArtifactError::Io(out, e))?;
  }
  let manifest =
    manifest.ok_or_else(|| ArtifactError::Archive(archive.to_path_buf(), format!("no {MANIFEST} at its root")))?;
  manifest.write(into)?;
  Ok(manifest)
}

fn slashed(path: &Path) -> String {
  path.to_string_lossy().replace('\\', "/")
}
