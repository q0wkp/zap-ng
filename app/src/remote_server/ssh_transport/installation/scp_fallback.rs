use std::path::{Path, PathBuf};
use std::time::Duration;

use ::remote_server::setup::RemotePlatform;
use anyhow::{Context as _, anyhow};
use remote_server::setup;
use remote_server::transport::{Error, ReleaseDownloadError};
use warpui::r#async::FutureExt as _;

use crate::util::child_proxy::follow_proxy_setting;

const REMOTE_SERVER_TARBALL_CACHE_FILE_NAME: &str = "zap-ng.tar.gz";

const REMOTE_SERVER_TARBALL_DOWNLOAD_ATTEMPTS: usize = 3;
// The local SCP fallback download can run over slow or captive networks. Match
// the install-script timeout so slow client-side downloads have the same budget
// as remote-host downloads.
const REMOTE_SERVER_TARBALL_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);

// Keep retry backoff short because retries only cover transient failures; the
// longer timeout above handles slow successful downloads.
const REMOTE_SERVER_TARBALL_DOWNLOAD_RETRY_DELAY: Duration = Duration::from_millis(250);

/// Exit codes where SCP fallback would not help because the failure is on the
/// remote host itself, not a network/download issue.
pub(super) fn should_try_install(error: &Error) -> bool {
    !matches!(error, Error::ScriptFailed { exit_code, .. } if *exit_code == 2)
}

/// Installs the remote server via SCP fallback.
///
/// The tarball is downloaded or reused from the local cache first, then uploaded
/// to the remote host and passed to the install script as an already-downloaded
/// archive. This avoids requiring the remote host to download the tarball itself.
///
/// It installs the remote server of the release `release_tag`, whose signature it checks, or of
/// the newest release when that is `None`.
pub(super) async fn install(socket_path: &Path, release_tag: Option<&str>) -> Result<(), Error> {
    let platform = super::super::detect_remote_platform(socket_path).await?;
    let tag = match release_tag {
        Some(tag) => tag.to_owned(),
        None => latest_release_tag().await.map_err(Error::Other)?,
    };
    let download_url = setup::download_tarball_url(&tag, &platform);
    let tempdir = tempfile::tempdir().map_err(anyhow::Error::from)?;
    // The SHA-256 first, so that a release without one isn't downloaded for nothing.
    let sha256 = release_sha256(&download_url, tempdir.path(), release_tag.is_some())
        .await
        .map_err(Error::Other)?;
    let client_tarball_path = cached_remote_server_tarball(&tag, &platform, &download_url, &sha256)
        .await
        .map_err(Error::Other)?;

    let remote_server_dir = setup::remote_server_dir();
    let remote_tarball_name = format!(
        "{}-{}",
        setup::SCP_UPLOAD_TARBALL_NAME,
        uuid::Uuid::new_v4()
    );
    let remote_tarball_path = format!("{remote_server_dir}/{remote_tarball_name}");

    // The normal install script creates this directory before downloading, but
    // SCP fallback can run after a failure that happened before that point.
    // Ensure the destination exists before uploading the staged tarball.
    let mkdir_output = remote_server::ssh::run_ssh_command(
        socket_path,
        &format!("mkdir -p {remote_server_dir}"),
        setup::CHECK_TIMEOUT,
    )
    .await
    .map_err(Error::from)?;
    if !mkdir_output.status.success() {
        let code = mkdir_output.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&mkdir_output.stderr).to_string();
        return Err(Error::ScriptFailed {
            exit_code: code,
            stderr,
        });
    }

    log::info!("Uploading tarball to remote at {remote_tarball_path}");
    remote_server::ssh::scp_upload(
        socket_path,
        &client_tarball_path,
        &remote_tarball_path,
        setup::SCP_INSTALL_TIMEOUT,
    )
    .await
    .map_err(Error::Other)?;

    log::info!("Running extraction via install script with tarball at {remote_tarball_path}");
    super::run_install_script(
        socket_path,
        Some(&tag),
        Some(&remote_tarball_path),
        None,
        setup::SCP_INSTALL_TIMEOUT,
    )
    .await?;

    super::verify_installed_binary(socket_path).await
}

fn remote_server_tarball_cache_root() -> PathBuf {
    warp_core::paths::cache_dir()
        .join("remote-server")
        .join("tarballs")
}

fn remote_server_tarball_cache_temp_dir() -> PathBuf {
    remote_server_tarball_cache_root().join(".tmp")
}

fn remote_server_tarball_cache_path(tag: &str, platform: &RemotePlatform) -> PathBuf {
    remote_server_tarball_cache_root()
        .join(tag)
        .join(format!(
            "{}-{}",
            platform.os.as_str(),
            platform.arch.as_str()
        ))
        .join(REMOTE_SERVER_TARBALL_CACHE_FILE_NAME)
}

