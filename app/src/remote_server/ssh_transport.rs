// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: made the remote server install verify the CLI tarball against a signed SHA-256, report failed installs correctly and use versioned release file names; renamed the Warp and Zap names to ZapNG; dropped the comment on Warp's Local channel binary.

//! SSH-specific implementation of [`RemoteTransport`].
//!
//! [`SshTransport`] uses an existing SSH ControlMaster socket to check/install
//! the remote server binary and to launch the `remote-server-proxy` process
//! whose stdin/stdout become the protocol channel.
use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ::remote_server::client::RemoteServerClient;
use ::remote_server::manager::RemoteServerExitStatus;
use ::remote_server::setup::{
    PreinstallCheckResult, RemotePlatform, parse_uname_output, remote_server_daemon_dir,
};
use anyhow::{Result, anyhow};
use remote_server::auth::RemoteServerAuthContext;
use remote_server::ssh::ssh_args;
use remote_server::transport::{Connection, ControlPath, Error, InstallOutcome, RemoteTransport};
use warpui::r#async::{FutureExt as _, executor};

#[path = "ssh_transport/installation.rs"]
pub(crate) mod installation;

/// SSH transport: connects via a ControlMaster socket.
///
/// `socket_path` is the local Unix socket created by the ControlMaster
/// process (`ssh -N -o ControlMaster=yes -o ControlPath=<path>`). All SSH
/// commands (binary check, install, proxy launch) are multiplexed through
/// this socket without re-authenticating.
/// The server on the remote host that the transports of one SSH connection settled on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChosenServer {
    /// ZapNG's own server of this build's version.
    #[default]
    Own,
    /// Warp's official server, at this path.
    Official(String),
    /// ZapNG's own server of another version, installed on the host earlier, at this path:
    /// used when this build's could not be installed.
    Installed(String),
}

/// The server the transports of one SSH connection settled on, shared between them.
pub type ServerChoice = Arc<std::sync::Mutex<ChosenServer>>;

/// A server binary a check found on the remote host.
type FoundServer = Arc<std::sync::Mutex<Option<String>>>;

#[derive(Clone)]
pub struct SshTransport {
    socket_path: PathBuf,
    auth_context: Arc<RemoteServerAuthContext>,
    /// Whether Warp owns the ControlMaster behind `socket_path`. `false`
    /// when the SSH wrapper attached to a master the user already had
    /// running, in which case Warp must not run `ssh -O exit` against it
    /// on teardown.
    warp_owns_control_master: bool,
    /// The binary of Warp's official server found on the host while ZapNG's own was missing:
    /// what [`Self::use_official_server`] settles on.
    official_server_candidate: FoundServer,
    /// The server this transport settled on, on the remote host. Shared by the clones of a
    /// transport, so that a reconnect starts the same server.
    server_choice: ServerChoice,
    /// What the last check found of the original Zap's SSH extension on the host, and what
    /// was decided about it. Shared by the clones of a transport.
    legacy_zap_server: Arc<LegacyZapServer>,
    /// Set on a transport that reaches the server of another user of the host through a
    /// relay, in place of the login user's own.
    relay: Option<RelayEnd>,
}

/// The login user's end of a relay to the server of another user of the host (the user of a
/// shell entered with `sudo -s` or `su`): what `remote-server-relay` is started with.
#[derive(Clone)]
pub struct RelayEnd {
    /// The socket the relay listens on, on the host.
    pub socket: String,
    /// The user whose proxy the relay accepts.
    pub peer_user: String,
    /// Told each time the relay is started, since the proxy that connects to it has to be
    /// started then, from that user's shell.
    pub started: async_channel::Sender<()>,
    /// The name of the copy of the login user's install that the relay keeps for that user
    /// while it runs, where the user cannot enter the login user's home directory.
    pub copy: Option<String>,
}

/// The directories a relay's copy of the install is tried in, in order: one where programs
/// may not be run (mounted `noexec`) is passed over.
pub const RELAY_COPY_PARENTS: [&str; 3] = ["/tmp", "/var/tmp", "/dev/shm"];

/// The name of the server's binary in a relay's copy of the install.
pub const RELAY_COPY_BINARY: &str = "server";

/// The SSH extension of the original Zap on a host. ZapNG does not speak its protocol, and
/// the two extensions are not kept on a host side by side: ZapNG's is installed over it only
/// once the user agreed to its removal.
#[derive(Default)]
struct LegacyZapServer {
    /// The last check found it on the host, ZapNG's own missing.
    found: AtomicBool,
    /// The user agreed to its removal: the next install removes it first.
    remove_on_install: AtomicBool,
}

impl fmt::Debug for SshTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SshTransport")
            .field("socket_path", &self.socket_path)
            .field("warp_owns_control_master", &self.warp_owns_control_master)
            .finish_non_exhaustive()
    }
}

