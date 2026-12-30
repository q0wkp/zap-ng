// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! [`BlobStore`] over WebDAV (Nextcloud, ownCloud, Synology, Apache mod_dav, rclone serve, ...). Keys are files
//! under a base folder; `/` in a key is a sub-folder, made with MKCOL when a write finds it missing. Versions are
//! SHA-256 hashes of the stored bytes (see [`version_of`]); a listing gives the server's ETags, which serve only
//! to see that a file changed. Conditional writes check the version themselves and also send `If-Match` or
//! `If-None-Match: *` (RFC 4918 and RFC 7232) for the servers that honour them, and
//! listings walk the folders one PROPFIND level at a time, since many servers refuse `Depth: infinity`.

use percent_encoding::percent_decode_str;
use reqwest::{Method, StatusCode};
use sha2::{Digest, Sha256};
use url::Url;

use super::{
    BlobStore, HttpClient, Listed, Precondition, StoreError, Version, Versioned, check_key, xml,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebDavConfig {
    /// The folder that holds everything ZapNG stores, e.g.
    /// `https://cloud.example.com/remote.php/dav/files/<user>/ZapNG`.
    pub url: String,
    pub username: String,
    pub password: String,
}

pub struct WebDavStore {
    base: Url,
    config: WebDavConfig,
    http: HttpClient,
}

const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:getetag/><d:resourcetype/></d:prop></d:propfind>"#;

impl WebDavStore {
    pub fn new(config: WebDavConfig, http: HttpClient) -> Result<Self, StoreError> {
        let mut base = Url::parse(&config.url)
            .map_err(|e| StoreError::Config(format!("URL {:?}: {e}", config.url)))?;
        if !base.path().ends_with('/') {
            let path = format!("{}/", base.path());
            base.set_path(&path);
        }
        Ok(Self { base, config, http })
    }

    fn url(&self, key: &str) -> Result<Url, StoreError> {
        self.base
            .join(key)
            .map_err(|e| StoreError::Config(format!("URL for {key:?}: {e}")))
    }

    fn request(&self, method: Method, url: Url) -> reqwest::RequestBuilder {
        (self.http)()
            .request(method, url)
            .basic_auth(&self.config.username, Some(&self.config.password))
    }

    /// Makes the base folder and the folders a key needs, outermost first. A folder that already exists answers
    /// 405; the base folder's own parent must exist.
    async fn make_parents(&self, key: &str) -> Result<(), StoreError> {
        let parts: Vec<&str> = key.split('/').collect();
        let mut folders = vec![String::new()];
        folders.extend((1..parts.len()).map(|depth| format!("{}/", parts[..depth].join("/"))));
        for folder in folders {
            let response = self
                .request(Method::from_bytes(b"MKCOL").unwrap(), self.url(&folder)?)
                .send()
                .await?;
            let status = response.status();
            if !(status.is_success() || status == StatusCode::METHOD_NOT_ALLOWED) {
                return Err(failure(response).await);
            }
        }
        Ok(())
    }

    async fn propfind(
        &self,
        folder: &str,
    ) -> Result<Vec<(String, Option<String>, bool)>, StoreError> {
        let response = self
            .request(Method::from_bytes(b"PROPFIND").unwrap(), self.url(folder)?)
            .header("depth", "1")
            .header("content-type", "application/xml")
            .body(PROPFIND_BODY)
            .send()
            .await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(vec![]);
        }
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        let body = response.text().await?;
        parse_propfind(&body, self.base.path())
    }
}

/// The entries of a PROPFIND answer: their keys relative to the base folder (folders end with `/`, the base
/// itself is left out), their ETags, and whether they are folders.
pub(crate) fn parse_propfind(
    body: &str,
    base_path: &str,
) -> Result<Vec<(String, Option<String>, bool)>, StoreError> {
    let mut out = Vec::new();
    for rec in xml::records(body, "response", &["href", "getetag", "collection"])? {
        let Some(href) = &rec[0] else { continue };
        // An href may be a full URL or a path.
        let path = match Url::parse(href) {
            Ok(url) => url.path().to_string(),
            Err(_) => href.clone(),
        };
        let path = percent_decode_str(&path).decode_utf8_lossy().into_owned();
        let base = percent_decode_str(base_path)
            .decode_utf8_lossy()
            .into_owned();
        let Some(rel) = path.strip_prefix(&base) else {
            continue;
        };
        if rel.is_empty() {
            continue;
        }
        let is_folder = rel.ends_with('/') || body_says_collection(&rec);
        out.push((rel.to_string(), rec[1].clone(), is_folder));
    }
    Ok(out)
}

fn body_says_collection(rec: &[Option<String>]) -> bool {
    // `<d:collection/>` is empty, so its text is never seen; an element with text would mean the same.
    rec[2].is_some()
}

async fn failure(response: reqwest::Response) -> StoreError {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    match status {
        StatusCode::PRECONDITION_FAILED => StoreError::Conflict,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => StoreError::Unauthorized(body),
        _ => StoreError::Http {
            service: "WebDAV",
            status: status.as_u16(),
            body,
        },
    }
}

