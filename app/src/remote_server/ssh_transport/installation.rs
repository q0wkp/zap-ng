#[path = "installation/scp_fallback.rs"]
mod scp_fallback;

use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use remote_server::transport::{Error, InstallOutcome, InstallSource};

/// Runs the binary install sequence for the SSH transport. It first asks the
/// remote host to download directly, then falls back to uploading a cached
/// client-side tarball over SCP when the remote download path fails.
pub(super) async fn install_binary(socket_path: &Path) -> InstallOutcome {
    log::info!(
        "Installing remote server binary to {}",
        ::remote_server::setup::remote_server_binary()
    );

    // ZapNG fork:DEBUG 源码构建(无 release tag)走开发模式,
    // 交叉编译本地 `warp` 并上传,而不是下载陈旧的 GitHub release。
    // 失败时(交叉编译前置条件缺失等)打印告警并回退到下载安装,
    // 保证 dev 体验不被破坏。release 构建跳过整段逻辑,行为不变。
    if remote_server::setup::is_dev_source_build() {
        log::info!("dev remote-server: 检测到 DEBUG 源码构建,改用本地交叉编译安装");
        match super::dev_install_local_binary(socket_path).await {
            // Built here and uploaded, as the SCP fallback does.
            Ok(()) => {
                return InstallOutcome {
                    source: Some(InstallSource::Client),
                    result: Ok(()),
                };
            }
            Err(error) => {
                log::warn!("dev remote-server: 本地交叉编译安装不可用,回退到下载安装: {error:#}");
                // 落空,继续走下方常规下载安装流程。
            }
        }
    }

    // The remote server of this build's own release, when the release has one. A build whose
    // version was never published (one made for testing) and a build made from no release
    // install the newest release's instead: an older remote server serves a newer client,
    // which does without what the server lacks.
    //
    // The remote host can check a download against a SHA-256 but not a signature, so a
    // build made from a release checks its release's signature here and hands over the
    // SHA-256. Without a valid signature nothing is installed.
    let (release_tag, expected_sha256) = match remote_server::setup::release_tag() {
        Some(tag) => match signed_release_sha256(socket_path, tag).await {
            Ok(sha256) => (Some(tag), Some(sha256)),
            // The server installed on the host earlier is used instead (see
            // `SshTransport::install_binary`), rather than the newest release's downloaded.
            Err(error)
                if error.is_release_not_published()
                    && super::find_installed_server(socket_path).await.is_some() =>
            {
                return InstallOutcome {
                    source: None,
                    result: Err(error),
                };
            }
            Err(error) if error.is_release_not_published() => {
                log::info!(
                    "ZapNG {tag} published no remote server for this host; installing the \
                     newest release's"
                );
                (None, None)
            }
            // Before either way of installing was tried.
            Err(error) => {
                return InstallOutcome {
                    source: None,
                    result: Err(error),
                };
            }
        },
        None => (None, None),
    };

    let mut outcome =
        match install_on_server(socket_path, release_tag, expected_sha256.as_deref()).await {
            Ok(()) => InstallOutcome {
                source: Some(InstallSource::Server),
                result: Ok(()),
            },
            Err(server_err) => {
                if scp_fallback::should_try_install(&server_err) {
                    log::warn!("remote-server install failed, trying SCP fallback: {server_err:#}");
                    match scp_fallback::install(socket_path, release_tag).await {
                        Ok(()) => InstallOutcome {
                            source: Some(InstallSource::Client),
                            result: Ok(()),
                        },
                        Err(e) => InstallOutcome {
                            source: Some(InstallSource::Client),
                            result: Err(e),
                        },
                    }
                } else {
                    InstallOutcome {
                        source: Some(InstallSource::Server),
                        result: Err(server_err),
                    }
                }
            }
        };

    // Post-install verification: confirm the binary actually landed at the
    // expected path and is functional. This catches silent install failures
    // that would otherwise surface as a cryptic IPC handshake error.
    if outcome.result.is_ok()
        && let Err(error) = verify_installed_binary(socket_path).await
    {
        outcome.result = Err(error);
    }

    outcome
}

/// Runs the install script on the remote host to download and install the
/// binary directly from the release `release_tag`, or from the newest release when it is `None`.
async fn install_on_server(
    socket_path: &Path,
    release_tag: Option<&str>,
    expected_sha256: Option<&str>,
) -> Result<(), Error> {
    run_install_script(
        socket_path,
        release_tag,
        None,
        expected_sha256,
        ::remote_server::setup::INSTALL_TIMEOUT,
    )
    .await
}

pub(super) async fn run_install_script(
    socket_path: &Path,
    release_tag: Option<&str>,
    staging_tarball_path: Option<&str>,
    expected_sha256: Option<&str>,
    timeout: Duration,
) -> Result<(), Error> {
    let script =
        ::remote_server::setup::install_script(release_tag, staging_tarball_path, expected_sha256);
    match remote_server::ssh::run_ssh_script(socket_path, &script, timeout).await {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            let exit_code = output.status.code().unwrap_or(-1);
            let stderr = String::from_utf8_lossy(&output.stderr).to_string();
            Err(Error::ScriptFailed { exit_code, stderr })
        }
        Err(error) => Err(error.into()),
    }
}

pub(super) async fn verify_installed_binary(socket_path: &Path) -> Result<(), Error> {
    let output = remote_server::ssh::run_ssh_command(
        socket_path,
        &::remote_server::setup::binary_check_command(),
        ::remote_server::setup::CHECK_TIMEOUT,
    )
    .await?;

    if output.status.success() {
        return Ok(());
    }

    let code = output.status.code().unwrap_or(-1);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(Error::ScriptFailed {
        exit_code: code,
        stderr: stderr.into_owned(),
    })
}

/// The SHA-256 the tarball of this build's release must have on the host behind `socket_path`,
/// for the install script there to check its download against.
async fn signed_release_sha256(socket_path: &Path, tag: &str) -> Result<String, Error> {
    let platform = super::detect_remote_platform(socket_path).await?;
    let download_url = ::remote_server::setup::download_tarball_url(tag, &platform);
    let tempdir = tempfile::tempdir().map_err(anyhow::Error::from)?;
    Ok(scp_fallback::release_sha256(&download_url, tempdir.path(), true).await?)
}
