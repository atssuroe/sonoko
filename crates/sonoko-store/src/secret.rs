//! Secrets at rest (bible, "Security"): API keys and passwords for Shoko, Prowlarr and the download clients are
//! sealed with AES-256-GCM before they reach the database, and opened only to call those services.
//!
//! The key comes from `SONOKO_SECRET_KEY`: any text of at least 32 characters (the bible suggests 32 random bytes in
//! base64). It is hashed with SHA-256 to make the AES key, so its exact format does not matter.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rand::Rng;
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Sealed values start with this, so a later format can sit next to it.
const PREFIX: &str = "v1:";

/// The shortest key text accepted.
pub const MIN_KEY_LEN: usize = 32;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SecretError {
    #[error("the secret key must be at least {MIN_KEY_LEN} characters")]
    KeyTooShort,
    /// The value is damaged or was sealed with another key.
    #[error("a stored secret cannot be opened: it was saved with another SONOKO_SECRET_KEY, or is damaged")]
    CannotOpen,
}

/// Seals and opens secrets. Cheap to clone.
#[derive(Clone)]
pub struct SecretBox {
    cipher: Aes256Gcm,
}

impl std::fmt::Debug for SecretBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretBox(********)")
    }
}

impl SecretBox {
    /// A box for the key text.
    pub fn new(key_text: &str) -> Result<Self, SecretError> {
        let key_text = key_text.trim();
        if key_text.len() < MIN_KEY_LEN {
            return Err(SecretError::KeyTooShort);
        }
        let digest = Sha256::digest(key_text.as_bytes());
        Ok(Self { cipher: Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&digest)) })
    }

    /// New key text: 32 random bytes in base64.
    pub fn generate_key_text() -> String {
        let bytes: [u8; 32] = rand::rng().random();
        STANDARD.encode(bytes)
    }

    /// Seals a value: `v1:` and the base64 of a random 96-bit nonce followed by the ciphertext.
    pub fn seal(&self, plain: &str) -> String {
        let nonce_bytes: [u8; 12] = rand::rng().random();
        let sealed = self.cipher.encrypt(Nonce::from_slice(&nonce_bytes), plain.as_bytes()).expect("AES-GCM sealing does not fail");
        let mut out = nonce_bytes.to_vec();
        out.extend(sealed);
        format!("{PREFIX}{}", STANDARD.encode(out))
    }

    pub fn open(&self, sealed: &str) -> Result<String, SecretError> {
        let bytes = sealed.strip_prefix(PREFIX).and_then(|data| STANDARD.decode(data).ok()).ok_or(SecretError::CannotOpen)?;
        if bytes.len() < 12 {
            return Err(SecretError::CannotOpen);
        }
        let (nonce, data) = bytes.split_at(12);
        let plain = self.cipher.decrypt(Nonce::from_slice(nonce), data).map_err(|_| SecretError::CannotOpen)?;
        String::from_utf8(plain).map_err(|_| SecretError::CannotOpen)
    }

    /// Seals a value unless it is empty: an empty secret is stored as `NULL`.
    pub fn seal_optional(&self, plain: &str) -> Option<String> {
        (!plain.is_empty()).then(|| self.seal(plain))
    }

    /// Opens a stored value; `NULL` is the empty secret.
    pub fn open_optional(&self, sealed: Option<&str>) -> Result<String, SecretError> {
        sealed.map_or(Ok(String::new()), |sealed| self.open(sealed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_and_opens() {
        let secrets = SecretBox::new(&SecretBox::generate_key_text()).unwrap();
        let sealed = secrets.seal("hunter2");
        assert!(sealed.starts_with("v1:"));
        assert!(!sealed.contains("hunter2"));
        assert_eq!(secrets.open(&sealed).unwrap(), "hunter2");
        // A fresh nonce each time.
        assert_ne!(secrets.seal("hunter2"), sealed);
        assert_eq!(secrets.open_optional(None).unwrap(), "");
        assert_eq!(secrets.seal_optional(""), None);
    }

    #[test]
    fn another_key_or_damage_cannot_open() {
        let one = SecretBox::new("one key that is long enough to be accepted").unwrap();
        let two = SecretBox::new("two key that is long enough to be accepted").unwrap();
        let sealed = one.seal("secret");
        assert_eq!(two.open(&sealed), Err(SecretError::CannotOpen));
        let mut damaged = sealed.clone();
        damaged.pop();
        damaged.push('A');
        assert_eq!(one.open(&damaged), Err(SecretError::CannotOpen));
        assert_eq!(one.open("plain text"), Err(SecretError::CannotOpen));
        assert_eq!(SecretBox::new("short").unwrap_err(), SecretError::KeyTooShort);
    }
}
