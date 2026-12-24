// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: made the install verify the release's signed SHA-256 of the CLI tarball, detect earlier installs and download from this project's releases; renamed the Warp and Zap names to ZapNG; removed Warp's Stable, Preview, Dev and Local channels.

mod glibc;

use std::time::Duration;

use anyhow::{Result, anyhow};
pub use glibc::{GlibcVersion, RemoteLibc};
use warp_core::channel::{Channel, ChannelState};
pub const REMOTE_SERVER_ARTIFACT_VERSION_UNPINNED: &str = "unversioned";

/// State machine for the remote server install → launch → initialize flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteServerSetupState {
    /// Checking if the binary exists on remote.
    Checking,
    /// Downloading and installing the binary for the first time on this host.
    Installing { progress_percent: Option<u8> },
    /// Replacing an existing install with a differently-versioned binary.
    /// Rendered as "Updating..." in the UI so the user understands this
    /// isn't a fresh install.
    Updating,
    /// Binary is launched, waiting for InitializeResponse.
    Initializing,
    /// Handshake complete. Ready.
    Ready,
    /// Something failed. Fall back to ControlMaster.
    Failed { error: String },
    /// Preinstall check classified the host as incompatible with the
    /// prebuilt remote-server binary. The controller treats this as a
    /// clean fall-back to the legacy ControlMaster-backed SSH flow,
    /// distinct from `Failed` (which is rendered as a real error).
    Unsupported { reason: UnsupportedReason },
}

impl RemoteServerSetupState {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready)
    }

    pub fn is_failed(&self) -> bool {
        matches!(self, Self::Failed { .. })
    }

    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported { .. })
    }

    pub fn is_terminal(&self) -> bool {
        self.is_ready() || self.is_failed() || self.is_unsupported()
    }

    pub fn is_in_progress(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Installing { .. } | Self::Updating | Self::Initializing
        )
    }

    pub fn is_connecting(&self) -> bool {
        matches!(
            self,
            Self::Installing { .. } | Self::Updating | Self::Initializing
        )
    }
}

impl From<&crate::transport::Error> for RemoteServerSetupState {
    fn from(error: &crate::transport::Error) -> Self {
        if let Some(reason) = UnsupportedReason::from_transport_error(error) {
            Self::Unsupported { reason }
        } else {
            Self::Failed {
                error: error.to_string(),
            }
        }
    }
}

/// Outcome of [`crate::transport::RemoteTransport::run_preinstall_check`].
///
/// The script runs over the existing SSH socket before any install UI
/// surfaces and reports whether the host can run the prebuilt
/// remote-server binary. The Rust side is intentionally a thin parser
/// over the script's structured stdout (see `preinstall_check.sh`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreinstallCheckResult {
    pub status: PreinstallStatus,
    pub libc: RemoteLibc,
    /// Verbatim, trimmed script stdout. Forwarded to telemetry for
    /// diagnosing `Unknown` outcomes on exotic distros.
    pub raw: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreinstallStatus {
    Supported,
    Unsupported {
        reason: UnsupportedReason,
    },
    /// Probe ran but couldn't classify the host. Treated as supported
    /// (fail open) by [`PreinstallCheckResult::is_supported`] so we keep
    /// today's install-and-try behavior on hosts where the probe is
    /// unreliable.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnsupportedReason {
    GlibcTooOld {
        detected: GlibcVersion,
        required: GlibcVersion,
    },
    NonGlibc {
        name: String,
    },
    UnsupportedOs {
        os: String,
    },
    UnsupportedArch {
        arch: String,
    },
}

impl UnsupportedReason {
    pub fn from_transport_error(error: &crate::transport::Error) -> Option<Self> {
        match error {
            crate::transport::Error::UnsupportedOs { os } => {
                Some(Self::UnsupportedOs { os: os.clone() })
            }
            crate::transport::Error::UnsupportedArch { arch } => {
                Some(Self::UnsupportedArch { arch: arch.clone() })
            }
            crate::transport::Error::TimedOut
            | crate::transport::Error::ScriptFailed { .. }
            | crate::transport::Error::Other(_) => None,
        }
    }

    pub fn as_telemetry_reason(&self) -> &'static str {
        match self {
            Self::GlibcTooOld { .. } => "glibc_too_old",
            Self::NonGlibc { .. } => "non_glibc",
            Self::UnsupportedOs { .. } => "unsupported_os",
            Self::UnsupportedArch { .. } => "unsupported_arch",
        }
    }
}

impl PreinstallCheckResult {
    pub fn unsupported(reason: UnsupportedReason) -> Self {
        Self {
            status: PreinstallStatus::Unsupported { reason },
            libc: RemoteLibc::Unknown,
            raw: String::new(),
        }
    }
    /// Whether the host is supported. Both `Supported` and `Unknown`
    /// return true — only positive detection of an incompatible libc
    /// triggers the silent fall-back.
    pub fn is_supported(&self) -> bool {
        match self.status {
            PreinstallStatus::Supported | PreinstallStatus::Unknown => true,
            PreinstallStatus::Unsupported { .. } => false,
        }
    }

