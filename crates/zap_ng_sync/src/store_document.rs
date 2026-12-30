// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The synced document kept in the user's own storage instead of a gist: one value of a [`BlobStore`], which for
//! Drive sync's storage (S3, WebDAV or a gist) is the encrypted one, so the hosts and user names of the SSH
//! profiles never leave the device in plain text.

use std::sync::Mutex;

use crate::gist_client::{GistClient, GistClientError, GistOps};
use crate::store::{BlobStore, Precondition, StoreError, Version};
use crate::types::SyncPlatform;

/// Where the document is kept, beside Drive's own `objects/` and `unique/`.
pub const DOCUMENT_KEY: &str = "ssh/profiles.json";

/// [`GistOps`] over one value of a store. The "gist" is the value under [`DOCUMENT_KEY`], and the token is not
/// looked at: the store was opened with what it needs.
///
/// A write goes ahead only if the value is still the one last read, so that of two devices uploading at once the
/// later one is told instead of replacing what the first one wrote.
pub struct StoreDocument<S: BlobStore> {
    store: S,
    read: Mutex<Option<Version>>,
}

impl<S: BlobStore> StoreDocument<S> {
    pub fn new(store: S) -> Self {
        Self {
            store,
            read: Mutex::new(None),
        }
    }

    fn remember(&self, version: Option<Version>) {
        *self.read.lock().unwrap() = version;
    }

    async fn write(
        &self,
        content: String,
        precondition: Precondition,
    ) -> Result<(), GistClientError> {
        let version = self
            .store
            .put(DOCUMENT_KEY, content.into_bytes(), precondition)
            .await?;
        self.remember(Some(version));
        Ok(())
    }
}

impl From<StoreError> for GistClientError {
    fn from(error: StoreError) -> Self {
        GistClientError::Store(error.to_string())
    }
}

impl<S: BlobStore> GistOps for StoreDocument<S> {
    /// Opening the store has checked the credentials and the passphrase already.
    async fn validate_token(
        &self,
        platform: SyncPlatform,
        _token: String,
    ) -> Result<String, GistClientError> {
        Ok(platform.label().to_string())
    }

    async fn find_gist(
        &self,
        _platform: SyncPlatform,
        _token: String,
    ) -> Result<Option<String>, GistClientError> {
        let stored = self.store.get(DOCUMENT_KEY).await?;
        let found = stored.is_some();
        self.remember(stored.map(|value| value.version));
        Ok(found.then(|| DOCUMENT_KEY.to_string()))
    }

    async fn create_gist(
        &self,
        _platform: SyncPlatform,
        _token: String,
        content: String,
    ) -> Result<String, GistClientError> {
        self.write(content, Precondition::Absent).await?;
        Ok(DOCUMENT_KEY.to_string())
    }

    async fn update_gist(
        &self,
        _platform: SyncPlatform,
        _token: String,
        _gist_id: String,
        content: String,
    ) -> Result<(), GistClientError> {
        let read = self.read.lock().unwrap().clone();
        let precondition = read.map_or(Precondition::Any, Precondition::Matches);
        self.write(content, precondition).await
    }

    async fn get_gist_content(
        &self,
        _platform: SyncPlatform,
        _token: String,
        _gist_id: String,
    ) -> Result<String, GistClientError> {
        let stored = self
            .store
            .get(DOCUMENT_KEY)
            .await?
            .ok_or(GistClientError::NotFound)?;
        self.remember(Some(stored.version));
        String::from_utf8(stored.data).map_err(|error| GistClientError::Store(error.to_string()))
    }
}

/// Where the synced document is kept, as one type the sync engine can hold.
pub enum SyncClient<S: BlobStore> {
    /// A gist of its own on GitHub or Gitee.
    Gist(GistClient),
    /// The storage of Drive sync.
    Store(StoreDocument<S>),
}

impl<S: BlobStore> GistOps for SyncClient<S> {
    async fn validate_token(
        &self,
        platform: SyncPlatform,
        token: String,
    ) -> Result<String, GistClientError> {
        match self {
            Self::Gist(client) => client.validate_token(platform, &token).await,
            Self::Store(document) => document.validate_token(platform, token).await,
        }
    }

    async fn find_gist(
        &self,
        platform: SyncPlatform,
        token: String,
    ) -> Result<Option<String>, GistClientError> {
        match self {
            Self::Gist(client) => client.find_gist(platform, &token).await,
            Self::Store(document) => document.find_gist(platform, token).await,
        }
    }

    async fn create_gist(
        &self,
        platform: SyncPlatform,
        token: String,
        content: String,
    ) -> Result<String, GistClientError> {
        match self {
            Self::Gist(client) => client.create_gist(platform, &token, &content).await,
            Self::Store(document) => document.create_gist(platform, token, content).await,
        }
    }

    async fn update_gist(
        &self,
        platform: SyncPlatform,
        token: String,
        gist_id: String,
        content: String,
    ) -> Result<(), GistClientError> {
        match self {
            Self::Gist(client) => {
                client
                    .update_gist(platform, &token, &gist_id, &content)
                    .await
            }
            Self::Store(document) => {
                document
                    .update_gist(platform, token, gist_id, content)
                    .await
            }
        }
    }

    async fn get_gist_content(
        &self,
        platform: SyncPlatform,
        token: String,
        gist_id: String,
    ) -> Result<String, GistClientError> {
        match self {
            Self::Gist(client) => client.get_gist_content(platform, &token, &gist_id).await,
            Self::Store(document) => document.get_gist_content(platform, token, gist_id).await,
        }
    }
}

#[cfg(test)]
#[path = "store_document_tests.rs"]
mod tests;