impl SshTransport {
    pub fn new(
        socket_path: PathBuf,
        auth_context: Arc<RemoteServerAuthContext>,
        warp_owns_control_master: bool,
    ) -> Self {
        Self {
            socket_path,
            auth_context,
            warp_owns_control_master,
            official_server_candidate: Default::default(),
            server_choice: Default::default(),
            legacy_zap_server: Default::default(),
            relay: None,
        }
    }

    /// Has the transport start a relay to another user's server instead of the login
    /// user's proxy.
    pub fn through_relay(mut self, relay: RelayEnd) -> Self {
        self.relay = Some(relay);
        self
    }

    /// Whether the last check found the SSH extension of the original Zap on the host,
    /// ZapNG's own missing.
    pub fn legacy_zap_server_found(&self) -> bool {
        self.legacy_zap_server.found.load(Ordering::Relaxed)
    }

    /// Has the next install remove the original Zap's SSH extension from the host first.
    /// Called once the user agreed to it.
    pub fn remove_legacy_zap_server_on_install(&self) {
        self.legacy_zap_server
            .remove_on_install
            .store(true, Ordering::Relaxed);
    }

    /// Whether the last check found Warp's official server on the host, ZapNG's own missing.
    pub fn official_server_available(&self) -> bool {
        self.official_server_candidate
            .lock()
            .is_ok_and(|candidate| candidate.is_some())
    }

    /// Settles on Warp's official server, as the last check found it. Returns whether there
    /// was one to settle on.
    pub fn use_official_server(&self) -> bool {
        let candidate = self
            .official_server_candidate
            .lock()
            .ok()
            .and_then(|candidate| candidate.clone());
        let Some(candidate) = candidate else {
            return false;
        };
        if let Ok(mut choice) = self.server_choice.lock() {
            *choice = ChosenServer::Official(candidate);
        }
        true
    }

    /// Shares which server was settled on with the other transports of the same SSH
    /// connection, so that one made for a reconnect starts the same server.
    pub fn sharing_server_choice(mut self, choice: ServerChoice) -> Self {
        self.server_choice = choice;
        self
    }

    fn chosen_server(&self) -> ChosenServer {
        self.server_choice
            .lock()
            .map(|choice| choice.clone())
            .unwrap_or_default()
    }

    pub fn socket_path(&self) -> &PathBuf {
        &self.socket_path
    }

    pub fn warp_owns_control_master(&self) -> bool {
        self.warp_owns_control_master
    }

    pub fn remote_daemon_socket_path(&self) -> String {
        format!(
            "{}/{}",
            remote_server_daemon_dir(&self.auth_context.remote_server_identity_key()),
            ::remote_server::setup::daemon_socket_name(),
        )
    }

    pub fn remote_daemon_pid_path(&self) -> String {
        format!(
            "{}/{}",
            remote_server_daemon_dir(&self.auth_context.remote_server_identity_key()),
            ::remote_server::setup::daemon_pid_name(),
        )
    }

    fn remote_proxy_command(&self) -> String {
        // Warp's official server is started as ZapNG's own is: the two take the same command.
        let binary = match self.chosen_server() {
            ChosenServer::Own => ::remote_server::setup::remote_server_binary(),
            ChosenServer::Official(binary) | ChosenServer::Installed(binary) => binary,
        };
        if let Some(relay) = &self.relay {
            let copy = relay
                .copy
                .as_ref()
                .map(|copy| format!(" --copy {}", shell_words::quote(copy)))
                .unwrap_or_default();
            return format!(
                "{binary} remote-server-relay --socket {} --peer-user {}{copy}",
                shell_words::quote(&relay.socket),
                shell_words::quote(&relay.peer_user)
            );
        }
        let identity_key = self.auth_context.remote_server_identity_key();
        let quoted_identity_key = shell_words::quote(&identity_key);
        format!("{binary} remote-server-proxy --identity-key {quoted_identity_key}")
    }

    /// The path of the server's binary as another user of the host reaches it. `login_home`
    /// is the home directory of the user who logged in, where it is installed. `None` when
    /// the connection uses Warp's server, which has no relay. ZapNG's own of an earlier
    /// version may lack it too: a relay started from that one then fails to start.
    pub fn own_server_binary(&self, login_home: &str) -> Option<String> {
        let binary = match self.chosen_server() {
            ChosenServer::Own => ::remote_server::setup::remote_server_binary(),
            ChosenServer::Installed(binary) => binary,
            ChosenServer::Official(_) => return None,
        };
        Some(match binary.strip_prefix("~/") {
            Some(rest) => format!("{}/{rest}", login_home.trim_end_matches('/')),
            None => binary,
        })
    }