    /// Parses the structured `key=value` stdout emitted by
    /// `preinstall_check.sh`. Tolerates unknown keys and lines without
    /// `=` (forward-compatibility): future versions of the script can
    /// add new keys without coordinating a client release.
    pub fn parse(stdout: &str) -> Self {
        let mut status_str: Option<&str> = None;
        let mut reason_str: Option<&str> = None;
        let mut libc_family: Option<&str> = None;
        let mut libc_version: Option<&str> = None;
        let mut required_glibc: Option<&str> = None;

        for line in stdout.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "status" => status_str = Some(value.trim()),
                "reason" => reason_str = Some(value.trim()),
                "libc_family" => libc_family = Some(value.trim()),
                "libc_version" => libc_version = Some(value.trim()),
                "required_glibc" => required_glibc = Some(value.trim()),
                _ => {} // ignore unknown keys
            }
        }

        let libc = glibc::parse_libc(libc_family, libc_version);
        let status = parse_status(status_str, reason_str, &libc, required_glibc);

        Self {
            status,
            libc,
            raw: stdout.trim().to_string(),
        }
    }
}

fn parse_status(
    status: Option<&str>,
    reason: Option<&str>,
    _libc: &RemoteLibc,
    _required_glibc: Option<&str>,
) -> PreinstallStatus {
    // remote-server 现在是静态 musl 二进制(见 `preinstall_check.sh` 顶部
    // 注释),不链接宿主的动态 libc。因此 `glibc_too_old` / `non_glibc`
    // 已不再是「不支持」的理由 —— 任意 glibc 版本与 musl/uclibc 宿主都能
    // 运行该二进制。新版脚本不会再发出这两个 reason;但旧版 remote 端可能
    // 仍缓存着老脚本,所以这里把这些 libc 门禁理由一并当作 `Supported`,
    // 而不是 `Unsupported`,保持新旧脚本的判定一致。
    match status {
        Some("supported") => PreinstallStatus::Supported,
        Some("unsupported") => match reason {
            // 旧脚本残留的 libc 门禁理由:静态二进制下已失效,视为支持。
            Some("glibc_too_old") | Some("non_glibc") => PreinstallStatus::Supported,
            // 其他无法识别的 unsupported 理由:保守起见 fail open。
            _ => PreinstallStatus::Unknown,
        },
        // status=unknown, missing, or anything else → fail open.
        _ => PreinstallStatus::Unknown,
    }
}

/// The bundled preinstall check script. Loaded as a string so the SSH
/// transport can pipe it through the existing ControlMaster socket via
/// [`crate::ssh::run_ssh_script`].
///
/// The script is intentionally self-contained — the supported-glibc
/// floor is hardcoded inside the script (see `preinstall_check.sh`)
/// rather than templated from Rust.
pub const PREINSTALL_CHECK_SCRIPT: &str = include_str!("preinstall_check.sh");

/// Detected remote platform from `uname -sm` output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemotePlatform {
    pub os: RemoteOs,
    pub arch: RemoteArch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteOs {
    Linux,
    MacOs,
}

impl RemoteOs {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::MacOs => "macos",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteArch {
    X86_64,
    Aarch64,
}

impl RemoteArch {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
        }
    }
}

/// Parse `uname -sm` output into a `RemotePlatform`.
///
/// The expected format is `<os> <arch>`, e.g. `Linux x86_64` or `Darwin arm64`.
/// Takes the last line to skip any shell initialization output.
pub fn parse_uname_output(
    output: &str,
) -> std::result::Result<RemotePlatform, crate::transport::Error> {
    use crate::transport::Error;

    let line = output
        .lines()
        .last()
        .ok_or_else(|| Error::Other(anyhow!("empty uname output")))
        .map(str::trim)?;

    let mut parts = line.split_whitespace();
    let os_str = parts
        .next()
        .ok_or_else(|| Error::Other(anyhow!("missing OS in uname output: {line}")))?;
    let arch_str = parts
        .next()
        .ok_or_else(|| Error::Other(anyhow!("missing arch in uname output: {line}")))?;

    let os = match os_str {
        "Linux" => RemoteOs::Linux,
        "Darwin" => RemoteOs::MacOs,
        other => {
            return Err(Error::UnsupportedOs {
                os: other.to_string(),
            });
        }
    };

    let arch = match arch_str {
        "x86_64" | "amd64" => RemoteArch::X86_64,
        "aarch64" | "arm64" => RemoteArch::Aarch64,
        other => {
            return Err(Error::UnsupportedArch {
                arch: other.to_string(),
            });
        }
    };

    Ok(RemotePlatform { os, arch })
}

/// 返回远端二进制安装目录,按 channel 隔离。
///
/// - integration: `~/.warp-dev/remote-server`
/// - oss:         `~/.zap-ng/remote-server`
pub fn remote_server_dir() -> String {
    let warp_dir = match ChannelState::channel() {
        Channel::Integration => ".warp-dev",
        Channel::Oss => ".zap-ng",
    };
    format!("~/{warp_dir}/remote-server")
}

/// Returns a short, deterministic directory name for a remote-server
/// identity key, used for the daemon socket and PID file paths.
///
/// Hashes the key to 8 hex chars so the socket path stays within the
/// `sun_path` limit across all channels.
pub fn remote_server_identity_dir_name(identity_key: &str) -> String {
    use std::hash::{Hash, Hasher};

    if identity_key.is_empty() {
        return "empty".to_string();
    }

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    identity_key.hash(&mut hasher);
    format!("{:016x}", hasher.finish())[..8].to_string()
}

/// Returns the identity-scoped remote directory used for the daemon socket
/// and PID file.  Uses the hashed identity dir name so the full socket
/// path fits within `sun_path`.
pub fn remote_server_daemon_dir(identity_key: &str) -> String {
    format!(
        "{}/{}",
        remote_server_dir(),
        remote_server_identity_dir_name(identity_key)
    )
}

