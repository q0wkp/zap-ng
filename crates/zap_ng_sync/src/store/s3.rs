// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! [`BlobStore`] over S3 or an S3-compatible service (Cloudflare R2, Backblaze B2, MinIO, ...), with requests
//! signed by SigV4. Versions are ETags; a conditional write sends `If-Match` or `If-None-Match: *`, which AWS S3,
//! R2 and MinIO honour on PUT, and a refused condition (412, or 409 while another conditional write is in flight) is a
//! [`StoreError::Conflict`].

use std::time::SystemTime;

use aws_credential_types::Credentials;
use aws_sigv4::http_request::{
    PayloadChecksumKind, PercentEncodingMode, SignableBody, SignableRequest, SigningParams,
    SigningSettings, UriPathNormalizationMode, sign,
};
use aws_sigv4::sign::v4;
use reqwest::{Client, ClientBuilder, Method, StatusCode};
use sha2::{Digest, Sha256};
use url::Url;

use super::{BlobStore, Listed, Precondition, StoreError, Version, Versioned, check_key, xml};

/// Where and how to reach the bucket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3Config {
    /// The service's endpoint, e.g. `https://s3.us-east-1.amazonaws.com`,
    /// `https://<account>.r2.cloudflarestorage.com` or `http://localhost:9000`.
    pub endpoint: String,
    /// The signing region (`auto` for R2, `us-east-1` for most MinIO setups).
    pub region: String,
    pub bucket: String,
    /// A folder inside the bucket that holds everything ZapNG stores, without leading or trailing `/`.
    pub prefix: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    /// Address the bucket as `<endpoint>/<bucket>` instead of `<bucket>.<endpoint>`; MinIO and many self-hosted
    /// services need it.
    pub path_style: bool,
}

pub struct S3Store {
    config: S3Config,
    client: Client,
}

impl S3Store {
    /// `http` carries what holds for every connection of the application, its proxy above all.
    pub fn new(config: S3Config, http: ClientBuilder) -> Result<Self, StoreError> {
        Url::parse(&config.endpoint)
            .map_err(|e| StoreError::Config(format!("endpoint {:?}: {e}", config.endpoint)))?;
        if config.bucket.is_empty() {
            return Err(StoreError::Config("no bucket".into()));
        }
        Ok(Self {
            config,
            client: http.build()?,
        })
    }

    fn full_key(&self, key: &str) -> String {
        if self.config.prefix.is_empty() {
            key.to_string()
        } else {
            format!("{}/{key}", self.config.prefix.trim_matches('/'))
        }
    }

    /// The URL of the bucket's root (`.../` with a trailing slash), path-style or virtual-hosted.
    pub(crate) fn bucket_url(&self) -> Result<Url, StoreError> {
        let mut url = Url::parse(&self.config.endpoint)
            .map_err(|e| StoreError::Config(format!("endpoint: {e}")))?;
        if self.config.path_style {
            let path = format!(
                "{}/{}/",
                url.path().trim_end_matches('/'),
                self.config.bucket
            );
            url.set_path(&path);
        } else {
            let host = url
                .host_str()
                .ok_or_else(|| StoreError::Config("endpoint has no host".into()))?
                .to_string();
            url.set_host(Some(&format!("{}.{host}", self.config.bucket)))
                .map_err(|e| StoreError::Config(format!("bucket host: {e}")))?;
            url.set_path("/");
        }
        Ok(url)
    }

    pub(crate) fn object_url(&self, key: &str) -> Result<Url, StoreError> {
        let base = self.bucket_url()?;
        base.join(&self.full_key(key))
            .map_err(|e| StoreError::Config(format!("object URL: {e}")))
    }

