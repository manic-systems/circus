//! Shared Nix narinfo fingerprint signing.

use std::path::Path;

use hallmark::sign::{KeyError, SecretKey};
use misstep::{Result, ResultExt as _, report};

/// Read a Nix-format `<name>:<base64 secret>` signing key from disk.
///
/// # Errors
///
/// Returns an error when the file cannot be read, or the key is malformed or
/// its public half does not match its seed.
pub async fn read_signing_key(path: &Path) -> Result<SecretKey> {
  let raw = tokio::fs::read_to_string(path)
    .await
    .with_context(|| format!("read signing key {}", path.display()))?;
  raw
    .trim()
    .parse::<SecretKey>()
    .map_err(|e| report!("invalid signing key: {}", describe_key_error(&e)))
}

/// Describe a [`KeyError`] without echoing the offending key material, which
/// `KeyError`'s own `Display`/`Debug` would include.
#[must_use]
pub fn describe_key_error(error: &KeyError) -> String {
  match *error {
    KeyError::MissingSeparator { .. } => "missing ':' separator".to_owned(),
    KeyError::EmptyName { .. } => "empty key name".to_owned(),
    KeyError::InvalidBase64 { .. } => "payload is not valid base64".to_owned(),
    KeyError::InvalidSize { got, want } => {
      format!("key has invalid size {got}, want {want}")
    },
    KeyError::InvalidKey { .. } => {
      "payload is not a valid Ed25519 key".to_owned()
    },
  }
}

/// Sign the canonical Nix narinfo fingerprint, returning
/// `<name>:<base64 signature>`. References are signed as a sorted set to match
/// Nix's verification.
#[must_use]
pub fn sign_narinfo(
  key: &SecretKey,
  store_path: &str,
  nar_hash: &str,
  nar_size: i64,
  references: &[String],
) -> String {
  let mut sorted_refs = references.to_vec();
  sorted_refs.sort();
  let fingerprint = format!(
    "1;{store_path};{nar_hash};{nar_size};{}",
    sorted_refs.join(",")
  );
  key.sign(&fingerprint).to_string()
}