/// Returns a short, deterministic 8-hex-char hash of the app version string.
///
/// Used to version-discriminate daemon socket and PID files without
/// embedding the full version string in the filename, which would push
/// the Unix domain socket path over the `sun_path` limit (107 bytes on
/// Linux, 103 on macOS) for users with moderately long identity keys or
/// home directory paths.
pub fn version_hash() -> Option<String> {
    use std::hash::{Hash, Hasher};

    let version = ChannelState::app_version()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    version.hash(&mut hasher);
    Some(format!("{:016x}", hasher.finish())[..8].to_string())
}

/// Returns the daemon socket filename, versioned with a short hash when
/// a release tag is baked in.
///
/// - With `GIT_RELEASE_TAG`:    `server-{hash8}.sock`  (e.g. `server-a1b2c3d4.sock`)
/// - Without (plain cargo run): `server.sock`
pub fn daemon_socket_name() -> String {
    match version_hash() {
        Some(hash) => format!("server-{hash}.sock"),
        None => "server.sock".to_string(),
    }
}

/// Returns the daemon PID filename, versioned with a short hash when a
/// release tag is baked in.
///
/// - With `GIT_RELEASE_TAG`:    `server-{hash8}.pid`
/// - Without (plain cargo run): `server.pid`
pub fn daemon_pid_name() -> String {
    match version_hash() {
        Some(hash) => format!("server-{hash}.pid"),
        None => "server.pid".to_string(),
    }
}

/// Which program serves a remote host: ZapNG's own, which ZapNG installs, or Warp's official
/// one, which Warp installed there and ZapNG can talk to for what the two protocols share.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServerFlavor {
    /// ZapNG's own server.
    #[default]
    ZapNg,
    /// Warp's official server. It does not know the requests ZapNG added.
    Warp,
}

/// The directory Warp's stable release installs its server into, and the prefix of the
/// versioned binaries there.
const OFFICIAL_SERVER_DIR: &str = "~/.warp/remote-server";
const OFFICIAL_BINARY_PREFIX: &str = "oz-";

/// The shell command that prints the newest binary of Warp's official server on the remote
/// host that runs, and exits 0; exits 1 when there is none. Nothing of that install is changed.
pub fn official_server_find_command() -> String {
    // The directory stays unquoted so that the remote shell expands its `~`.
    format!(
        "for f in $(ls -t {OFFICIAL_SERVER_DIR}/{OFFICIAL_BINARY_PREFIX}* 2>/dev/null); do \
         if [ -f \"$f\" ] && [ -x \"$f\" ] && \"$f\" --version >/dev/null 2>&1; then \
         printf '%s\\n' \"$f\"; exit 0; fi; done; exit 1"
    )
}

/// The path [`official_server_find_command`] printed, if it is one that can be put into a
/// shell command as it is: a file of Warp's server directory named as its binaries are, made
/// of characters that mean nothing to a shell.
pub fn parse_official_server_path(stdout: &str) -> Option<String> {
    parse_server_path(stdout, "/.warp/remote-server", |name| {
        name.starts_with(OFFICIAL_BINARY_PREFIX) && name.len() > OFFICIAL_BINARY_PREFIX.len()
    })
}

/// The shell command that prints the newest binary of ZapNG's own server on the remote host
/// that runs, whatever its version, and exits 0; exits 1 when there is none. Nothing on the
/// host is changed.
pub fn installed_server_find_command() -> String {
    // The directory stays unquoted so that the remote shell expands its `~`.
    let dir = remote_server_dir();
    let name = binary_name();
    format!(
        "for f in $(ls -t {dir}/{name} {dir}/{name}-* 2>/dev/null); do \
         if [ -f \"$f\" ] && [ -x \"$f\" ] && \"$f\" --version >/dev/null 2>&1; then \
         printf '%s\\n' \"$f\"; exit 0; fi; done; exit 1"
    )
}

/// The path [`installed_server_find_command`] printed, if it is one that can be put into a
/// shell command as it is: a file of ZapNG's server directory named as its binaries are, made
/// of characters that mean nothing to a shell.
pub fn parse_installed_server_path(stdout: &str) -> Option<String> {
    let dir = remote_server_dir();
    let dir = dir.trim_start_matches('~');
    let binary = binary_name();
    parse_server_path(stdout, dir, |name| {
        name == binary
            || name
                .strip_prefix(binary)
                .and_then(|rest| rest.strip_prefix('-'))
                .is_some_and(|version| !version.is_empty())
    })
}

/// The first line of `stdout`, if it is an absolute path in a directory ending in `dir_suffix`
/// whose file name `name_fits`, made of characters that mean nothing to a shell.
fn parse_server_path(
    stdout: &str,
    dir_suffix: &str,
    name_fits: impl Fn(&str) -> bool,
) -> Option<String> {
    let path = stdout.lines().next()?.trim();
    let (dir, name) = path.rsplit_once('/')?;
    let plain = |text: &str| {
        text.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'))
    };
    (dir.ends_with(dir_suffix) && dir.starts_with('/') && name_fits(name) && plain(path))
        .then(|| path.to_owned())
}

/// The directory the original Zap, the program ZapNG grew out of, installs its SSH extension
/// into, and the name its binaries there start with (`zap-oss`, `zap-oss-<version>`).
const LEGACY_ZAP_SERVER_DIR: &str = "~/.zap/remote-server";
const LEGACY_ZAP_BINARY_PREFIX: &str = "zap-oss";