    /// The command that, run in a shell of another user of the host, starts that user's
    /// proxy from the server's `binary` and has it speak through the relay at `socket`.
    pub fn relayed_proxy_command(&self, binary: &str, socket: &str) -> String {
        let identity_key = self.auth_context.remote_server_identity_key();
        // The shell goes on at once: the proxy leaves its session, and nothing of it is
        // left open for the shell to wait on.
        format!(
            "{} remote-server-proxy --identity-key {} --via {} </dev/null >/dev/null 2>&1 &",
            shell_words::quote(binary),
            shell_words::quote(&identity_key),
            shell_words::quote(socket)
        )
    }

    /// As [`Self::relayed_proxy_command`], from the copy of the install named `copy` that
    /// the relay makes when it starts: the command waits for it to appear.
    pub fn relayed_proxy_command_from_copy(&self, copy: &str, socket: &str) -> String {
        let identity_key = self.auth_context.remote_server_identity_key();
        let script = format!(
            r#"i=0; while [ $i -lt 150 ]; do for t in {parents}; do b="$t"/{copy}/{RELAY_COPY_BINARY}; if [ -x "$b" ]; then exec "$b" remote-server-proxy --identity-key {identity_key} --via {socket}; fi; done; i=$((i+1)); sleep 0.1; done"#,
            parents = RELAY_COPY_PARENTS.join(" "),
            copy = shell_words::quote(copy),
            identity_key = shell_words::quote(&identity_key),
            socket = shell_words::quote(socket),
        );
        format!(
            "sh -c {} </dev/null >/dev/null 2>&1 &",
            shell_words::quote(&script)
        )
    }
}

/// Runs `uname -sm` on the remote host via the ControlMaster socket and
/// parses the output into a [`RemotePlatform`].
/// The binary of Warp's official server on the remote host, if one is installed there and
/// runs. Nothing on the host is changed.
async fn find_official_server(socket_path: &Path) -> Option<String> {
    let output = remote_server::ssh::run_ssh_command(
        socket_path,
        &remote_server::setup::official_server_find_command(),
        ::remote_server::setup::CHECK_TIMEOUT,
    )
    .await
    .ok()?;
    if !output.status.success() {
        return None;
    }
    remote_server::setup::parse_official_server_path(&String::from_utf8_lossy(&output.stdout))
}

/// The newest binary of ZapNG's own server on the remote host that runs, of whatever version,
/// if one is installed there. Nothing on the host is changed.
async fn find_installed_server(socket_path: &Path) -> Option<String> {
    let output = remote_server::ssh::run_ssh_command(
        socket_path,
        &remote_server::setup::installed_server_find_command(),
        ::remote_server::setup::CHECK_TIMEOUT,
    )
    .await
    .ok()?;
    if !output.status.success() {
        return None;
    }
    remote_server::setup::parse_installed_server_path(&String::from_utf8_lossy(&output.stdout))
}

/// Whether the remote host has the SSH extension of the original Zap. A check that fails
/// counts as not found. Nothing on the host is changed.
async fn find_legacy_zap_server(socket_path: &Path) -> bool {
    remote_server::ssh::run_ssh_command(
        socket_path,
        &remote_server::setup::legacy_zap_server_check_command(),
        ::remote_server::setup::CHECK_TIMEOUT,
    )
    .await
    .is_ok_and(|output| output.status.success())
}

/// Removes the SSH extension of the original Zap from the remote host.
async fn uninstall_legacy_zap_server(socket_path: &Path) -> Result<(), Error> {
    let output = remote_server::ssh::run_ssh_script(
        socket_path,
        &remote_server::setup::legacy_zap_server_uninstall_script(),
        ::remote_server::setup::CHECK_TIMEOUT,
    )
    .await?;
    if output.status.success() {
        return Ok(());
    }
    Err(Error::ScriptFailed {
        exit_code: output.status.code().unwrap_or(-1),
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
    })
}

async fn detect_remote_platform(socket_path: &Path) -> Result<RemotePlatform, Error> {
    let output = remote_server::ssh::run_ssh_command(
        socket_path,
        "uname -sm",
        ::remote_server::setup::CHECK_TIMEOUT,
    )
    .await?;

    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        return parse_uname_output(&stdout);
    }

    let code = output.status.code().unwrap_or(-1);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(Error::Other(anyhow!(
        "uname -sm exited with code {code}: {stderr}"
    )))
}

