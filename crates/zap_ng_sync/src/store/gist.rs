// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! [`BlobStore`] over one secret gist (GitHub or Gitee) of its own, described as [`DRIVE_GIST_DESCRIPTION`] and
//! kept apart from the gist that syncs SSH hosts. Each key is one file of the gist (`/` written as `~`, which
//! keys never contain), its bytes base64-encoded, since gist files are text.
//!
//! Meant for small data: a gist is read and written whole by the API, and its files have size limits. A gist has
//! no conditional write, so a precondition is checked by reading the gist just before writing it: two devices
//! writing the same key within that moment can both succeed, the later one winning.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use reqwest::{Client, ClientBuilder, StatusCode};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

use super::{BlobStore, Listed, Precondition, StoreError, Version, Versioned, check_key};
use crate::types::SyncPlatform;

pub const DRIVE_GIST_DESCRIPTION: &str = "ZapNG Drive (encrypted)";

pub struct GistStore {
    platform: SyncPlatform,
    token: String,
    client: Client,
    gist_id: Mutex<Option<String>>,
}

fn file_name(key: &str) -> String {
    key.replace('/', "~")
}

fn key_of(file_name: &str) -> String {
    file_name.replace('~', "/")
}

fn version_of(content: &str) -> Version {
    Version(hex::encode(Sha256::digest(content.as_bytes())))
}

fn holds(precondition: &Precondition, current: Option<&Version>) -> bool {
    match (precondition, current) {
        (Precondition::Any, _) => true,
        (Precondition::Absent, current) => current.is_none(),
        (Precondition::Matches(v), Some(c)) => v == c,
        (Precondition::Matches(_), None) => false,
    }
}

impl GistStore {
    /// `http` carries what holds for every connection of the application, its proxy above all.
    pub fn new(platform: SyncPlatform, token: String, http: ClientBuilder) -> Self {
        let client = http
            .user_agent("ZapNG-Terminal")
            .build()
            .expect("failed to build reqwest client for GistStore");
        Self {
            platform,
            token,
            client,
            gist_id: Mutex::new(None),
        }
    }

    fn auth(&self) -> String {
        match self.platform {
            SyncPlatform::GitHub => format!("Bearer {}", self.token),
            SyncPlatform::Gitee => format!("token {}", self.token),
        }
    }

    async fn check(&self, response: reqwest::Response) -> Result<Value, StoreError> {
        let status = response.status();
        if status.is_success() {
            return Ok(response.json().await?);
        }
        let body = response.text().await.unwrap_or_default();
        Err(match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => StoreError::Unauthorized(body),
            _ => StoreError::Http {
                service: "gist",
                status: status.as_u16(),
                body,
            },
        })
    }

    /// The drive gist's id, found by its description or created (with a placeholder file, since a gist cannot
    /// be empty).
    async fn gist_id(&self) -> Result<String, StoreError> {
        let mut cached = self.gist_id.lock().await;
        if let Some(id) = cached.as_ref() {
            return Ok(id.clone());
        }
        let base = self.platform.base_url();
        for page in 1..=10 {
            let response = self
                .client
                .get(format!("{base}/gists?page={page}&per_page=100"))
                .header("authorization", self.auth())
                .send()
                .await?;
            let gists = self.check(response).await?;
            let Some(list) = gists.as_array() else { break };
            if list.is_empty() {
                break;
            }
            if let Some(id) = list
                .iter()
                .find(|g| g["description"].as_str() == Some(DRIVE_GIST_DESCRIPTION))
                .and_then(|g| g["id"].as_str())
            {
                *cached = Some(id.to_string());
                return Ok(id.to_string());
            }
        }
        let response = self
            .client
            .post(format!("{base}/gists"))
            .header("authorization", self.auth())
            .json(&json!({
                "description": DRIVE_GIST_DESCRIPTION,
                "public": false,
                "files": { "README": { "content": "Encrypted ZapNG Drive data. Do not edit." } }
            }))
            .send()
            .await?;
        let created = self.check(response).await?;
        let id = created["id"]
            .as_str()
            .ok_or_else(|| StoreError::Other("the created gist has no id".into()))?
            .to_string();
        *cached = Some(id.clone());
        Ok(id)
    }

    /// Every data file of the gist: key, stored text, version. Files the API cut short are read from their
    /// raw URL.
    async fn files(&self) -> Result<Vec<(String, String, Version)>, StoreError> {
        let id = self.gist_id().await?;
        let response = self
            .client
            .get(format!("{}/gists/{id}", self.platform.base_url()))
            .header("authorization", self.auth())
            .send()
            .await?;
        let gist = self.check(response).await?;
        let mut out = Vec::new();
        if let Some(files) = gist["files"].as_object() {
            for (name, file) in files {
                if name == "README" {
                    continue;
                }
                let content = if file["truncated"].as_bool() == Some(true) {
                    let raw = file["raw_url"].as_str().ok_or_else(|| {
                        StoreError::Other("truncated gist file without raw_url".into())
                    })?;
                    self.client
                        .get(raw)
                        .header("authorization", self.auth())
                        .send()
                        .await?
                        .text()
                        .await?
                } else {
                    file["content"].as_str().unwrap_or_default().to_string()
                };
                let version = version_of(&content);
                out.push((key_of(name), content, version));
            }
        }
        Ok(out)
    }

    async fn patch(&self, files: Value) -> Result<(), StoreError> {
        let id = self.gist_id().await?;
        let response = self
            .client
            .patch(format!("{}/gists/{id}", self.platform.base_url()))
            .header("authorization", self.auth())
            .json(&json!({ "files": files }))
            .send()
            .await?;
        self.check(response).await.map(|_| ())
    }
}

impl BlobStore for GistStore {
    async fn get(&self, key: &str) -> Result<Option<Versioned>, StoreError> {
        check_key(key)?;
        for (k, content, version) in self.files().await? {
            if k == key {
                let data = BASE64
                    .decode(content.trim())
                    .map_err(|e| StoreError::Other(format!("gist file {key}: {e}")))?;
                return Ok(Some(Versioned { data, version }));
            }
        }
        Ok(None)
    }

    async fn put(
        &self,
        key: &str,
        data: Vec<u8>,
        precondition: Precondition,
    ) -> Result<Version, StoreError> {
        check_key(key)?;
        if precondition != Precondition::Any {
            let current = self
                .files()
                .await?
                .into_iter()
                .find(|(k, _, _)| k == key)
                .map(|(_, _, v)| v);
            if !holds(&precondition, current.as_ref()) {
                return Err(StoreError::Conflict);
            }
        }
        let content = BASE64.encode(&data);
        let version = version_of(&content);
        self.patch(json!({ file_name(key): { "content": content } }))
            .await?;
        Ok(version)
    }

    async fn delete(&self, key: &str, precondition: Precondition) -> Result<(), StoreError> {
        check_key(key)?;
        let current = self
            .files()
            .await?
            .into_iter()
            .find(|(k, _, _)| k == key)
            .map(|(_, _, v)| v);
        if !holds(&precondition, current.as_ref()) && precondition != Precondition::Any {
            return Err(StoreError::Conflict);
        }
        if current.is_none() {
            return Ok(());
        }
        self.patch(json!({ file_name(key): Value::Null })).await
    }

    async fn list(&self, prefix: &str) -> Result<Vec<Listed>, StoreError> {
        Ok(self
            .files()
            .await?
            .into_iter()
            .filter(|(k, _, _)| k.starts_with(prefix))
            .map(|(key, _, version)| Listed { key, version })
            .collect())
    }
}

#[cfg(test)]
#[path = "gist_tests.rs"]
mod tests;