    async fn send(
        &self,
        method: Method,
        url: Url,
        extra_headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> Result<reqwest::Response, StoreError> {
        let mut headers = vec![(
            "x-amz-content-sha256".to_string(),
            hex::encode(Sha256::digest(&body)),
        )];
        headers.extend(extra_headers);
        let signed = self.sign(
            method.as_str(),
            url.as_str(),
            &headers,
            &body,
            SystemTime::now(),
        )?;
        let mut request = self.client.request(method, url).body(body);
        for (name, value) in headers.iter().chain(signed.iter()) {
            request = request.header(name.as_str(), value.as_str());
        }
        Ok(request.send().await?)
    }

    /// The headers SigV4 adds (`authorization`, `x-amz-date`) for a request with these headers and body, signed
    /// at `time`. `host` is taken from the URL.
    pub(crate) fn sign(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
        time: SystemTime,
    ) -> Result<Vec<(String, String)>, StoreError> {
        let identity = Credentials::new(
            &self.config.access_key_id,
            &self.config.secret_access_key,
            None,
            None,
            "zap-ng",
        )
        .into();
        let mut settings = SigningSettings::default();
        settings.payload_checksum_kind = PayloadChecksumKind::XAmzSha256;
        settings.percent_encoding_mode = PercentEncodingMode::Single;
        settings.uri_path_normalization_mode = UriPathNormalizationMode::Disabled;
        let params: SigningParams<'_> = v4::SigningParams::builder()
            .identity(&identity)
            .region(&self.config.region)
            .name("s3")
            .time(time)
            .settings(settings)
            .build()
            .map_err(|e| StoreError::Config(format!("signing: {e}")))?
            .into();
        let parsed = Url::parse(url).map_err(|e| StoreError::Config(format!("URL: {e}")))?;
        let host = match (parsed.host_str(), parsed.port()) {
            (Some(h), Some(p)) => format!("{h}:{p}"),
            (Some(h), None) => h.to_string(),
            (None, _) => return Err(StoreError::Config("URL has no host".into())),
        };
        let mut to_sign: Vec<(&str, &str)> = vec![("host", host.as_str())];
        to_sign.extend(headers.iter().map(|(n, v)| (n.as_str(), v.as_str())));
        let request =
            SignableRequest::new(method, url, to_sign.into_iter(), SignableBody::Bytes(body))
                .map_err(|e| StoreError::Config(format!("signing: {e}")))?;
        let (instructions, _) = sign(request, &params)
            .map_err(|e| StoreError::Config(format!("signing: {e}")))?
            .into_parts();
        Ok(instructions
            .headers()
            .filter(|(n, _)| !headers.iter().any(|(h, _)| h == n))
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect())
    }
}

fn condition_headers(precondition: &Precondition) -> Vec<(String, String)> {
    match precondition {
        Precondition::Any => vec![],
        Precondition::Absent => vec![("if-none-match".into(), "*".into())],
        Precondition::Matches(v) => vec![("if-match".into(), v.0.clone())],
    }
}

async fn failure(response: reqwest::Response) -> StoreError {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    match status {
        StatusCode::PRECONDITION_FAILED | StatusCode::CONFLICT => StoreError::Conflict,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => StoreError::Unauthorized(body),
        _ => StoreError::Http {
            service: "S3",
            status: status.as_u16(),
            body,
        },
    }
}

fn etag(response: &reqwest::Response) -> Result<Version, StoreError> {
    response
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(|v| Version(v.to_string()))
        .ok_or_else(|| StoreError::Other("S3 response has no ETag".into()))
}

impl BlobStore for S3Store {
    async fn get(&self, key: &str) -> Result<Option<Versioned>, StoreError> {
        check_key(key)?;
        let response = self
            .send(Method::GET, self.object_url(key)?, vec![], vec![])
            .await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        let version = etag(&response)?;
        let data = response.bytes().await?.to_vec();
        Ok(Some(Versioned { data, version }))
    }

    async fn put(
        &self,
        key: &str,
        data: Vec<u8>,
        precondition: Precondition,
    ) -> Result<Version, StoreError> {
        check_key(key)?;
        let response = self
            .send(
                Method::PUT,
                self.object_url(key)?,
                condition_headers(&precondition),
                data,
            )
            .await?;
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        etag(&response)
    }

    async fn delete(&self, key: &str, precondition: Precondition) -> Result<(), StoreError> {
        check_key(key)?;
        // Not every service honours If-Match on DELETE (MinIO 2025-10-15 ignores it), so the version is checked
        // first; the header still goes along for those that do.
        let current = self.get(key).await?.map(|v| v.version);
        match (&precondition, &current) {
            (Precondition::Absent, Some(_)) => return Err(StoreError::Conflict),
            (Precondition::Absent, None) => return Ok(()),
            (Precondition::Matches(v), Some(c)) if v != c => return Err(StoreError::Conflict),
            (Precondition::Matches(_), None) => return Err(StoreError::Conflict),
            _ => {}
        }
        let response = self
            .send(
                Method::DELETE,
                self.object_url(key)?,
                condition_headers(&precondition),
                vec![],
            )
            .await?;
        if response.status().is_success() || response.status() == StatusCode::NOT_FOUND {
            if response.status() == StatusCode::NOT_FOUND
                && matches!(precondition, Precondition::Matches(_))
            {
                return Err(StoreError::Conflict);
            }
            return Ok(());
        }
        Err(failure(response).await)
    }

    async fn list(&self, prefix: &str) -> Result<Vec<Listed>, StoreError> {
        let full_prefix = self.full_key(prefix);
        let strip = if self.config.prefix.is_empty() {
            String::new()
        } else {
            format!("{}/", self.config.prefix.trim_matches('/'))
        };
        let mut out = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut url = self.bucket_url()?;
            {
                let mut q = url.query_pairs_mut();
                q.append_pair("list-type", "2");
                q.append_pair("prefix", &full_prefix);
                if let Some(t) = &token {
                    q.append_pair("continuation-token", t);
                }
            }
            let response = self.send(Method::GET, url, vec![], vec![]).await?;
            if !response.status().is_success() {
                return Err(failure(response).await);
            }
            let body = response.text().await?;
            let (listed, next) = parse_list(&body, &strip)?;
            out.extend(listed);
            match next {
                Some(t) => token = Some(t),
                None => break,
            }
        }
        Ok(out)
    }
}

/// The keys (with `strip` taken off their front) and ETags of a ListObjectsV2 page, and the continuation token
/// when the listing is truncated.
pub(crate) fn parse_list(
    body: &str,
    strip: &str,
) -> Result<(Vec<Listed>, Option<String>), StoreError> {
    let listed = xml::records(body, "Contents", &["Key", "ETag"])?
        .into_iter()
        .filter_map(|rec| match (&rec[0], &rec[1]) {
            (Some(key), Some(etag)) => key.strip_prefix(strip).map(|k| Listed {
                key: k.to_string(),
                version: Version(etag.clone()),
            }),
            _ => None,
        })
        .collect();
    let truncated = xml::first_text(body, "IsTruncated")?.is_some_and(|t| t == "true");
    let next = if truncated {
        xml::first_text(body, "NextContinuationToken")?
    } else {
        None
    };
    Ok((listed, next))
}

#[cfg(test)]
#[path = "s3_tests.rs"]
mod tests;