// ===========================================================================
// ZapNG fork:开发模式 remote-server 安装路径
//
// 上游 / release 构建会让远端安装脚本从 GitHub releases 下载预编译的
// remote-server 二进制。但在本地源码构建(`cargo run`)时,这会下载到
// 「最新已发布」的陈旧二进制,而不是开发者刚改过的代码,导致根本无法
// 调试 remote-server 的改动。
//
// 因此在 DEBUG 且无 release tag 的源码构建下(见
// `remote_server::setup::is_dev_source_build()`),`install_binary()` 改为:
//   1. 本地把 `warp` 二进制交叉编译到 x86_64 musl(profile/features 与
//      `script/deploy_remote_server` 完全一致);
//   2. 通过已有的 SSH ControlMaster socket,用 `scp_upload` 把产物上传到
//      `::remote_server::setup::remote_server_binary()` 解析出的远端路径;
//   3. 完全跳过 GitHub 下载安装脚本。
//
// 如果交叉编译前置条件缺失(没装 musl target、没有 musl 链接器),不会
// 硬失败,而是打印清晰告警并回退到原有下载安装流程,保证 dev 仍可用。
// ===========================================================================

/// 开发模式交叉编译可能用到的 musl 链接器候选(按优先级)。
/// macOS 上一般是 `x86_64-linux-musl-gcc`(filosottile/musl-cross),
/// Linux 上常见为 `musl-gcc`。
const DEV_MUSL_LINKER_CANDIDATES: &[&str] = &["x86_64-linux-musl-gcc", "musl-gcc"];

/// 返回当前 workspace 根目录。
///
/// `ssh_transport.rs` 属于 `app` crate,`CARGO_MANIFEST_DIR` 指向
/// `<workspace>/app`,其父目录即 workspace 根。
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        // 理论上 `app` 一定有父目录;万一没有就退回 manifest 目录本身。
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")))
}

