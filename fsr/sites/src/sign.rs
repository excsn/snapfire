//! Hybrid Ed25519 and ML-DSA-65 signatures over an artifact's identity and content hash, through fibre_crypt, and the check a receiving side runs against the keys it trusts.

use std::path::Path;

use fibre_crypt::sign::{SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::artifact::{ArtifactKind, Manifest};

pub use fibre_crypt::sign::{FINGERPRINT_PREFIX, PUBLIC_PREFIX, SECRET_PREFIX};

/// The fibre_crypt context every artifact signature is made under.
const CONTEXT: &[u8] = b"snapfire-artifact";

/// One signature a manifest carries: the signing key's public text form and the signature in base64.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Signature {
  pub key: String,
  pub signature: String,
}

/// A publisher's private key.
pub struct Signer {
  key: SigningKey,
  public: String,
  fingerprint: String,
}

impl Signer {
  /// A new key, with its private text form to keep.
  pub fn generate() -> Result<(String, Signer), String> {
    let key = SigningKey::generate().map_err(|e| e.to_string())?;
    let text = key.to_text().to_string();
    Ok((text, Self::of(key)))
  }

  fn of(key: SigningKey) -> Signer {
    let public = key.verifying_key().to_text();
    let fingerprint = key.verifying_key().fingerprint();
    Signer { key, public, fingerprint }
  }

  /// The key from its private text form, `ed25519-mldsa65-secret:<base64>`.
  pub fn from_text(text: &str) -> Result<Signer, String> {
    SigningKey::from_text(text).map(Self::of).map_err(|e| e.to_string())
  }

  /// The key from the file at `path`, which holds its private text form.
  pub fn from_file(path: &Path) -> Result<Signer, String> {
    let text = zeroize::Zeroizing::new(std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?);
    Self::from_text(&text).map_err(|e| format!("{}: {e}", path.display()))
  }

  /// The public key's text form, `ed25519-mldsa65:<base64>`, which every signature carries.
  pub fn public_key(&self) -> &str {
    &self.public
  }

  /// `sha256:<hex>`, what a receiving side lists in `trust`.
  pub fn fingerprint(&self) -> &str {
    &self.fingerprint
  }

  /// The signature over `manifest`'s kind, name, version and hash.
  pub fn sign(&self, manifest: &Manifest) -> Result<Signature, String> {
    let signed = self.key.sign(CONTEXT, &message(manifest.kind, &manifest.name, &manifest.version, &manifest.hash)).map_err(|e| e.to_string())?;
    Ok(Signature { key: self.public.clone(), signature: signed.to_text() })
  }
}

/// The fingerprint of a public key's text form, `None` when it is not one.
pub fn fingerprint_of(key: &str) -> Option<String> {
  VerifyingKey::from_text(key).ok().map(|key| key.fingerprint())
}

/// The bytes a signature covers. The version is in them, so a signature for one version does not vouch for another.
fn message(kind: ArtifactKind, name: &str, version: &str, hash: &str) -> Vec<u8> {
  let kind = match kind {
    ArtifactKind::Site => "site",
    ArtifactKind::Shell => "shell",
  };
  format!("{kind}\n{name}\n{version}\n{hash}\n").into_bytes()
}

/// Checks the artifact at `dir`, whose content hashes to `hash`, against `trust`, a list of key fingerprints. Every signature it carries has to match its content, whatever the policy. With `trust` set, one of them has to be by a listed key. With `required`, an artifact with no signature is refused. Answers the fingerprint of the key that vouched for it, `None` for an unsigned artifact allowed through.
pub fn check(dir: &Path, hash: &str, trust: &[String], required: bool) -> Result<Option<String>, String> {
  let manifest = Manifest::read(dir).map_err(|e| e.to_string())?;
  let Some(manifest) = manifest else {
    return match required {
      true => Err(format!("{} is unsigned: it has no manifest, and signatures are required", dir.display())),
      false => Ok(None),
    };
  };
  check_manifest(&manifest, hash, trust, required)
}

/// `check` over a manifest already read, such as the one at an archive's root before it is unpacked; `hash` is the content hash the install then verifies.
pub fn check_manifest(manifest: &Manifest, hash: &str, trust: &[String], required: bool) -> Result<Option<String>, String> {
  let named = format!("{} {}", manifest.name, manifest.version);
  let mut by = Vec::new();
  for signed in &manifest.signatures {
    by.push(verify(manifest, hash, signed).map_err(|(key, why)| format!("{named}: the signature by {key} does not match its content: {why}"))?);
  }
  if manifest.signatures.is_empty() {
    return match required {
      true => Err(format!("{named} is unsigned, and signatures are required")),
      false => Ok(None),
    };
  }
  if trust.is_empty() {
    return match required {
      true => Err(format!("{named}: signatures are required and no key is trusted for it")),
      false => Ok(by.first().cloned()),
    };
  }
  match by.iter().find(|fingerprint| trust.contains(fingerprint)) {
    Some(fingerprint) => Ok(Some(fingerprint.clone())),
    None => Err(format!("{named} is signed by {}, which is not a trusted key", by.join(", "))),
  }
}

/// The fingerprint of the key that made `signed`, once it verifies; a key that does not parse is named by the start of its text.
fn verify(manifest: &Manifest, hash: &str, signed: &Signature) -> Result<String, (String, String)> {
  let key = VerifyingKey::from_text(&signed.key).map_err(|e| (signed.key.chars().take(32).collect::<String>() + "...", e.to_string()))?;
  let fingerprint = key.fingerprint();
  let signature = fibre_crypt::sign::Signature::from_text(&signed.signature).map_err(|e| (fingerprint.clone(), e.to_string()))?;
  key.verify(CONTEXT, &message(manifest.kind, &manifest.name, &manifest.version, hash), &signature).map_err(|e| (fingerprint.clone(), e.to_string()))?;
  Ok(fingerprint)
}
