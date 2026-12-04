// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Which profile a terminal's SSH session was launched from. The terminal keeps it, so that
//! what is done later in that session knows the profile: a pane split from it connects to
//! the same profile, `su` there is offered the profile's root password, and the session is
//! opened again when the window is restored.

use serde::{Deserialize, Serialize};
use warpui::{View, ViewContext, ViewHandle};
use zap_ng_ssh_manager::KeychainSecretStore;
use zap_ng_ssh_manager::profiles::{Profile, root_password, root_password_slot};

use super::SshProfiles;
use super::startup_command_injector::spawn_startup_command_injector;
use super::su_password_injector::{should_spawn_su_password_injector, spawn_su_password_injector};
use crate::terminal::TerminalView;

/// The profile an SSH session was launched from, and how.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SshProfileLaunch {
    /// The id of the stored or built-in profile; empty for an address typed into quick
    /// connect.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub profile_id: String,
    /// The login the user gave, when the profile asks for one on every connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_user: Option<String>,
    /// The `ssh` line typed into the terminal's local shell, by which the session is told
    /// from one the user started in the same terminal later. It is not stored: a restored
    /// pane types a line of its own.
    #[serde(skip)]
    pub command: String,
    /// The whole profile of a quick connect, which is kept nowhere else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quick_connect: Option<Box<Profile>>,
}

impl SshProfileLaunch {
    /// The launch of `profile` by `command`. A profile with an id is remembered by it, so
    /// that the session follows later changes to the profile; one without is kept whole.
    pub fn new(profile: &Profile, asked_user: Option<String>, command: String) -> Self {
        Self {
            profile_id: profile.id.clone(),
            asked_user,
            command,
            quick_connect: profile.id.is_empty().then(|| Box::new(profile.clone())),
        }
    }

    /// The profile launched, as it is now: `None` once a stored profile was deleted.
    pub fn profile(&self, profiles: &SshProfiles) -> Option<Profile> {
        match &self.quick_connect {
            Some(profile) => Some(profile.as_ref().clone()),
            None => profiles.find(&self.profile_id).cloned(),
        }
    }

    /// Whether the SSH session started by `session_command` is the one launched.
    pub fn started(&self, session_command: &str) -> bool {
        let command = self.command.trim();
        !command.is_empty() && command == session_command.trim()
    }

    /// The launch as text for the saved window state; `None` if it cannot be written.
    pub fn to_stored(&self) -> Option<String> {
        toml::to_string(self)
            .inspect_err(|error| log::warn!("ssh profiles: could not store a launch: {error}"))
            .ok()
    }

    /// The launch read from the saved window state; `None` for text that is not one, or
    /// that names no profile.
    pub fn from_stored(text: &str) -> Option<Self> {
        let launch: Self = toml::from_str(text)
            .inspect_err(|error| log::warn!("ssh profiles: could not read a launch: {error}"))
            .ok()?;
        (!launch.profile_id.is_empty() || launch.quick_connect.is_some()).then_some(launch)
    }
}

/// The launch a pane split from a terminal inherits: the terminal's own, when the SSH
/// session it is in (started by `session_command`) is the one launched. In a session the
/// user started by hand, also in a terminal a profile was launched in before, there is
/// none.
pub fn launch_of_session<'a>(
    launch: Option<&'a SshProfileLaunch>,
    session_command: &str,
) -> Option<&'a SshProfileLaunch> {
    launch.filter(|launch| launch.started(session_command))
}

/// Connects `terminal_view`, a terminal whose local shell is starting, as `launch` says:
/// types `line` once the shell is ready and then `after_login` once the remote one is,
/// offers the profile's root password whenever `su` asks for one, and has the terminal
/// remember the launch. What listens to the terminal belongs to `ctx`'s view, the pane
/// group or the workspace the terminal is in.
pub fn start_session<O: View>(
    terminal_view: &ViewHandle<TerminalView>,
    mut launch: SshProfileLaunch,
    line: &str,
    after_login: Option<String>,
    ctx: &mut ViewContext<O>,
) {
    if let Some(after_login) = after_login {
        spawn_startup_command_injector(
            terminal_view.read(ctx, |view, ctx| view.inactive_pty_reads_rx(ctx)),
            terminal_view.downgrade(),
            after_login,
            ctx,
        );
    }

    if root_password_slot(&launch.profile_id).is_some() {
        // Listening starts now, before the keychain answers, so that nothing the session
        // prints is missed.
        let pty_reads = terminal_view.read(ctx, |view, ctx| view.inactive_pty_reads_rx(ctx));
        let terminal = terminal_view.downgrade();
        let profile_id = launch.profile_id.clone();
        ctx.spawn(
            async move {
                // The keychain is a blocking call.
                tokio::task::spawn_blocking(move || {
                    root_password(&KeychainSecretStore, &profile_id)
                })
                .await
                .inspect_err(|error| log::warn!("ssh profiles: reading the keychain: {error}"))
                .ok()
                .flatten()
            },
            move |_, password, ctx| {
                if should_spawn_su_password_injector(password.as_ref()) {
                    spawn_su_password_injector(pty_reads, terminal, password, ctx);
                }
            },
        );
    }

    launch.command = line.to_string();
    terminal_view.update(ctx, |view, ctx| {
        view.execute_command_or_set_pending(line, ctx);
        view.set_ssh_profile_launch(launch);
    });
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