/// The shell command that tells whether the remote host has the SSH extension of the original
/// Zap: it exits 0 when its directory holds one of its binaries, 1 otherwise. Nothing on the
/// host is changed.
pub fn legacy_zap_server_check_command() -> String {
    // The directory stays unquoted so that the remote shell expands its `~`.
    format!(
        "for f in {LEGACY_ZAP_SERVER_DIR}/{LEGACY_ZAP_BINARY_PREFIX} \
         {LEGACY_ZAP_SERVER_DIR}/{LEGACY_ZAP_BINARY_PREFIX}-*; do \
         if [ -f \"$f\" ]; then exit 0; fi; done; exit 1"
    )
}

const LEGACY_ZAP_UNINSTALL_SCRIPT_TEMPLATE: &str = include_str!("uninstall_legacy_zap_server.sh");

/// The script that removes the SSH extension of the original Zap from the remote host: it
/// stops the daemons of that install and deletes its directory. ZapNG's protocol is not the
/// original Zap's, so the two extensions are not kept on a host side by side.
pub fn legacy_zap_server_uninstall_script() -> String {
    LEGACY_ZAP_UNINSTALL_SCRIPT_TEMPLATE
        .replace("{legacy_dir}", LEGACY_ZAP_SERVER_DIR)
        .replace("{legacy_binary_prefix}", LEGACY_ZAP_BINARY_PREFIX)
}

/// 返回远端 remote-server 二进制文件名。
pub fn binary_name() -> &'static str {
    ChannelState::channel().cli_command_name()
}

/// 返回当前 channel 和客户端版本对应的远端二进制完整路径。
///
/// ZapNG release 构建带 `GIT_RELEASE_TAG`
/// 时使用版本后缀,这样新版本会自然触发重新安装;源码本地构建没有
/// release tag,仍使用无后缀路径。
pub fn remote_server_binary() -> String {
    let dir = remote_server_dir();
    let name = binary_name();
    match ChannelState::channel() {
        Channel::Oss if ChannelState::app_version().is_none() => format!("{dir}/{name}"),
        Channel::Oss | Channel::Integration => format!("{dir}/{name}-{}", pinned_version()),
    }
}

/// 返回检查远端 remote-server 二进制存在且可执行的 shell 命令。
///
/// 与上游一致,这里实际运行 `--version`,而不只是 `test -x`;
/// 这样可以把损坏或无法解析参数的二进制提前识别出来。
pub fn binary_check_command() -> String {
    format!("{} --version", remote_server_binary())
}

/// Name of the tarball the SCP fallback uploads into [`remote_server_dir`]
/// for the install script to extract.
pub const SCP_UPLOAD_TARBALL_NAME: &str = "zap-ng-upload.tar.gz";

/// Returns the shell command that checks whether an earlier install set up
/// the remote, so that a missing binary is installed as an update instead of
/// prompting as a first install.
///
/// Exits 0 when [`remote_server_dir`] holds anything besides what a failed
/// install leaves behind: the directory itself, the install script's
/// `.install.*` staging directories and the SCP fallback's uploaded tarball.
/// An earlier install leaves a binary, or the daemon's socket and data
/// directories, which outlast the removal of a stale binary. Exits 1
/// otherwise, also when the directory doesn't exist.
pub fn previous_install_check_command() -> String {
    // The directory stays unquoted so that the remote shell expands its `~`.
    format!(
        "find {} -mindepth 1 -maxdepth 1 ! -name '.install.*' \
         ! -name '{SCP_UPLOAD_TARBALL_NAME}' | grep -q .",
        remote_server_dir()
    )
}

/// Returns the shell command to remove the current remote-server binary.
///
/// The global bundled resources directory is deliberately left in place:
/// the next install overwrites it, and an older daemon that is still
/// running parsed its skills at startup.
pub fn remote_server_removal_command() -> String {
    format!("rm -f {}", remote_server_binary())
}

/// Whether `file_name` names the binary of a version of this channel's
/// remote server, `{binary_name}-<version>`, the version starting with a
/// digit or with `v` and a digit. The unversioned binary, the SCP
/// fallback's uploaded tarballs and the daemon directories are not.
pub fn is_versioned_binary_name(file_name: &str) -> bool {
    let Some(version) = file_name
        .strip_prefix(binary_name())
        .and_then(|rest| rest.strip_prefix('-'))
    else {
        return false;
    };
    version
        .strip_prefix('v')
        .unwrap_or(version)
        .starts_with(|c: char| c.is_ascii_digit())
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && !version.ends_with(".tar.gz")
}

/// Removes the binaries that other versions of this channel's remote server
/// left in `dir`, beside `current`, the file name of the binary that runs
/// this. A binary named in `running`, the file names of the executables of
/// running processes, stays: an older client may still use it. Removes
/// nothing when `current` is not a versioned binary. Returns the file names
/// removed.
pub fn remove_old_binaries(
    dir: &std::path::Path,
    current: &str,
    running: &std::collections::HashSet<std::ffi::OsString>,
) -> Vec<String> {
    if !is_versioned_binary_name(current) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut removed = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        // `file_type` does not follow symlinks, so a link is never removed.
        let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
        if !is_file
            || name_str == current
            || !is_versioned_binary_name(name_str)
            || running.contains(&name)
        {
            continue;
        }
        match std::fs::remove_file(entry.path()) {
            Ok(()) => removed.push(name_str.to_owned()),
            Err(e) => log::warn!("Failed to remove the old remote server binary {name_str}: {e}"),
        }
    }
    removed
}

