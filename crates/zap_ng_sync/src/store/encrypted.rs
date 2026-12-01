// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! End-to-end encryption over any [`BlobStore`]: values are encrypted with AES-256-GCM before they leave the
//! device, with a key derived from the user's sync passphrase by PBKDF2-HMAC-SHA256. The storage sees only
//! ciphertext and the keys (which the sync engine makes opaque ids).
//!
//! The salt, the iteration count and a check value live unencrypted under [`KEY_INFO`], written by the first
//! device and read by every other, so that all devices derive the same key and a wrong passphrase is told apart
//! from damaged data. Each value is `nonce (12 bytes) || ciphertext`, with the value's key as associated data, so
//! that a value moved to another key fails to decrypt.

use aes_gcm::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::{Deserialize, Serialize};

use super::{BlobStore, Listed, Precondition, StoreError, Version, Versioned};

/// Where the key derivation parameters are kept, unencrypted.
pub const KEY_INFO: &str = "keyinfo.json";

/// OWASP's 2023 recommendation for PBKDF2-HMAC-SHA256.
pub const DEFAULT_ITERATIONS: u32 = 600_000;

const CHECK_PLAINTEXT: &[u8] = b"zap-ng drive key check";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyInfo {
    pub version: u32,
    pub kdf: String,
    pub iterations: u32,
    /// Base64.
    pub salt: String,
    /// Base64 of `nonce || AES-GCM(CHECK_PLAINTEXT)`.
    pub check: String,
}

pub struct EncryptedStore<S: BlobStore> {
    inner: S,
    cipher: Aes256Gcm,
}

fn derive(passphrase: &str, salt: &[u8], iterations: u32) -> Aes256Gcm {
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(passphrase.as_bytes(), salt, iterations, &mut key);
    Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key))
}

fn seal(cipher: &Aes256Gcm, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, StoreError> {
    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|e| StoreError::Other(format!("encrypt: {e}")))?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn open(cipher: &Aes256Gcm, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, StoreError> {
    if sealed.len() < 12 {
        return Err(StoreError::Decrypt("value too short".into()));
    }
    let (nonce, ciphertext) = sealed.split_at(12);
    cipher
        .decrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| StoreError::Decrypt("wrong passphrase or damaged value".into()))
}

impl<S: BlobStore> EncryptedStore<S> {
    /// Opens the store with `passphrase`: reads the key derivation parameters, or writes new ones when the store
    /// has none (the first device), and checks that the passphrase is the one they were made with.
    pub async fn open(inner: S, passphrase: &str) -> Result<Self, StoreError> {
        Self::open_with_iterations(inner, passphrase, DEFAULT_ITERATIONS).await
    }

    /// [`Self::open`] with the iteration count a new store gets; tests use a small one.
    pub async fn open_with_iterations(
        inner: S,
        passphrase: &str,
        iterations: u32,
    ) -> Result<Self, StoreError> {
        if passphrase.is_empty() {
            return Err(StoreError::Config("the sync passphrase is empty".into()));
        }
        let info = match inner.get(KEY_INFO).await? {
            Some(v) => serde_json::from_slice::<KeyInfo>(&v.data)
                .map_err(|e| StoreError::Other(format!("{KEY_INFO}: {e}")))?,
            None => {
                let salt: [u8; 16] = rand::random();
                let cipher = derive(passphrase, &salt, iterations);
                let info = KeyInfo {
                    version: 1,
                    kdf: "pbkdf2-hmac-sha256".into(),
                    iterations,
                    salt: BASE64.encode(salt),
                    check: BASE64.encode(seal(&cipher, KEY_INFO.as_bytes(), CHECK_PLAINTEXT)?),
                };
                let bytes = serde_json::to_vec_pretty(&info)
                    .map_err(|e| StoreError::Other(e.to_string()))?;
                match inner.put(KEY_INFO, bytes, Precondition::Absent).await {
                    Ok(_) => info,
                    // Another device made it first: use theirs.
                    Err(StoreError::Conflict) => {
                        let v = inner
                            .get(KEY_INFO)
                            .await?
                            .ok_or_else(|| StoreError::Other(format!("{KEY_INFO} vanished")))?;
                        serde_json::from_slice(&v.data)
                            .map_err(|e| StoreError::Other(format!("{KEY_INFO}: {e}")))?
                    }
                    Err(e) => return Err(e),
                }
            }
        };
        if info.kdf != "pbkdf2-hmac-sha256" {
            return Err(StoreError::Config(format!(
                "unknown key derivation {:?}",
                info.kdf
            )));
        }
        let salt = BASE64
            .decode(&info.salt)
            .map_err(|e| StoreError::Other(format!("salt: {e}")))?;
        let check = BASE64
            .decode(&info.check)
            .map_err(|e| StoreError::Other(format!("check: {e}")))?;
        let cipher = derive(passphrase, &salt, info.iterations);
        match open(&cipher, KEY_INFO.as_bytes(), &check) {
            Ok(plain) if plain == CHECK_PLAINTEXT => Ok(Self { inner, cipher }),
            _ => Err(StoreError::Decrypt("wrong sync passphrase".into())),
        }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }
}

impl<S: BlobStore> BlobStore for EncryptedStore<S> {
    async fn get(&self, key: &str) -> Result<Option<Versioned>, StoreError> {
        match self.inner.get(key).await? {
            Some(v) => Ok(Some(Versioned {
                data: open(&self.cipher, key.as_bytes(), &v.data)?,
                version: v.version,
            })),
            None => Ok(None),
        }
    }

    async fn put(
        &self,
        key: &str,
        data: Vec<u8>,
        precondition: Precondition,
    ) -> Result<Version, StoreError> {
        let sealed = seal(&self.cipher, key.as_bytes(), &data)?;
        self.inner.put(key, sealed, precondition).await
    }

    async fn delete(&self, key: &str, precondition: Precondition) -> Result<(), StoreError> {
        self.inner.delete(key, precondition).await
    }

    async fn list(&self, prefix: &str) -> Result<Vec<Listed>, StoreError> {
        Ok(self
            .inner
            .list(prefix)
            .await?
            .into_iter()
            .filter(|l| l.key != KEY_INFO)
            .collect())
    }
}

#[cfg(test)]
#[path = "encrypted_tests.rs"]
mod tests;
