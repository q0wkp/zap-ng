use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use remote_server::setup;
use remote_server::transport::{Error, InstallOutcome, InstallSource};
use zap_ng_components::install::Host;
use zap_ng_components::{GitHubReleases, Package, StoredPackage};

/// Runs the binary install sequence for the SSH transport: the remote host downloads the
/// extension itself or, where it can't, gets the one stored on this computer over SCP.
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

    let platform = match super::detect_remote_platform(socket_path).await {
        Ok(platform) => platform,
        // Before either way of installing was tried.
        Err(error) => {
            return InstallOutcome {
                source: None,
                result: Err(error),
            };
        }
    };
    let mut outcome = zap_ng_components::install::install(
        &SshHost { socket_path },
        &Package::ssh_extension(platform),
        setup::release_tag(),
        &crate::add_on_components::store(),
        &GitHubReleases,
    )
    .await;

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

/// The host behind an SSH ControlMaster socket.
struct SshHost<'a> {
    socket_path: &'a Path,
}

impl Host for SshHost<'_> {
    async fn download(
        &self,
        tag: Option<&str>,
        sha256: Option<&str>,
        network_timeout: Duration,
    ) -> Result<(), Error> {
        let script = setup::install_script_with_network_timeout(tag, None, sha256, network_timeout);
        run_install_script(self.socket_path, &script, setup::INSTALL_TIMEOUT).await
    }

    async fn send(&self, package: &StoredPackage) -> Result<(), Error> {
        let remote_server_dir = setup::remote_server_dir();
        let remote_tarball_path = format!(
            "{remote_server_dir}/{}-{}",
            setup::SCP_UPLOAD_TARBALL_NAME,
            uuid::Uuid::new_v4()
        );

        // The install script creates this directory before downloading, but it may have
        // failed before that point.
        let mkdir_output = remote_server::ssh::run_ssh_command(
            self.socket_path,
            &format!("mkdir -p {remote_server_dir}"),
            setup::CHECK_TIMEOUT,
        )
        .await?;
        if !mkdir_output.status.success() {
            return Err(Error::ScriptFailed {
                exit_code: mkdir_output.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&mkdir_output.stderr).into_owned(),
            });
        }

        log::info!("Uploading the SSH extension to {remote_tarball_path}");
        remote_server::ssh::scp_upload(
            self.socket_path,
            &package.path,
            &remote_tarball_path,
            setup::SCP_INSTALL_TIMEOUT,
        )
        .await
        .map_err(Error::Other)?;

        let script = setup::install_script(
            Some(&package.tag),
            Some(&remote_tarball_path),
            Some(&package.sha256),
        );
        run_install_script(self.socket_path, &script, setup::SCP_INSTALL_TIMEOUT).await
    }

    async fn has_another_version(&self) -> bool {
        super::find_installed_server(self.socket_path)
            .await
            .is_some()
    }
}

async fn run_install_script(
    socket_path: &Path,
    script: &str,
    timeout: Duration,
) -> Result<(), Error> {
    match remote_server::ssh::run_ssh_script(socket_path, script, timeout).await {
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