/// 返回用于版本化安装路径的版本号。优先使用编译时注入的
/// `GIT_RELEASE_TAG`;没有 release tag 时回退到 `CARGO_PKG_VERSION`,
/// 让需要版本化路径的 channel 保持确定性,并在缺少对应 release 资产时
/// 清晰失败,而不是误用无版本路径。
fn pinned_version() -> &'static str {
    ChannelState::app_version().unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Returns the version key used to identify remote-server download artifacts.
///
/// This must match the versioning used by [`download_tarball_url`] and
/// [`install_script`], so versioned download URLs do not reuse stale tarballs
/// from a previous client version.
pub fn remote_server_artifact_version() -> &'static str {
    match ChannelState::channel() {
        Channel::Oss => REMOTE_SERVER_ARTIFACT_VERSION_UNPINNED,
        Channel::Integration => pinned_version(),
    }
}

/// Name of the global, version-independent resources directory inside
/// [`remote_server_dir`], populated by the install script from the
/// artifact's `resources/` tree (bundled skills, settings schema).
pub const BUNDLED_RESOURCES_DIR_NAME: &str = "bundled_resources";

/// Returns the global, version-independent directory where the install
/// script places the artifact's `resources/` tree.
pub fn remote_server_bundled_resources_dir() -> String {
    format!("{}/{}", remote_server_dir(), BUNDLED_RESOURCES_DIR_NAME)
}

/// 安装脚本模板独立放在 `.sh` 文件里方便维护。
/// `{download_url}` 等占位符由 [`install_script`] 替换。
const INSTALL_SCRIPT_TEMPLATE: &str = include_str!("install_remote_server.sh");

/// 返回安装脚本。`staging_tarball_path` 非空时,脚本跳过远端下载,
/// 改为解压客户端通过 SCP 预上传的 tarball。
///
/// `expected_sha256` is the SHA-256 the downloaded tarball must have, which the client read from
/// the release's signed SHA-256 file ([`signed_sha256`]). Without it the script downloads that
/// file itself, unsigned. An uploaded tarball is checked against it on a host that can.
///
/// It installs the remote server of the release `release_tag`, or of the newest release when that
/// is `None`.
pub fn install_script(
    release_tag: Option<&str>,
    staging_tarball_path: Option<&str>,
    expected_sha256: Option<&str>,
) -> String {
    install_script_for(release_tag, staging_tarball_path, expected_sha256)
}

/// The install script of a build made from the release `tag`, or from no release: the script then
/// looks up the newest release's tag.
fn install_script_for(
    tag: Option<&str>,
    staging_tarball_path: Option<&str>,
    expected_sha256: Option<&str>,
) -> String {
    install_script_with_network_timeout(tag, staging_tarball_path, expected_sha256, NETWORK_TIMEOUT)
}

/// [`install_script`] whose downloads give up after `network_timeout` without a connection or
/// without data: short for a client that has the tarball and can send it at once.
pub fn install_script_with_network_timeout(
    tag: Option<&str>,
    staging_tarball_path: Option<&str>,
    expected_sha256: Option<&str>,
    network_timeout: Duration,
) -> String {
    let version_suffix = version_suffix();
    // The script fills in the release's version and the system it runs on.
    let download_url = release_tarball_url("v$release_version", "$os_name", "$arch_name");
    INSTALL_SCRIPT_TEMPLATE
        .replace("{release_tag}", tag.unwrap_or(""))
        .replace("{latest_release_url}", &latest_release_url())
        .replace("{checksum_url}", &checksum_url(&download_url))
        .replace("{expected_sha256}", expected_sha256.unwrap_or(""))
        .replace("{network_timeout}", &network_timeout.as_secs().to_string())
        .replace("{download_url}", &download_url)
        .replace("{install_dir}", &remote_server_dir())
        .replace("{binary_name}", binary_name())
        .replace("{version_suffix}", &version_suffix)
        .replace("{bundled_resources_dir_name}", BUNDLED_RESOURCES_DIR_NAME)
        .replace("{staging_tarball_path}", staging_tarball_path.unwrap_or(""))
}

/// The URL of the SSH extension's tarball that the release `tag` has for `os` and `arch`, named
/// `zap-ng-ssh-extension-<version>-<os>-<arch>.tar.gz` by .github/workflows/release.yml, the version being the tag
/// without its `v`.
fn release_tarball_url(tag: &str, os: &str, arch: &str) -> String {
    let version = tag.strip_prefix('v').unwrap_or(tag);
    format!(
        "{}/download/{tag}/zap-ng-ssh-extension-{version}-{os}-{arch}.tar.gz",
        releases_url()
    )
}

/// The release tag in a URL of a release's file, `.../releases/download/<tag>/<file>`.
pub fn release_tag_in_download_url(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("/releases/download/")?;
    let (tag, _) = rest.split_once('/')?;
    (!tag.is_empty()).then_some(tag)
}

/// The URL of the SHA-256 file that a release publishes beside the CLI tarball at `tarball_url`:
/// the tarball's name with `.sha256` appended, holding a line of `sha256sum` output, as
/// .github/workflows/release.yml writes it.
pub fn checksum_url(tarball_url: &str) -> String {
    format!("{tarball_url}.sha256")
}