fn etag(response: &reqwest::Response) -> Option<String> {
    response
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

/// Whether `If-Match` can ever match this ETag: it compares strongly, so a weak one is always refused (RFC 7232
/// 3.1). Apache gives a weak ETag to a file written within the last second.
fn is_strong(etag: &str) -> bool {
    !etag.starts_with("W/")
}

/// The version of a stored value: the SHA-256 of its bytes. ETags are not used for this, since some servers make
/// them from the size and a modification time in whole seconds (wsgidav 4.4.1), so two writes of the same size
/// within a second keep the same ETag.
fn version_of(data: &[u8]) -> Version {
    Version(hex::encode(Sha256::digest(data)))
}

impl WebDavStore {
    /// The value, its version and the server's ETag for it.
    async fn read(
        &self,
        key: &str,
    ) -> Result<Option<(Vec<u8>, Version, Option<String>)>, StoreError> {
        let response = self.request(Method::GET, self.url(key)?).send().await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        let etag = etag(&response);
        let data = response.bytes().await?.to_vec();
        let version = version_of(&data);
        Ok(Some((data, version, etag)))
    }

    /// Checks `precondition` against what is stored, and gives the conditional header that asks the server to
    /// check it again as it writes. Not every server honours those headers (rclone 1.76.0's `serve webdav`
    /// ignores them), which is why the check is also made here.
    async fn condition(
        &self,
        key: &str,
        precondition: &Precondition,
    ) -> Result<Option<(&'static str, String)>, StoreError> {
        if *precondition == Precondition::Any {
            return Ok(None);
        }
        let current = self.read(key).await?;
        match (precondition, current) {
            (Precondition::Absent, None) => Ok(Some(("if-none-match", "*".to_string()))),
            (Precondition::Matches(v), Some((_, current, etag))) if *v == current => {
                Ok(etag.filter(|e| is_strong(e)).map(|e| ("if-match", e)))
            }
            _ => Err(StoreError::Conflict),
        }
    }
}

impl BlobStore for WebDavStore {
    async fn get(&self, key: &str) -> Result<Option<Versioned>, StoreError> {
        check_key(key)?;
        Ok(self
            .read(key)
            .await?
            .map(|(data, version, _)| Versioned { data, version }))
    }

    async fn put(
        &self,
        key: &str,
        data: Vec<u8>,
        precondition: Precondition,
    ) -> Result<Version, StoreError> {
        check_key(key)?;
        let mut header = self.condition(key, &precondition).await?;
        let version = version_of(&data);
        let mut made_folders = false;
        loop {
            let mut request = self.request(Method::PUT, self.url(key)?).body(data.clone());
            if let Some((name, value)) = &header {
                request = request.header(*name, value);
            }
            let response = request.send().await?;
            match response.status() {
                status if status.is_success() => return Ok(version),
                // 409 on PUT means a missing parent folder (RFC 4918 9.7.1). SabreDAV, which Nextcloud and
                // ownCloud are built on, answers 404 instead.
                StatusCode::CONFLICT | StatusCode::NOT_FOUND if !made_folders => {
                    self.make_parents(key).await?;
                    made_folders = true;
                }
                // The value may still be the one expected: a web server that compresses its answers changes
                // the ETag it passes on (Apache adds `-gzip`), and the WebDAV server behind it then refuses
                // its own ETag. The value is compared again, and written without the header if nothing changed.
                StatusCode::PRECONDITION_FAILED if header.is_some() => {
                    self.condition(key, &precondition).await?;
                    header = None;
                }
                _ => return Err(failure(response).await),
            }
        }
    }

    async fn delete(&self, key: &str, precondition: Precondition) -> Result<(), StoreError> {
        check_key(key)?;
        if precondition == Precondition::Absent {
            return match self.read(key).await? {
                None => Ok(()),
                Some(_) => Err(StoreError::Conflict),
            };
        }
        let header = self.condition(key, &precondition).await?;
        let mut request = self.request(Method::DELETE, self.url(key)?);
        if let Some((name, value)) = &header {
            request = request.header(*name, value);
        }
        let mut response = request.send().await?;
        if response.status() == StatusCode::PRECONDITION_FAILED && header.is_some() {
            // As for a write: the server may have refused its own ETag.
            self.condition(key, &precondition).await?;
            response = self.request(Method::DELETE, self.url(key)?).send().await?;
        }
        let status = response.status();
        if status.is_success()
            || (status == StatusCode::NOT_FOUND && precondition == Precondition::Any)
        {
            return Ok(());
        }
        if status == StatusCode::NOT_FOUND {
            return Err(StoreError::Conflict);
        }
        Err(failure(response).await)
    }

    async fn list(&self, prefix: &str) -> Result<Vec<Listed>, StoreError> {
        let start = match prefix.rfind('/') {
            Some(i) => prefix[..=i].to_string(),
            None => String::new(),
        };
        let mut folders = vec![start];
        let mut out = Vec::new();
        while let Some(folder) = folders.pop() {
            for (key, version, is_folder) in self.propfind(&folder).await? {
                if is_folder {
                    if key != folder && (key.starts_with(prefix) || prefix.starts_with(&key)) {
                        folders.push(key);
                    }
                } else if key.starts_with(prefix)
                    && let Some(v) = version
                {
                    out.push(Listed {
                        key,
                        version: Version(v),
                    });
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
#[path = "webdav_tests.rs"]
mod tests;