fn is_valid_cached_tarball(path: &Path, sha256: &str, name: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0)
        && setup::verify_sha256(path, sha256, name).is_ok()
}

/// Returns a local tarball for the remote platform.
///
/// Reuses an existing cached tarball when available; otherwise downloads the
/// tarball into the cache and returns the newly cached path. The cached tarball
/// is checked against the release's SHA-256 on every use, so a damaged or
/// replaced cache entry is downloaded again.
async fn cached_remote_server_tarball(
    tag: &str,
    platform: &RemotePlatform,
    download_url: &str,
    sha256: &str,
) -> anyhow::Result<PathBuf> {
    let cache_path = remote_server_tarball_cache_path(tag, platform);
    if is_valid_cached_tarball(&cache_path, sha256, download_url) {
        log::info!(
            "Using cached remote-server tarball at {}",
            cache_path.display()
        );
        return Ok(cache_path);
    }

    if std::fs::metadata(&cache_path).is_ok() {
        let _ = std::fs::remove_file(&cache_path);
    }

    log::info!(
        "Downloading remote-server tarball from {download_url} into cache at {}",
        cache_path.display()
    );
    download_remote_server_tarball_to_cache(download_url, sha256, &cache_path).await?;
    Ok(cache_path)
}

async fn download_remote_server_tarball_to_cache(
    url: &str,
    sha256: &str,
    cache_path: &Path,
) -> anyhow::Result<()> {
    let parent = cache_path
        .parent()
        .context("remote-server tarball cache path has no parent directory")?;
    std::fs::create_dir_all(parent).with_context(|| {
        format!(
            "Failed to create remote-server tarball cache directory '{}'",
            parent.display()
        )
    })?;
    let temp_dir = remote_server_tarball_cache_temp_dir();
    std::fs::create_dir_all(&temp_dir).with_context(|| {
        format!(
            "Failed to create remote-server tarball cache temp directory '{}'",
            temp_dir.display()
        )
    })?;

    // Download into a unique temp path first so a failed or partial download
    // never appears at the shared cache path that other installs may reuse.
    let temp_path = temp_dir.join(format!(
        ".{REMOTE_SERVER_TARBALL_CACHE_FILE_NAME}.{}.tmp",
        uuid::Uuid::new_v4()
    ));

    if let Err(e) = download_remote_server_tarball_with_retries(url, &temp_path).await {
        let _ = std::fs::remove_file(&temp_path);
        return Err(e);
    }
    if !is_valid_cached_tarball(&temp_path, sha256, url) {
        let _ = std::fs::remove_file(&temp_path);
        anyhow::bail!("Downloaded remote-server tarball from {url} was invalid");
    }

    if is_valid_cached_tarball(cache_path, sha256, url) {
        let _ = std::fs::remove_file(&temp_path);
        return Ok(());
    }

    // Publish the validated temp file to the shared cache path. If another
    // concurrent fallback populated the cache after the check above, that valid
    // cache hit is good enough for this install, so discard our temp file.
    match std::fs::rename(&temp_path, cache_path) {
        Ok(()) => Ok(()),
        Err(_) if is_valid_cached_tarball(cache_path, sha256, url) => {
            let _ = std::fs::remove_file(&temp_path);
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&temp_path);
            Err(e).with_context(|| {
                format!(
                    "Failed to move remote-server tarball into cache at '{}'",
                    cache_path.display()
                )
            })
        }
    }
}

async fn download_remote_server_tarball_with_retries(
    url: &str,
    temp_path: &Path,
) -> anyhow::Result<()> {
    let mut last_retryable_error = None;

    for attempt in 1..=REMOTE_SERVER_TARBALL_DOWNLOAD_ATTEMPTS {
        match download_release_file(url, temp_path).await {
            Ok(()) => return Ok(()),
            // A file the release does not have won't appear on a second try.
            Err(e)
                if matches!(
                    e.downcast_ref::<ReleaseDownloadError>(),
                    Some(ReleaseDownloadError::NotPublished { .. })
                ) =>
            {
                return Err(e);
            }
            Err(e) => {
                last_retryable_error = Some(e);
                if attempt < REMOTE_SERVER_TARBALL_DOWNLOAD_ATTEMPTS {
                    log::warn!("Remote-server tarball download attempt {attempt} failed; retrying");
                    tokio::time::sleep(REMOTE_SERVER_TARBALL_DOWNLOAD_RETRY_DELAY).await;
                }
            }
        }
    }

    Err(last_retryable_error.unwrap_or_else(|| {
        anyhow::anyhow!("Remote-server tarball download failed without an error")
    }))
}

