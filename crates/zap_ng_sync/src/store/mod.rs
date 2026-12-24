// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Storage for synced objects: a small key-value interface over the user's own storage, with three backends
//! (S3 or an S3-compatible service, WebDAV, a GitHub or Gitee gist) and an encrypting wrapper that keeps the
//! storage from ever seeing plaintext.
//!
//! The interface is what Warp Drive's sync needs and no more: read a value with its version, write it only if
//! the stored version is still the one the writer read (or only if nothing is stored yet), delete, and list the
//! keys under a prefix. Every backend maps the version to what the service offers: S3's and WebDAV's ETags, the
//! gist's revision. See `docs/drive-sync.md` for how the sync engine lays objects out on top of it.

pub mod encrypted;
pub mod gist;
pub mod memory;
pub mod s3;
pub mod webdav;
mod xml;

use std::future::Future;

use thiserror::Error;

/// The version a backend gives a stored value: an opaque token compared only for equality.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Version(pub String);

/// A stored value and the version it had when read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Versioned {
    pub data: Vec<u8>,
    pub version: Version,
}

/// When a write or delete may go ahead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Precondition {
    /// Whatever is stored.
    Any,
    /// Only when nothing is stored under the key.
    Absent,
    /// Only when the stored value still has this version.
    Matches(Version),
}

/// One key found by [`BlobStore::list`]. Its `version` is a change token: it changes when the stored value does
/// (on WebDAV, as far as the server's ETags tell), and is compared only with the tokens of other listings, never
/// with the versions [`BlobStore::get`] and [`BlobStore::put`] give: S3's and the gist's are the same, WebDAV's are
/// not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub key: String,
    pub version: Version,
}

#[derive(Debug, Error)]
pub enum StoreError {
    /// The precondition did not hold: someone else wrote or deleted the key since it was read.
    #[error("the stored value changed since it was read")]
    Conflict,
    /// The service refused the credentials.
    #[error("access denied: {0}")]
    Unauthorized(String),
    /// The configuration cannot work (a missing bucket, a malformed endpoint).
    #[error("invalid configuration: {0}")]
    Config(String),
    /// The value cannot be decrypted with the passphrase given.
    #[error("cannot decrypt: {0}")]
    Decrypt(String),
    /// The service answered with something unexpected.
    #[error("{service} error: HTTP {status}: {body}")]
    Http {
        service: &'static str,
        status: u16,
        body: String,
    },
    #[error("network error: {0}")]
    Network(String),
    #[error("{0}")]
    Other(String),
}

impl From<reqwest::Error> for StoreError {
    fn from(e: reqwest::Error) -> Self {
        StoreError::Network(e.to_string())
    }
}

/// Gives the client for a request that is sent now. The client carries what holds for every connection
/// of the application, its proxy above all, and is another one once that has changed.
pub type HttpClient = Box<dyn Fn() -> reqwest::Client + Send + Sync>;

/// A key-value store with versioned, conditional writes. Keys are `/`-separated paths of ASCII letters, digits,
/// `-`, `_` and `.`, which every backend can use as an object or file name as it is.
pub trait BlobStore: Send + Sync {
    /// Reads the value under `key`, or `None` when there is none.
    fn get(&self, key: &str) -> impl Future<Output = Result<Option<Versioned>, StoreError>> + Send;

    /// Writes `data` under `key` if `precondition` holds, returning the new version.
    fn put(
        &self,
        key: &str,
        data: Vec<u8>,
        precondition: Precondition,
    ) -> impl Future<Output = Result<Version, StoreError>> + Send;

    /// Deletes `key` if `precondition` holds. Deleting a key that is not there succeeds under
    /// [`Precondition::Any`].
    fn delete(
        &self,
        key: &str,
        precondition: Precondition,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Lists the keys that start with `prefix`, with their versions, in no particular order.
    fn list(&self, prefix: &str) -> impl Future<Output = Result<Vec<Listed>, StoreError>> + Send;
}

/// Whether `key` is one every backend can store as it is.
pub fn is_valid_key(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with('/')
        && !key.ends_with('/')
        && !key.contains("//")
        && key.split('/').all(|part| part != "." && part != "..")
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
}

fn check_key(key: &str) -> Result<(), StoreError> {
    if is_valid_key(key) {
        Ok(())
    } else {
        Err(StoreError::Config(format!("invalid key {key:?}")))
    }
}

/// The store the user chose, as one type the sync engine can hold.
pub enum AnyStore {
    S3(s3::S3Store),
    WebDav(webdav::WebDavStore),
    Gist(gist::GistStore),
    Memory(memory::MemoryStore),
}

impl BlobStore for AnyStore {
    async fn get(&self, key: &str) -> Result<Option<Versioned>, StoreError> {
        match self {
            AnyStore::S3(s) => s.get(key).await,
            AnyStore::WebDav(s) => s.get(key).await,
            AnyStore::Gist(s) => s.get(key).await,
            AnyStore::Memory(s) => s.get(key).await,
        }
    }

    async fn put(
        &self,
        key: &str,
        data: Vec<u8>,
        precondition: Precondition,
    ) -> Result<Version, StoreError> {
        match self {
            AnyStore::S3(s) => s.put(key, data, precondition).await,
            AnyStore::WebDav(s) => s.put(key, data, precondition).await,
            AnyStore::Gist(s) => s.put(key, data, precondition).await,
            AnyStore::Memory(s) => s.put(key, data, precondition).await,
        }
    }

    async fn delete(&self, key: &str, precondition: Precondition) -> Result<(), StoreError> {
        match self {
            AnyStore::S3(s) => s.delete(key, precondition).await,
            AnyStore::WebDav(s) => s.delete(key, precondition).await,
            AnyStore::Gist(s) => s.delete(key, precondition).await,
            AnyStore::Memory(s) => s.delete(key, precondition).await,
        }
    }

    async fn list(&self, prefix: &str) -> Result<Vec<Listed>, StoreError> {
        match self {
            AnyStore::S3(s) => s.list(prefix).await,
            AnyStore::WebDav(s) => s.list(prefix).await,
            AnyStore::Gist(s) => s.list(prefix).await,
            AnyStore::Memory(s) => s.list(prefix).await,
        }
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