/// 返回追加了 `~/.cargo/bin`(及 `$CARGO_HOME/bin`)的 PATH。
///
/// warp 进程常由桌面环境或系统 `cargo` 拉起,其 PATH 可能只含 `/usr/bin`
/// 而不含 `~/.cargo/bin`。这会导致:
///   - `cargo zigbuild` 找不到 `cargo-zigbuild` 子命令 → 回退到 musl-gcc;
///   - cargo-zigbuild 自身找不到 `cargo` / `rustc`。
/// 交叉编译相关的子进程统一用这里返回的 PATH,保证两者都能解析到。
/// 若无需调整(无 HOME / 无法拼接)返回 `None`,调用方沿用继承的 PATH。
fn dev_build_path_env() -> Option<std::ffi::OsString> {
    let mut extra: Vec<PathBuf> = Vec::new();
    if let Some(cargo_home) = std::env::var_os("CARGO_HOME") {
        extra.push(PathBuf::from(cargo_home).join("bin"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        extra.push(PathBuf::from(home).join(".cargo").join("bin"));
    }
    if extra.is_empty() {
        return None;
    }
    let current = std::env::var_os("PATH").unwrap_or_default();
    extra.extend(std::env::split_paths(&current));
    std::env::join_paths(extra).ok()
}

/// 在 `PATH` 中查找首个可用的 musl 链接器,找不到返回 `None`。
fn find_musl_linker() -> Option<&'static str> {
    DEV_MUSL_LINKER_CANDIDATES.iter().copied().find(|linker| {
        command::blocking::Command::new(linker)
            .arg("--version")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    })
}

/// dev 交叉编译使用的构建后端。
enum DevBuildBackend {
    /// `cargo zigbuild`:zig 充当完整的 C/C++ musl 交叉工具链,无需单独安装
    /// `*-musl-gcc` / `*-musl-g++`,能正确编译 `freetype-sys` 等带 C/C++ 源码
    /// 的依赖。这是首选后端。
    Zigbuild,
    /// 原生 `cargo build` + musl 链接器。仅当系统装有完整的 musl C/C++ 交叉
    /// 工具链时才可靠 —— 只有 `*-musl-gcc`、缺 `*-musl-g++` 时,`freetype-sys`
    /// 之类的 C++ 依赖会编译失败。
    MuslGcc(&'static str),
}

/// 检测 `cargo-zigbuild` 是否可用。
///
/// 直接探测 `cargo-zigbuild --version`(二进制本身),而不是
/// `cargo zigbuild --version` —— 后者会被 `zigbuild` 子命令解析为未知参数
/// 而失败。探测用的 PATH 与实际构建一致(注入 `~/.cargo/bin`)。
fn cargo_zigbuild_available() -> bool {
    let mut cmd = command::blocking::Command::new("cargo-zigbuild");
    cmd.arg("--version");
    if let Some(path) = dev_build_path_env() {
        cmd.env("PATH", path);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// 选择 dev 交叉编译后端:优先 `cargo zigbuild`,回退到原生 `cargo build`
/// + musl 链接器。两者都不可用时返回 `None`,由调用方回退到下载安装。
fn select_dev_build_backend() -> Option<DevBuildBackend> {
    if cargo_zigbuild_available() {
        return Some(DevBuildBackend::Zigbuild);
    }
    find_musl_linker().map(DevBuildBackend::MuslGcc)
}

/// 检查 `x86_64-unknown-linux-musl` target 是否已通过 rustup 安装。
async fn musl_target_installed() -> bool {
    let output = command::r#async::Command::new("rustup")
        .arg("target")
        .arg("list")
        .arg("--installed")
        .kill_on_drop(true)
        .output()
        .await;
    match output {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .lines()
            .any(|line| line.trim() == remote_server::setup::DEV_MUSL_TARGET),
        // 拿不到 rustup 输出时保守地认为未安装,从而触发回退。
        _ => false,
    }
}

/// 交叉编译本地 `warp` 二进制到 musl,返回产物路径。
///
/// profile / features 与 `script/deploy_remote_server` 对齐。
async fn cross_compile_remote_server(backend: &DevBuildBackend) -> Result<PathBuf> {
    let root = workspace_root();
    // 当前 channel 对应的 `[[bin]]` 名(见 app/Cargo.toml)。
    let bin_name = remote_server::setup::binary_name();
    let backend_desc = match backend {
        DevBuildBackend::Zigbuild => "cargo-zigbuild".to_string(),
        DevBuildBackend::MuslGcc(linker) => format!("cargo-build/{linker}"),
    };
    log::info!(
        "dev remote-server: 交叉编译 {bin_name} -> {} (profile={}, backend={backend_desc})",
        remote_server::setup::DEV_MUSL_TARGET,
        remote_server::setup::DEV_REMOTE_PROFILE,
    );
    // 首次会编译整个 warp,耗时通常数分钟。stdout/stderr 直接 inherit 到运行
    // ZapNG 的终端,这样开发者能看到 cargo 的实时编译进度(否则全程静默,
    // 容易误以为卡死)。
    log::info!(
        "dev remote-server: 正在交叉编译,首次通常需数分钟 —— cargo 进度会打印到\
         运行 ZapNG 的终端"
    );

    let status = async {
        let mut cmd = command::r#async::Command::new("cargo");
        cmd.current_dir(&root);
        // 注入 `~/.cargo/bin`,确保 `cargo zigbuild` 能解析 `cargo-zigbuild`
        // 子命令,且 cargo-zigbuild 能找到 `cargo` / `rustc`。
        if let Some(path) = dev_build_path_env() {
            cmd.env("PATH", path);
        }
        match backend {
            // zigbuild 是 cargo 子命令,自带 zig 链接器与 C/C++ 交叉编译器,
            // 无需再设 LINKER env。
            DevBuildBackend::Zigbuild => {
                cmd.arg("zigbuild");
            }
            // 原生 cargo build:通过 env 指定 musl 链接器并覆盖 rustflags,
            // 避免 .cargo/config.toml 里 macOS 专用 flag 污染交叉编译。
            DevBuildBackend::MuslGcc(linker) => {
                cmd.arg("build")
                    .env("CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER", *linker)
                    .env(
                        "CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS",
                        "-C symbol-mangling-version=v0",
                    );
            }
        }
        cmd.arg("-p")
            .arg("warp")
            .arg("--bin")
            .arg(bin_name)
            .arg("--target")
            .arg(remote_server::setup::DEV_MUSL_TARGET)
            .arg("--profile")
            .arg(remote_server::setup::DEV_REMOTE_PROFILE)
            .arg("--features")
            .arg(remote_server::setup::DEV_REMOTE_FEATURES)
            // inherit:把 cargo 实时进度透到终端,而不是全程静默缓冲。
            .stdout(std::process::Stdio::inherit())
            .stderr(std::process::Stdio::inherit())
            .kill_on_drop(true)
            .status()
            .await
    }
    .with_timeout(remote_server::setup::DEV_CROSS_COMPILE_TIMEOUT)
    .await
    .map_err(|_| {
        anyhow!(
            "dev remote-server cross-compilation timed out (>{:?})",
            remote_server::setup::DEV_CROSS_COMPILE_TIMEOUT
        )
    })?
    .map_err(|e| anyhow!("Could not start the cargo build: {e}"))?;

    if !status.success() {
        let code = status.code().unwrap_or(-1);
        return Err(anyhow!(
            "cargo cross-compilation failed (exit {code}); see the cargo output in the terminal running ZapNG"
        ));
    }

    // 产物位置:`<target_dir>/<triple>/<profile>/<bin_name>`。
    // 优先读 `CARGO_TARGET_DIR`,否则回退到 `<workspace>/target`。仓库未在
    // `.cargo/config.toml` 里设 `[build] target-dir`,故只需考虑 env。
    let target_root = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    let binary = target_root
        .join(remote_server::setup::DEV_MUSL_TARGET)
        .join(remote_server::setup::DEV_REMOTE_PROFILE)
        .join(bin_name);
    if !binary.is_file() {
        return Err(anyhow!(
            "Cross-compilation finished but no artifact was found at {} (if CARGO_TARGET_DIR is set, verify the path)",
            binary.display()
        ));
    }
    Ok(binary)
}

/// 开发模式安装:交叉编译本地 `warp` 并上传到远端 remote-server 路径。
///
/// 上传目标与 `remote_server_binary()` 完全一致,确保随后的
/// `check_binary()` / proxy 启动能找到它。
async fn dev_install_local_binary(socket_path: &Path) -> Result<()> {
    // 前置条件检查:缺任意一项都返回错误,由调用方回退到下载安装。
    if !musl_target_installed().await {
        return Err(anyhow!(
            "The rust target {} is not installed; run `rustup target add {}`",
            remote_server::setup::DEV_MUSL_TARGET,
            remote_server::setup::DEV_MUSL_TARGET,
        ));
    }
    // 选择交叉编译后端:优先 `cargo zigbuild`(zig 自带完整 C/C++ musl 工具链,
    // 能编译 freetype-sys 等 C++ 依赖),否则回退到 musl-gcc。两者皆无则报错。
    let backend = select_dev_build_backend().ok_or_else(|| {
        anyhow!(
            "No usable musl cross-compilation backend was found. Install cargo-zigbuild + zig \
             (`cargo install cargo-zigbuild`, plus `zig` from your package manager), \
             or install a complete musl C/C++ cross toolchain ({})",
            DEV_MUSL_LINKER_CANDIDATES.join(" / ")
        )
    })?;

    let local_binary = cross_compile_remote_server(&backend).await?;

    // 上传到 `remote_server_binary()` 解析出的精确路径,先建好父目录。
    let remote_binary = ::remote_server::setup::remote_server_binary();
    let remote_dir = ::remote_server::setup::remote_server_dir();
    let mkdir_output = remote_server::ssh::run_ssh_command(
        socket_path,
        &format!("mkdir -p {remote_dir}"),
        ::remote_server::setup::CHECK_TIMEOUT,
    )
    .await?;
    if !mkdir_output.status.success() {
        let code = mkdir_output.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&mkdir_output.stderr);
        return Err(anyhow!(
            "Failed to create the remote remote-server directory (exit {code}): {stderr}"
        ));
    }

    log::info!(
        "dev remote-server: 上传本地交叉编译产物到 {remote_binary}(scp -C 压缩,数百 MB 可能需数分钟)"
    );
    // dev 产物有数百 MB,用 DEV_UPLOAD_TIMEOUT(远超 SCP_INSTALL_TIMEOUT),
    // 避免大文件上传被 120s 超时打断后回退到下载陈旧 release。
    remote_server::ssh::scp_upload(
        socket_path,
        &local_binary,
        &remote_binary,
        remote_server::setup::DEV_UPLOAD_TIMEOUT,
    )
    .await?;

    // 赋予可执行权限。
    let chmod_output = remote_server::ssh::run_ssh_command(
        socket_path,
        &format!("chmod 755 {remote_binary}"),
        ::remote_server::setup::CHECK_TIMEOUT,
    )
    .await?;
    if !chmod_output.status.success() {
        let code = chmod_output.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&chmod_output.stderr);
        return Err(anyhow!("Remote chmod failed (exit {code}): {stderr}"));
    }

    // 复用既有校验逻辑确认上传的二进制可运行。
    Ok(installation::verify_installed_binary(socket_path).await?)
}

impl RemoteTransport for SshTransport {
    fn detect_platform(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<RemotePlatform, Error>> + Send>> {
        let socket_path = self.socket_path.clone();
        Box::pin(async move { detect_remote_platform(&socket_path).await })
    }

    fn run_preinstall_check(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<PreinstallCheckResult, Error>> + Send>> {
        let socket_path = self.socket_path.clone();
        Box::pin(async move {
            match remote_server::ssh::run_ssh_script(
                &socket_path,
                ::remote_server::setup::PREINSTALL_CHECK_SCRIPT,
                ::remote_server::setup::CHECK_TIMEOUT,
            )
            .await
            {
                Ok(output) if output.status.success() => {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    Ok(PreinstallCheckResult::parse(&stdout))
                }
                Ok(output) => {
                    let exit_code = output.status.code().unwrap_or(-1);
                    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                    Err(Error::ScriptFailed { exit_code, stderr })
                }
                Err(e) => Err(e.into()),
            }
        })
    }

    fn check_binary(&self) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send>> {
        let socket_path = self.socket_path.clone();
        let server_choice = self.server_choice.clone();
        let official_server_candidate = self.official_server_candidate.clone();
        let legacy_zap_server = self.legacy_zap_server.clone();
        Box::pin(async move {
            let cmd = ::remote_server::setup::binary_check_command();
            let output = remote_server::ssh::run_ssh_command(
                &socket_path,
                &cmd,
                ::remote_server::setup::CHECK_TIMEOUT,
            )
            .await?;
            // `--version` exits 0 when the binary runs. The shell returns
            // 126 or 127 when the binary cannot run or is missing.
            match output.status.code() {
                Some(0) => {
                    // ZapNG's own server is there: it is the one used.
                    if let Ok(mut choice) = server_choice.lock() {
                        *choice = ChosenServer::Own;
                    }
                    if let Ok(mut candidate) = official_server_candidate.lock() {
                        *candidate = None;
                    }
                    legacy_zap_server.found.store(false, Ordering::Relaxed);
                    Ok(true)
                }
                Some(126) | Some(127) => {
                    // Whoever decides what to do about the missing server may settle on
                    // Warp's official one, if the host has it.
                    let found = find_official_server(&socket_path).await;
                    if let Ok(mut candidate) = official_server_candidate.lock() {
                        *candidate = found;
                    }
                    if let Ok(mut choice) = server_choice.lock() {
                        *choice = ChosenServer::Own;
                    }
                    // The original Zap's extension, if the host has it, is asked about
                    // before ZapNG's own is installed.
                    legacy_zap_server.found.store(
                        find_legacy_zap_server(&socket_path).await,
                        Ordering::Relaxed,
                    );
                    Ok(false)
                }
                Some(code) => {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    Err(Error::Other(anyhow::anyhow!(
                        "binary check exited with code {code}: {stderr}"
                    )))
                }
                None => Err(Error::Other(anyhow::anyhow!(
                    "binary check terminated by signal"
                ))),
            }
        })
    }

    fn check_has_old_binary(&self) -> Pin<Box<dyn Future<Output = anyhow::Result<bool>> + Send>> {
        let socket_path = self.socket_path.clone();
        Box::pin(async move {
            // Treat what an earlier install left in `~/.zap-ng/remote-server`
            // as evidence of a prior install, so that any mismatch with the
            // client's expected binary path is auto-updated rather than
            // surfaced as a first-time install prompt. The directory alone is
            // not enough: a failed first install leaves it behind.
            let cmd = remote_server::setup::previous_install_check_command();
            let output = remote_server::ssh::run_ssh_command(
                &socket_path,
                &cmd,
                ::remote_server::setup::CHECK_TIMEOUT,
            )
            .await?;
            // The check exits 0 when a prior install is found, 1 when not.
            // Anything else is treated as a check failure.
            match output.status.code() {
                Some(0) => Ok(true),
                Some(1) => Ok(false),
                Some(code) => {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    Err(anyhow::anyhow!(
                        "remote-server previous install check exited with code {code}: {stderr}"
                    ))
                }
                None => Err(anyhow::anyhow!(
                    "remote-server previous install check terminated by signal"
                )),
            }
        })
    }

    fn install_binary(&self) -> Pin<Box<dyn Future<Output = InstallOutcome> + Send>> {
        let socket_path = self.socket_path.clone();
        let server_choice = self.server_choice.clone();
        let legacy_zap_server = self.legacy_zap_server.clone();
        Box::pin(async move {
            // The user agreed to the removal of the original Zap's extension. Where it can't
            // be removed, ZapNG's is not installed beside it.
            if legacy_zap_server.remove_on_install.load(Ordering::Relaxed) {
                if let Err(error) = uninstall_legacy_zap_server(&socket_path).await {
                    log::warn!("The original Zap's SSH extension could not be removed: {error}");
                    return InstallOutcome {
                        source: None,
                        result: Err(error),
                    };
                }
                legacy_zap_server.found.store(false, Ordering::Relaxed);
                legacy_zap_server
                    .remove_on_install
                    .store(false, Ordering::Relaxed);
            }
            let mut outcome = installation::install_binary(&socket_path).await;
            // This build's own server could not be installed (its version was never
            // published, or the download failed): a ZapNG server installed on the host
            // earlier serves the client, whatever its version, and otherwise Warp's official
            // one serves what the two protocols share.
            let chosen = if outcome.result.is_ok() {
                ChosenServer::Own
            } else if let Some(binary) = find_installed_server(&socket_path).await {
                log::info!(
                    "ZapNG's SSH extension of this version could not be installed; using the \
                     one installed at {binary}"
                );
                outcome.result = Ok(());
                ChosenServer::Installed(binary)
            } else if let Some(binary) = find_official_server(&socket_path).await {
                log::info!(
                    "ZapNG's SSH extension could not be installed; using Warp's official one \
                     at {binary}"
                );
                outcome.result = Ok(());
                ChosenServer::Official(binary)
            } else {
                ChosenServer::Own
            };
            if let Ok(mut choice) = server_choice.lock() {
                *choice = chosen;
            }
            outcome
        })
    }

    fn server_flavor(&self) -> remote_server::setup::ServerFlavor {
        match self.chosen_server() {
            ChosenServer::Official(_) => remote_server::setup::ServerFlavor::Warp,
            ChosenServer::Own | ChosenServer::Installed(_) => {
                remote_server::setup::ServerFlavor::ZapNg
            }
        }
    }

    fn connect(
        &self,
        executor: Arc<executor::Background>,
    ) -> Pin<Box<dyn Future<Output = Result<Connection>> + Send>> {
        let socket_path = self.socket_path.clone();
        let warp_owns_control_master = self.warp_owns_control_master;
        let remote_proxy_command = self.remote_proxy_command();
        let relay_started = self.relay.as_ref().map(|relay| relay.started.clone());
        Box::pin(async move {
            // ZapNG: the socket of an `ssh` typed inside an SSH session lies on that
            // session's host, whose SSH extension starts the proxy from there.
            if let Some(route) = ::remote_server::nested::route_for(&socket_path) {
                let mut connection = route.connect(&remote_proxy_command, &executor).await?;
                if let Some(relay_started) = relay_started {
                    let _ = relay_started.try_send(());
                }
                connection.control_path = if warp_owns_control_master {
                    ControlPath::WarpManaged(socket_path)
                } else {
                    ControlPath::UserOwned(socket_path)
                };
                return Ok(connection);
            }

            let mut args = ssh_args(&socket_path);
            args.push(remote_proxy_command);

            // `kill_on_drop(true)` pairs with ownership of the `Child` being
            // returned in the [`Connection`] below: the
            // [`RemoteServerManager`] holds the `Child` on its per-session
            // state, and dropping that state (on explicit teardown or
            // spontaneous disconnect) sends SIGKILL to this ssh process.
            let mut child = command::r#async::Command::new("ssh")
                .args(&args)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn()?;

            let stdin = child
                .stdin
                .take()
                .ok_or_else(|| anyhow::anyhow!("Failed to capture child stdin"))?;
            let stdout = child
                .stdout
                .take()
                .ok_or_else(|| anyhow::anyhow!("Failed to capture child stdout"))?;
            let stderr = child
                .stderr
                .take()
                .ok_or_else(|| anyhow::anyhow!("Failed to capture child stderr"))?;

            // The relay now waits for the other user's proxy.
            if let Some(relay_started) = relay_started {
                let _ = relay_started.try_send(());
            }

            let (client, event_rx, failure_rx, host_response_rx) =
                RemoteServerClient::from_child_streams(stdin, stdout, stderr, &executor);
            Ok(Connection {
                client,
                event_rx,
                failure_rx,
                host_response_rx,
                child: child.into(),
                // Tag the socket with master ownership. Teardown only runs
                // `ssh -O exit` against Warp-managed masters; a user-owned
                // (external) master must be left running when the Warp
                // session exits.
                control_path: if warp_owns_control_master {
                    ControlPath::WarpManaged(socket_path)
                } else {
                    ControlPath::UserOwned(socket_path)
                },
            })
        })
    }

    fn remove_remote_server_binary(
        &self,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send>> {
        let socket_path = self.socket_path.clone();
        // Warp's official server is Warp's to install and remove, and a server of another
        // version is kept for the builds that installed it.
        let is_own_server = self.chosen_server() == ChosenServer::Own;
        Box::pin(async move {
            if !is_own_server {
                return Ok(());
            }
            let cmd = ::remote_server::setup::remote_server_removal_command();
            log::info!("Removing stale remote server binary: {cmd}");
            let output = remote_server::ssh::run_ssh_command(
                &socket_path,
                &cmd,
                ::remote_server::setup::CHECK_TIMEOUT,
            )
            .await?;
            if output.status.success() {
                Ok(())
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                Err(anyhow::anyhow!("Failed to remove binary: {stderr}"))
            }
        })
    }

    /// SSH exit code 255 indicates a connection-level error (broken pipe,
    /// connection reset, host unreachable) — the ControlMaster's TCP
    /// connection is dead. A signal kill also suggests the transport was
    /// torn down. In either case, reconnecting through the same
    /// ControlMaster is futile.
    fn is_reconnectable(&self, exit_status: Option<&RemoteServerExitStatus>) -> bool {
        match exit_status {
            Some(s) => s.code != Some(255) && !s.signal_killed,
            // No exit status available — optimistically allow reconnect.
            None => true,
        }
    }
}

#[cfg(test)]
#[path = "ssh_transport_tests.rs"]
mod tests;