/// Downloads a file of a release, the remote server's tarball or its SHA-256 file. A file the
/// release does not have fails with [`ReleaseDownloadError::NotPublished`], one that takes too
/// long with [`ReleaseDownloadError::TimedOut`], any other with [`ReleaseDownloadError::Failed`].
async fn download_release_file(download_url: &str, path: &Path) -> anyhow::Result<()> {
    let output = async {
        let mut curl = command::r#async::Command::new("curl");
        follow_proxy_setting(&mut curl, Some(download_url));
        curl
            // Silent but for errors: curl's progress meter would only fill the error message.
            .arg("-fsSL")
            .arg("--connect-timeout")
            .arg("15")
            .arg(download_url)
            .arg("-o")
            .arg(path.as_os_str())
            .kill_on_drop(true)
            .output()
            .await
    }
    .with_timeout(REMOTE_SERVER_TARBALL_DOWNLOAD_TIMEOUT)
    .await
    .map_err(|_| ReleaseDownloadError::TimedOut {
        url: download_url.to_owned(),
    })?
    .map_err(|e| anyhow!("local curl failed to execute: {e}"))?;

    if output.status.success() {
        return Ok(());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let reason = stderr.trim().to_owned();
    // With -f, curl exits with 22 on an HTTP error and names the status.
    let not_found = output.status.code() == Some(22) && reason.contains("404");
    match setup::release_tag_in_download_url(download_url) {
        Some(tag) if not_found => Err(ReleaseDownloadError::NotPublished {
            tag: tag.to_owned(),
            url: download_url.to_owned(),
        }
        .into()),
        _ => Err(ReleaseDownloadError::Failed {
            url: download_url.to_owned(),
            reason,
        }
        .into()),
    }
}

/// The tag of ZapNG's newest release, which a build made without a release tag installs the remote
/// server of: the tag in the URL that the releases' `latest` page redirects to.
async fn latest_release_tag() -> anyhow::Result<String> {
    let output = async {
        let mut curl = command::r#async::Command::new("curl");
        follow_proxy_setting(&mut curl, Some(setup::LATEST_RELEASE_URL));
        curl.args(["-fsSLI", "--connect-timeout", "15", "-o", "/dev/null"])
            .args(["-w", "%{url_effective}"])
            .arg(setup::LATEST_RELEASE_URL)
            .kill_on_drop(true)
            .output()
            .await
    }
    .with_timeout(setup::INSTALL_TIMEOUT)
    .await
    .map_err(|_| {
        anyhow!(
            "looking up the newest release timed out after {:?}",
            setup::INSTALL_TIMEOUT
        )
    })?
    .map_err(|e| anyhow!("local curl failed to execute: {e}"))?;

    if !output.status.success() {
        let code = output.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!(
            "looking up the newest release failed with code {code}: {stderr}"
        ));
    }

    let url = String::from_utf8_lossy(&output.stdout);
    setup::release_tag_in_url(&url)
        .map(str::to_owned)
        .ok_or_else(|| {
            anyhow!(
                "{} did not redirect to a release, but to {url}",
                setup::LATEST_RELEASE_URL
            )
        })
}

/// The SHA-256 that the release publishes for the remote server's tarball at `download_url`,
/// downloaded into `dir`. With `check_signature`, for the release a build was made from, it also
/// downloads the release's signature of it and fails without a valid one. The newest release,
/// which a build installs when its own has no remote server, may be older than the signing key
/// the build has, so its SHA-256 is taken as published.
pub(super) async fn release_sha256(
    download_url: &str,
    dir: &Path,
    check_signature: bool,
) -> anyhow::Result<String> {
    // A release made before checksums were published has none, and its tarball isn't installed
    // unverified.
    let checksum_url = setup::checksum_url(download_url);
    let checksum_path = dir.join("zap-ng.tar.gz.sha256");
    download_release_file(&checksum_url, &checksum_path)
        .await
        .context("could not download the SHA-256 of the remote server")?;
    let checksum_file = std::fs::read_to_string(&checksum_path)?;
    if !check_signature {
        return setup::parse_checksum_file(&checksum_file)
            .ok_or_else(|| anyhow!("the SHA-256 file of {download_url} holds no SHA-256"));
    }

    let signature_path = dir.join("zap-ng.tar.gz.sha256.asc");
    download_release_file(&setup::signature_url(&checksum_url), &signature_path)
        .await
        .context("could not download the signature of the remote server's SHA-256")?;
    let signature_file = std::fs::read_to_string(&signature_path)?;
    setup::signed_sha256(&checksum_file, &signature_file, download_url)
}
