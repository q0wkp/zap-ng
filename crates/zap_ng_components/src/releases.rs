// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Downloading the files of ZapNG's releases, through the proxy of the settings.

use std::future::Future;
use std::io::Write as _;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use futures::StreamExt as _;
use remote_server::setup;
use remote_server::transport::ReleaseDownloadError;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a download may bring nothing. A slow one that goes on is not cut off.
const STALL_TIMEOUT: Duration = Duration::from_secs(30);

const ATTEMPTS: usize = 3;
const RETRY_DELAY: Duration = Duration::from_millis(250);

/// Told how many bytes of a file have come, and of how many when the server says so.
pub type OnProgress<'a> = &'a (dyn Fn(u64, Option<u64>) + Send + Sync);

/// Where the files of releases come from.
pub trait ReleaseFiles: Sync {
    /// Downloads `url` into the file `path`. A file the release does not have fails with
    /// [`ReleaseDownloadError::NotPublished`].
    fn download(
        &self,
        url: &str,
        path: &Path,
        on_progress: OnProgress<'_>,
    ) -> impl Future<Output = Result<()>> + Send;

    /// The tag of the newest release.
    fn newest_tag(&self) -> impl Future<Output = Result<String>> + Send;
}

/// Whether `error` says that the release has no such file: its version was never published, or
/// not for that platform.
pub fn is_not_published(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        matches!(
            cause.downcast_ref::<ReleaseDownloadError>(),
            Some(ReleaseDownloadError::NotPublished { .. })
        )
    })
}

/// ZapNG's releases on GitHub.
#[derive(Clone, Copy, Debug, Default)]
pub struct GitHubReleases;

impl ReleaseFiles for GitHubReleases {
    async fn download(&self, url: &str, path: &Path, on_progress: OnProgress<'_>) -> Result<()> {
        let mut attempt = 1;
        loop {
            let error = match download_once(url, path, on_progress).await {
                Ok(()) => return Ok(()),
                Err(error) => error,
            };
            // Neither a file the release lacks nor an address that does not answer gets better
            // within moments, and the user may be waiting.
            let is_final = is_not_published(&error)
                || matches!(
                    error.downcast_ref::<ReleaseDownloadError>(),
                    Some(ReleaseDownloadError::TimedOut { .. })
                );
            if is_final || attempt == ATTEMPTS {
                return Err(error);
            }
            log::warn!("Attempt {attempt} to download {url} failed: {error:#}");
            attempt += 1;
            tokio::time::sleep(RETRY_DELAY).await;
        }
    }

    async fn newest_tag(&self) -> Result<String> {
        // Asks where the page redirects to, without following it.
        let builder = http_client::proxy::client_builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(STALL_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none());
        let response = http_client::Client::from_client_builder(builder)?
            .get(setup::LATEST_RELEASE_URL)
            .header("User-Agent", "ZapNG")
            .send()
            .await
            .map_err(|error| download_error(setup::LATEST_RELEASE_URL, &error))?;
        let location = response
            .headers()
            .get("location")
            .and_then(|location| location.to_str().ok())
            .unwrap_or_default();
        setup::release_tag_in_url(location)
            .map(str::to_owned)
            .ok_or_else(|| {
                let reason = format!("no release found (HTTP {})", response.status().as_u16());
                ReleaseDownloadError::Failed {
                    url: setup::LATEST_RELEASE_URL.to_owned(),
                    reason,
                }
                .into()
            })
    }
}

async fn download_once(url: &str, path: &Path, on_progress: OnProgress<'_>) -> Result<()> {
    let failed = |error: reqwest::Error| download_error(url, &error);
    let builder = http_client::proxy::client_builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(STALL_TIMEOUT);
    let response = http_client::Client::from_client_builder(builder)?
        .get(url)
        .header("User-Agent", "ZapNG")
        .send()
        .await
        .map_err(failed)?
        .error_for_status()
        .map_err(|error| failed(error.source))?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|length| length.to_str().ok()?.parse().ok());

    let mut file = std::fs::File::create(path)?;
    let mut received = 0;
    on_progress(received, total);
    let mut chunks = std::pin::pin!(response.bytes_stream());
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(failed)?;
        file.write_all(&chunk)?;
        received += chunk.len() as u64;
        on_progress(received, total);
    }
    file.sync_all()?;
    Ok(())
}

fn download_error(url: &str, error: &reqwest::Error) -> ReleaseDownloadError {
    let url = url.to_owned();
    let not_found = error
        .status()
        .is_some_and(|status| status == http_client::StatusCode::NOT_FOUND);
    match setup::release_tag_in_download_url(&url).map(str::to_owned) {
        Some(tag) if not_found => ReleaseDownloadError::NotPublished { tag, url },
        _ if error.is_timeout() => ReleaseDownloadError::TimedOut { url },
        _ => ReleaseDownloadError::Failed {
            reason: innermost_cause(error),
            url,
        },
    }
}

/// What went wrong, without the URL that reqwest puts around it.
fn innermost_cause(error: &reqwest::Error) -> String {
    if let Some(status) = error.status() {
        return status.to_string();
    }
    let mut cause: &dyn std::error::Error = error;
    while let Some(source) = cause.source() {
        cause = source;
    }
    cause.to_string()
}

#[cfg(test)]
#[path = "releases_tests.rs"]
mod tests;