/// The SHA-256 in a release's SHA-256 file, in lower-case hex: the first word of its first line.
/// None when that isn't a SHA-256.
pub fn parse_checksum_file(contents: &str) -> Option<String> {
    let sha256 = contents.lines().next()?.split_whitespace().next()?;
    (sha256.len() == 64 && sha256.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| sha256.to_ascii_lowercase())
}

/// The URL of the signature that a release publishes beside the SHA-256 file at `checksum_url`:
/// that file's name with `.asc` appended, as .github/workflows/release.yml writes it.
pub fn signature_url(checksum_url: &str) -> String {
    format!("{checksum_url}.asc")
}

/// The Ed25519 public key, in base64, of the OpenPGP key that releases sign their SHA-256 files
/// with: the key that signs the packages of q0wkp/pkgs, whose secret half is the release
/// workflow's secret PKGS_SIGNING_KEY. A release's own client is the only one that checks its
/// signature, so the key can be replaced between two releases.
#[cfg(not(target_family = "wasm"))]
const RELEASE_SIGNING_PUBLIC_KEY: &str = include_str!("release_signing_key.pub");

/// The key that this build's releases are signed with, in base64.
#[cfg(not(target_family = "wasm"))]
pub fn release_signing_public_key() -> &'static str {
    #[cfg(feature = "integration_tests")]
    if let Some(releases) = test_releases::get() {
        return &releases.signing_public_key;
    }
    RELEASE_SIGNING_PUBLIC_KEY
}

/// The SHA-256 of the CLI tarball at `tarball_url`, from `checksum_file`, the contents of the
/// release's SHA-256 file, once `signature_file`, the contents of its signature, shows that the
/// release workflow wrote that file, and that it wrote it for this tarball.
///
/// The SHA-256 file is downloaded from where the tarball is, so by itself it only tells a damaged
/// download from a whole one. The signature also tells a tarball the release workflow built from
/// one put in its place.
#[cfg(not(target_family = "wasm"))]
pub fn signed_sha256(
    checksum_file: &str,
    signature_file: &str,
    tarball_url: &str,
) -> Result<String> {
    sha256_signed_with(
        release_signing_public_key(),
        checksum_file,
        signature_file,
        tarball_url,
    )
}

/// [`signed_sha256`] with the Ed25519 key `public_key`, in base64, in place of the releases' own.
#[cfg(not(target_family = "wasm"))]
pub fn sha256_signed_with(
    public_key: &str,
    checksum_file: &str,
    signature_file: &str,
    tarball_url: &str,
) -> Result<String> {
    use base64::prelude::{BASE64_STANDARD, Engine as _};
    use ring::signature::{ED25519, UnparsedPublicKey};

    let public_key = BASE64_STANDARD
        .decode(public_key.trim())
        .map_err(|error| anyhow!("the release signing key is not base64: {error}"))?;
    let signature = OpenPgpSignature::parse(signature_file)
        .map_err(|error| anyhow!("the signature of {tarball_url}.sha256 can't be read: {error}"))?;
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(
            signature.digest_of(checksum_file.as_bytes()).as_ref(),
            &signature.signature,
        )
        .map_err(|_| {
            anyhow!("the SHA-256 file of {tarball_url} does not carry the release's signature")
        })?;

    // A signed file of another release or system would pass the check above: sha256sum's line
    // names the file after the SHA-256, with a `*` before it in binary mode.
    let tarball_name = tarball_url.rsplit('/').next().unwrap_or(tarball_url);
    let signed_name = checksum_file
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .map(|name| name.strip_prefix('*').unwrap_or(name));
    if signed_name != Some(tarball_name) {
        return Err(anyhow!(
            "the SHA-256 file of {tarball_url} is signed, but for {}",
            signed_name.unwrap_or("no file")
        ));
    }
    parse_checksum_file(checksum_file)
        .ok_or_else(|| anyhow!("the SHA-256 file of {tarball_url} holds no SHA-256"))
}

/// An ASCII-armored detached OpenPGP signature as `gpg --armor --detach-sign` writes one with an
/// Ed25519 key: a version 4 signature packet over a binary document (RFC 4880, section 5.2.3,
/// with the EdDSA algorithm of RFC 9580, section 9.1). Nothing else is accepted.
#[cfg(not(target_family = "wasm"))]
struct OpenPgpSignature {
    /// The packet's fields that are hashed after the document, with the trailer that ends them.
    hashed_trailer: Vec<u8>,
    digest: &'static ring::digest::Algorithm,
    /// The signature's two halves, R and S, 32 bytes each.
    signature: [u8; 64],
}

#[cfg(not(target_family = "wasm"))]
impl OpenPgpSignature {
    const SIGNATURE_PACKET: u8 = 2;
    const BINARY_DOCUMENT: u8 = 0;
    const EDDSA: u8 = 22;
    const SHA256: u8 = 8;
    const SHA512: u8 = 10;

