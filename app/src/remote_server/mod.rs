// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

// Re-export everything from the `remote_server` crate so existing
// `crate::remote_server::*` imports in `app` continue to work.

#[cfg(not(target_family = "wasm"))]
pub mod auth_context;
#[cfg(not(target_family = "wasm"))]
pub mod diff_state_proto;
#[cfg(not(target_family = "wasm"))]
pub mod diff_state_tracker;
pub mod git_status_proto;
#[cfg(not(target_family = "wasm"))]
#[cfg(not(target_family = "wasm"))]
mod ripgrep_search;
pub mod server_buffer_tracker;
#[cfg(not(target_family = "wasm"))]
pub mod server_model;
#[cfg(not(target_family = "wasm"))]
pub mod ssh_transport;
// ZapNG: the daemon's side of the tunnels to further hosts.
#[cfg(unix)]
mod tunnels;
#[cfg(unix)]
pub mod unix;

/// Run the `remote-server-proxy` subcommand. With `via`, it speaks through the socket of a
/// `remote-server-relay` in place of stdin and stdout.
#[cfg(unix)]
pub fn run_proxy(identity_key: String, via: Option<std::path::PathBuf>) -> anyhow::Result<()> {
    match via {
        Some(via) => unix::relay::run_proxy_via(&identity_key, &via),
        None => unix::proxy::run(&identity_key),
    }
}

#[cfg(not(unix))]
pub fn run_proxy(_identity_key: String, _via: Option<std::path::PathBuf>) -> anyhow::Result<()> {
    anyhow::bail!("remote-server-proxy is not supported on this platform")
}

/// Run the `remote-server-relay` subcommand.
#[cfg(unix)]
pub fn run_relay(
    socket: &std::path::Path,
    peer_user: &str,
    copy: Option<&str>,
) -> anyhow::Result<()> {
    unix::relay::run(socket, peer_user, copy)
}

#[cfg(not(unix))]
pub fn run_relay(
    _socket: &std::path::Path,
    _peer_user: &str,
    _copy: Option<&str>,
) -> anyhow::Result<()> {
    anyhow::bail!("remote-server-relay is not supported on this platform")
}

/// Gives the process the environment of the user it runs as. See
/// [`unix::relay::use_own_user_environment`].
#[cfg(unix)]
pub fn use_own_user_environment() {
    unix::relay::use_own_user_environment();
}

#[cfg(not(unix))]
pub fn use_own_user_environment() {}

/// Run the `remote-server-daemon` subcommand.
#[cfg(unix)]
pub fn run_daemon(identity_key: String) -> anyhow::Result<()> {
    unix::run_daemon(identity_key)
}

#[cfg(not(unix))]
pub fn run_daemon(_identity_key: String) -> anyhow::Result<()> {
    anyhow::bail!("remote-server-daemon is not supported on this platform")
}

// ZapNG Wave 6-1:`wire_auth_token_rotation` 函数物理删 — 原订阅 server API
// token rotation 事件并转发到 `RemoteServerManager::rotate_auth_token`。Wave 3-1
// 删 auth 子系统后该事件 0 emit 点,Wave 6-1 同步删事件 + 本订阅函数 + `lib.rs`
// 中的调用点。`RemoteServerManager::rotate_auth_token` 函数本体暂保留。

/// Forwards changes of the crash reporting preference to every connected
/// daemon, so that each follows the user's current choice.
#[cfg(not(target_family = "wasm"))]
pub fn wire_preference_forwarding(ctx: &mut warpui::AppContext) {
    use ::remote_server::manager::RemoteServerManager;
    use warpui::SingletonEntity;

    use crate::settings::{PrivacySettings, PrivacySettingsChangedEvent};

    let privacy_settings = PrivacySettings::handle(ctx);
    let manager = RemoteServerManager::handle(ctx);
    ctx.subscribe_to_model(&privacy_settings, move |_, event, ctx| {
        if let &PrivacySettingsChangedEvent::UpdateIsCrashReportingEnabled { new_value, .. } = event
        {
            for client in manager.as_ref(ctx).all_connected_clients() {
                client.update_preferences(new_value);
            }
        }
    });
}
