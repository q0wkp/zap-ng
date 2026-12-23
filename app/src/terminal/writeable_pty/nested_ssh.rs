// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What the shell of an SSH session is told so that an `ssh` typed in it gets the SSH
//! extension as well: the shell integration's `ssh` wrapper, which a local shell has from
//! its environment, is turned on in a shell on a host by variables set right before the
//! integration's script is written to it.
//!
//! This happens only for a shell served by an SSH extension that has tunnels (see
//! `remote_server::nested`); in any other shell `ssh` stays plain SSH.

use remote_server::manager::RemoteServerManager;
use settings::Setting;
use warp_core::SessionId;
use warp_terminal::shell::ShellType;
use warpui::{AppContext, SingletonEntity};
use zap_ng_ssh_manager::profiles::TypedSshTimeouts;

use crate::settings::SshSettings;
use crate::terminal::model::session::{IsSSHWrapperSession, SessionInfo, Sessions};
use crate::terminal::warpify::settings::WarpifySettings;

/// The settings the wrapper reads, as a local shell gets them in its environment.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct WrapperSettings {
    /// Regular expressions of hosts that get plain SSH.
    pub hosts_denylist: Vec<String>,
    pub reuse_control_master: bool,
    pub keepalive: bool,
    pub timeouts: Vec<(&'static str, String)>,
}

/// `text` as one word of bash or zsh, in ANSI-C quotes, so that it holds no line break.
fn ansi_c_quoted(text: &str) -> String {
    let mut quoted = String::from("$'");
    for character in text.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '\'' => quoted.push_str("\\'"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            control if control.is_control() => {}
            other => quoted.push(other),
        }
    }
    quoted.push('\'');
    quoted
}

/// The line written to a bash or zsh on a host before the integration's script. It starts
/// with a space, as the script's own lines do, to stay out of the shell's history, and
/// sets shell variables only, which no program started from the shell inherits.
pub(super) fn preamble(settings: &WrapperSettings) -> String {
    let flag = |on: bool| if on { "1" } else { "0" };
    let mut line = String::from(" ZAP_NG_NESTED_SSH=1 WARP_USE_SSH_WRAPPER=1");
    // The ControlMaster sockets go where a local shell's go, in the user's own directory.
    line.push_str(" SSH_SOCKET_DIR=\"$HOME/.ssh\"");
    line.push_str(&format!(
        " WARP_SSH_REUSE_CONTROL_MASTER={} WARP_SSH_KEEPALIVE={}",
        flag(settings.reuse_control_master),
        flag(settings.keepalive)
    ));
    for (name, value) in &settings.timeouts {
        if value.chars().all(|character| character.is_ascii_digit()) && !value.is_empty() {
            line.push_str(&format!(" {name}={value}"));
        }
    }
    line.push_str(&format!(
        " WARP_SSH_HOSTS_DENYLIST={}",
        ansi_c_quoted(&settings.hosts_denylist.join("\n"))
    ));
    line.push('\n');
    line
}

/// The session whose connection to an SSH extension serves the shell `info` describes,
/// which is about to get the integration's script: the SSH session itself, or for a
/// subshell the session of the same user around it.
fn serving_session(info: &SessionInfo, sessions: &Sessions) -> Option<SessionId> {
    match info.is_ssh_wrapper_session {
        IsSSHWrapperSession::Yes { .. } => Some(info.session_id),
        IsSSHWrapperSession::No => sessions.session_of_same_user_around(info),
    }
}

/// The preamble for the shell `info` describes, when an `ssh` typed in it can get the SSH
/// extension through the one that serves this shell.
pub(super) fn preamble_for_session(
    info: &SessionInfo,
    sessions: &Sessions,
    ctx: &AppContext,
) -> Option<String> {
    if !matches!(info.shell.shell_type(), ShellType::Bash | ShellType::Zsh) {
        return None;
    }
    // First what rules out every local shell, before any setting is read.
    let serving = serving_session(info, sessions)?;
    if !RemoteServerManager::as_ref(ctx)
        .client_for_session(serving)?
        .supports_tunnels()
    {
        return None;
    }
    let warpify = WarpifySettings::as_ref(ctx);
    if !*warpify.enable_ssh_warpification.value() {
        return None;
    }
    let ssh = SshSettings::as_ref(ctx);
    let timeouts = TypedSshTimeouts::of(
        &crate::ssh_profiles::SshProfiles::as_ref(ctx)
            .document()
            .inherited("", false, true),
    );
    Some(preamble(&WrapperSettings {
        hosts_denylist: warpify.ssh_hosts_denylist.to_vec(),
        reuse_control_master: *ssh.reuse_existing_control_master.value(),
        keepalive: *ssh.default_keepalive.value(),
        timeouts: timeouts.env().into_iter().collect(),
    }))
}

#[cfg(test)]
#[path = "nested_ssh_tests.rs"]
mod tests;