    fn parse(armored: &str) -> Result<Self> {
        use base64::prelude::{BASE64_STANDARD, Engine as _};

        // The armor is a header line, optional `Key: Value` lines, a blank line, the data in
        // base64, a checksum line starting with `=` and a footer line.
        let mut lines = armored.lines().map(str::trim);
        if lines.next() != Some("-----BEGIN PGP SIGNATURE-----") {
            return Err(anyhow!("it is not an armored OpenPGP signature"));
        }
        let data: String = lines
            .skip_while(|line| !line.is_empty())
            .take_while(|line| !line.starts_with('=') && !line.starts_with("-----"))
            .collect();
        let packet = BASE64_STANDARD
            .decode(data)
            .map_err(|error| anyhow!("its base64 is damaged: {error}"))?;

        let body = Self::packet_body(&packet)?;
        let malformed = || anyhow!("its signature packet is cut short");
        let [
            version,
            kind,
            key_algorithm,
            hash_algorithm,
            hashed_high,
            hashed_low,
            ..,
        ] = *body
        else {
            return Err(malformed());
        };
        if version != 4 || kind != Self::BINARY_DOCUMENT || key_algorithm != Self::EDDSA {
            return Err(anyhow!(
                "it is not a version 4 EdDSA signature of a binary document"
            ));
        }
        let digest = match hash_algorithm {
            Self::SHA256 => &ring::digest::SHA256,
            Self::SHA512 => &ring::digest::SHA512,
            other => return Err(anyhow!("it uses the unsupported hash algorithm {other}")),
        };
        let hashed_end = 6 + usize::from(u16::from_be_bytes([hashed_high, hashed_low]));
        let hashed = body.get(..hashed_end).ok_or_else(malformed)?;
        let [unhashed_high, unhashed_low] =
            *body.get(hashed_end..hashed_end + 2).ok_or_else(malformed)?
        else {
            return Err(malformed());
        };
        // After the unhashed subpackets come two bytes of the digest, then R and S.
        let numbers_start =
            hashed_end + 2 + usize::from(u16::from_be_bytes([unhashed_high, unhashed_low])) + 2;
        let mut numbers = body.get(numbers_start..).ok_or_else(malformed)?;
        let mut signature = [0; 64];
        for half in signature.as_chunks_mut::<32>().0 {
            let [bits_high, bits_low, rest @ ..] = numbers else {
                return Err(malformed());
            };
            // A multiprecision integer drops its leading zero bytes.
            let length = usize::from(u16::from_be_bytes([*bits_high, *bits_low])).div_ceil(8);
            let (number, rest) = rest.split_at_checked(length).ok_or_else(malformed)?;
            if length > 32 {
                return Err(anyhow!("it is not an Ed25519 signature"));
            }
            half[32 - length..].copy_from_slice(number);
            numbers = rest;
        }

        let mut hashed_trailer = hashed.to_vec();
        hashed_trailer.extend([4, 0xff]);
        hashed_trailer.extend(u32::try_from(hashed.len())?.to_be_bytes());
        Ok(Self {
            hashed_trailer,
            digest,
            signature,
        })
    }

    /// The body of the signature packet that `packet` starts with, in either header format.
    fn packet_body(packet: &[u8]) -> Result<&[u8]> {
        let malformed = || anyhow!("its packet header is damaged");
        let (&tag, rest) = packet.split_first().ok_or_else(malformed)?;
        let (kind, length_bytes) = if tag & 0xc0 == 0xc0 {
            // New format: the length is one byte below 192, two bytes below 224.
            let first = *rest.first().ok_or_else(malformed)?;
            (tag & 0x3f, if first < 192 { 1 } else { 2 })
        } else if tag & 0x80 == 0x80 {
            // Old format: the tag's low two bits give the length's size.
            let length_bytes = match tag & 3 {
                0 => 1,
                1 => 2,
                2 => 4,
                _ => return Err(malformed()),
            };
            ((tag >> 2) & 0xf, length_bytes)
        } else {
            return Err(malformed());
        };
        if kind != Self::SIGNATURE_PACKET {
            return Err(anyhow!("it does not start with a signature packet"));
        }
        let (length, body) = rest.split_at_checked(length_bytes).ok_or_else(malformed)?;
        let length = if tag & 0xc0 == 0xc0 && length_bytes == 2 {
            ((usize::from(length[0]) - 192) << 8) + usize::from(length[1]) + 192
        } else {
            length
                .iter()
                .fold(0, |length, &byte| (length << 8) | usize::from(byte))
        };
        body.get(..length).ok_or_else(malformed)
    }

    /// What the key signed for `document`: the digest of the document followed by the packet's
    /// hashed fields.
    fn digest_of(&self, document: &[u8]) -> ring::digest::Digest {
        let mut context = ring::digest::Context::new(self.digest);
        context.update(document);
        context.update(&self.hashed_trailer);
        context.finish()
    }
}

/// Checks that the file at `path` has the SHA-256 that `checksum_file`, the contents of the
/// release's SHA-256 file, holds. The error says which file it was, by `name`.
pub fn verify_sha256(path: &std::path::Path, checksum_file: &str, name: &str) -> Result<()> {
    let expected = parse_checksum_file(checksum_file)
        .ok_or_else(|| anyhow!("the SHA-256 file of {name} holds no SHA-256"))?;
    let actual = sha256_of_file(path)?;
    if actual != expected {
        return Err(anyhow!(
            "SHA-256 mismatch for {name}: expected {expected}, got {actual}"
        ));
    }
    Ok(())
}

/// The SHA-256 of the file at `path`, in lower-case hex.
pub fn sha256_of_file(path: &std::path::Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut hasher)?;
    Ok(hex::encode(hasher.finalize()))
}

/// ZapNG's releases, for this computer and the hosts alike.
fn releases_url() -> &'static str {
    #[cfg(feature = "integration_tests")]
    if let Some(releases) = test_releases::get() {
        return &releases.url;
    }
    "https://github.com/q0wkp/zap-ng/releases"
}

/// The page that redirects to the newest release's page, `.../releases/tag/<tag>`.
pub fn latest_release_url() -> String {
    format!("{}/latest", releases_url())
}

