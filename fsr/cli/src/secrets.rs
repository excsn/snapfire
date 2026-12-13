//! `fsr secrets`: a group's key pair and configuration values sealed to it, which every process holding the group's opening key reads.

use std::path::{Path, PathBuf};

use base64::Engine;
use fibre_crypt::seal::{OpeningKey, SealingKey};
use snapfire_fsr_host::config::{SEALED_CONTEXT, SEALED_DECRYPTOR};

use crate::BuildError;

/// What `keygen` wrote.
#[non_exhaustive]
pub struct Made {
  /// The sealing key's file, `<out>.pub`, which whoever seals a value holds.
  pub public: PathBuf,
  pub fingerprint: String,
}

fn refuse(message: String) -> BuildError {
  BuildError::Sites(message)
}

/// Writes a new group key to `out`, readable by its owner only, and its sealing key to `<out>.pub`. Refuses a file that exists.
pub fn keygen(out: &Path) -> Result<Made, BuildError> {
  let public = PathBuf::from(format!("{}.pub", out.display()));
  for path in [out, public.as_path()] {
    if path.exists() {
      return Err(refuse(format!("{} exists; a key is never overwritten", path.display())));
    }
  }
  let key = OpeningKey::generate().map_err(|e| refuse(e.to_string()))?;
  let mut options = std::fs::OpenOptions::new();
  options.write(true).create_new(true);
  #[cfg(unix)]
  std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
  let mut file = options.open(out).map_err(|e| refuse(format!("{}: {e}", out.display())))?;
  std::io::Write::write_all(&mut file, format!("{}\n", key.to_text().as_str()).as_bytes()).map_err(|e| refuse(format!("{}: {e}", out.display())))?;
  std::fs::write(&public, format!("{}\n", key.sealing_key().to_text())).map_err(|e| refuse(format!("{}: {e}", public.display())))?;
  Ok(Made { public, fingerprint: key.sealing_key().fingerprint() })
}

/// `value` sealed to the sealing key in `to` as the TOML that sets `path`, such as `session.key`: the table, then the key as a `.c5encval` naming `key` as the key a host opens it with.
pub fn seal(to: &Path, key: &str, path: &str, value: &[u8]) -> Result<String, BuildError> {
  let (table, name, literal) = sealed(to, key, path, value)?;
  Ok(format!("[{table}]\n{name} = {literal}\n"))
}

/// `seal`, written into the configuration file `into`: the key replaced under its table when it is there, added when it is not, and the table appended when the file has none.
pub fn seal_into(to: &Path, key: &str, path: &str, value: &[u8], into: &Path) -> Result<(), BuildError> {
  let (table, name, literal) = sealed(to, key, path, value)?;
  crate::sites::set_row(into, table, name, &literal, true)
}

fn sealed<'a>(to: &Path, key: &str, path: &'a str, value: &[u8]) -> Result<(&'a str, &'a str, String), BuildError> {
  let (table, name) = path.rsplit_once('.').ok_or_else(|| refuse(format!("`{path}` names no table; give the dotted path, such as session.key")))?;
  let text = std::fs::read_to_string(to).map_err(|e| refuse(format!("{}: {e}", to.display())))?;
  let recipient = SealingKey::from_text(&text).map_err(|e| refuse(format!("{}: {e}", to.display())))?;
  let sealed = recipient.seal(SEALED_CONTEXT, value).map_err(|e| refuse(e.to_string()))?;
  let encoded = base64::engine::general_purpose::STANDARD.encode(sealed);
  Ok((table, name, format!("{{ \".c5encval\" = [\"{SEALED_DECRYPTOR}\", \"{key}\", \"{encoded}\"] }}")))
}