/// The tag of the release whose page `url` is, `.../releases/tag/<tag>`.
pub fn release_tag_in_url(url: &str) -> Option<&str> {
    let (_, tag) = url.trim().rsplit_once("/releases/tag/")?;
    (!tag.is_empty() && !tag.contains('/')).then_some(tag)
}

fn version_suffix() -> String {
    match ChannelState::channel() {
        Channel::Oss if ChannelState::app_version().is_none() => String::new(),
        Channel::Oss | Channel::Integration => format!("-{}", pinned_version()),
    }
}

/// The release tag this build was made from. A build without one installs the remote server of
/// the newest release, whose tag [`latest_release_url`] redirects to.
pub fn release_tag() -> Option<&'static str> {
    #[cfg(feature = "integration_tests")]
    if let Some(releases) = test_releases::get() {
        return Some(releases.tag);
    }
    ChannelState::app_version()
}

/// The URL of the CLI tarball that the release `tag` has for `platform`.
pub fn download_tarball_url(tag: &str, platform: &RemotePlatform) -> String {
    release_tarball_url(tag, platform.os.as_str(), platform.arch.as_str())
}

/// ZapNG fork:开发模式(DEBUG 源码构建,无 release tag)下,
/// SSH transport 不再从 GitHub 下载陈旧的发行版,而是本地交叉编译
/// 当前 `warp` 二进制并上传。下面这些常量集中描述该交叉编译产物,
/// 与 `script/deploy_remote_server` 保持一致(同 profile / 同 features /
/// 同 target),避免两处分叉。
///
/// 交叉编译目标三元组。
pub const DEV_MUSL_TARGET: &str = "x86_64-unknown-linux-musl";

/// 交叉编译使用的 cargo profile。对应 `Cargo.toml` 的 `[profile.dev-remote]`,
/// 它继承 `dev` 并 strip 符号以减小体积、加快上传。
pub const DEV_REMOTE_PROFILE: &str = "dev-remote";

/// 交叉编译启用的 features,与 `script/deploy_remote_server` 一致。
pub const DEV_REMOTE_FEATURES: &str = "release_bundle,crash_reporting,standalone,agent_mode_debug";

/// 判断当前是否处于「开发模式 remote-server 安装」路径。
///
/// 默认条件:DEBUG 构建(`debug_assertions`)且没有注入 `GIT_RELEASE_TAG`
/// (`release_tag().is_none()`,即源码本地构建,非发行版)。这与
/// `remote_server_binary()` / `release_tag()` 中对「无 release tag」的
/// 判定保持同一标准。release 构建恒为 `false`,行为完全不变。
///
/// 显式覆盖:设置 `WARP_REMOTE_SERVER_FROM_LOCAL=1` 强制走本地交叉编译路径
/// (`0`/未设视为关闭)。用于 release 构建里临时联调本地 remote-server。
pub fn is_dev_source_build() -> bool {
    if let Some(raw) = std::env::var_os("WARP_REMOTE_SERVER_FROM_LOCAL") {
        let lossy = raw.to_string_lossy();
        let trimmed = lossy.trim();
        let disabled =
            trimmed.is_empty() || trimmed == "0" || trimmed.eq_ignore_ascii_case("false");
        if !disabled {
            return true;
        }
    }
    cfg!(debug_assertions) && release_tag().is_none()
}

/// 检查二进制是否存在的超时。
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

/// 常规远端安装脚本超时。
pub const INSTALL_TIMEOUT: Duration = Duration::from_secs(180);

/// How long a download on the remote host waits for a connection, or for data.
pub const NETWORK_TIMEOUT: Duration = Duration::from_secs(15);

/// [`NETWORK_TIMEOUT`] where the client has the tarball and sends it once the host has failed.
pub const NETWORK_TIMEOUT_WITH_STORED_TARBALL: Duration = Duration::from_secs(5);

/// SCP fallback 包含本地下载、上传和远端解压,给它更宽松的超时。
pub const SCP_INSTALL_TIMEOUT: Duration = Duration::from_secs(240);

/// 开发模式交叉编译可能要从头编译整个 crate 图,给它一个很宽松的超时。
pub const DEV_CROSS_COMPILE_TIMEOUT: Duration = Duration::from_secs(900);

/// 开发模式上传本地交叉编译产物的超时。dev 二进制(未优化 + 调试信息)有
/// 数百 MB,即便 scp 开了 `-C` 压缩,跨公网上传也可能要数分钟,因此给一个
/// 远超 `SCP_INSTALL_TIMEOUT` 的宽松上限。
pub const DEV_UPLOAD_TIMEOUT: Duration = Duration::from_secs(1800);

/// The releases of an integration test, which stand in for ZapNG's: the test serves them itself
/// and signs them with a key of its own.
#[cfg(feature = "integration_tests")]
pub mod test_releases {
    use std::sync::OnceLock;

    pub struct TestReleases {
        /// The page the releases' files and the newest release are found under.
        pub url: String,
        /// The release the build under test is taken to be made from.
        pub tag: &'static str,
        /// The Ed25519 key, in base64, that the releases are signed with.
        pub signing_public_key: String,
    }

    static RELEASES: OnceLock<TestReleases> = OnceLock::new();

    /// Has this process take `releases` for ZapNG's. Called once, before the app starts.
    pub fn stand_in(releases: TestReleases) {
        assert!(
            RELEASES.set(releases).is_ok(),
            "a test has one set of releases"
        );
    }

    pub(super) fn get() -> Option<&'static TestReleases> {
        RELEASES.get()
    }
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
