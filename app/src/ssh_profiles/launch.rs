// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Which profile a terminal's SSH session was launched from. The terminal keeps it, so that
//! what is done later in that session knows the profile: a pane split from it connects to
//! the same profile, `su` there is offered the profile's root password, and the session is
//! opened again when the window is restored.

use std::collections::HashMap;
use std::ffi::OsString;

use serde::{Deserialize, Serialize};
use warpui::{SingletonEntity, View, ViewContext, ViewHandle};
use zap_ng_ssh_manager::KeychainSecretStore;
use zap_ng_ssh_manager::profiles::askpass::TOKEN_ENV;
use zap_ng_ssh_manager::profiles::{CommandError, Profile, root_password, root_password_slot};

use super::session::{SshConnection, prepare_connection};
use super::su_password_injector::{should_spawn_su_password_injector, spawn_su_password_injector};
use super::{SshAskpass, SshProfiles, SshSessionToolbar, SshSessions};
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

/// What it takes to connect a new terminal to a profile.
pub struct SshLaunchPlan {
    /// What the terminal remembers of the launch.
    pub launch: SshProfileLaunch,
    /// The environment of the terminal's local shell, through which ssh finds the program
    /// that shows its questions.
    pub env_vars: HashMap<OsString, OsString>,
    /// The connection: the `ssh` line typed into the local shell, and what the session
    /// does while it runs.
    pub connection: SshConnection,
    /// The token under which the terminal's ssh puts its questions.
    pub askpass_token: Option<String>,
    /// The tab's title, where the profile fixes it.
    pub title: Option<String>,
}

/// Where the session of a profile being connected to opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SshLaunchPlacement {
    /// A new tab.
    #[default]
    NewTab,
    /// A pane split off the active tab's focused pane, whatever that pane shows; a new tab
    /// where the pane group splits nothing.
    SplitPane,
}

/// Plans a connection to `profile`, logging in as `asked_user` when the user was asked for
/// one, otherwise as the profile says. The questions of the ssh it starts are answered for
/// this launch from then on. Every way a profile's session starts in a new terminal goes
/// through here: a new tab, a new split pane, a pane split from a session, a pane restored
/// with its window.
pub fn plan_ssh_launch<V: View>(
    profile: &Profile,
    asked_user: Option<String>,
    ctx: &mut ViewContext<V>,
) -> Result<SshLaunchPlan, CommandError> {
    let (connection, launch) = prepare_connection(profile, asked_user.as_deref(), ctx)?;
    // ssh finds its askpass program through the shell's environment, so the command line
    // shown in the terminal is the ssh command alone.
    let askpass_env =
        SshAskpass::handle(ctx).update(ctx, |askpass, _| askpass.start_launch(launch));
    let askpass_token = askpass_env
        .iter()
        .find(|(name, _)| name == TOKEN_ENV)
        .map(|(_, token)| token.clone());
    let mut env_vars: HashMap<OsString, OsString> = askpass_env
        .into_iter()
        .map(|(name, value)| (OsString::from(name), OsString::from(value)))
        .collect();
    // The connection listens at a socket the command line names, shared between the
    // profile's sessions or its own: the shell's ssh wrapper is told to go along with it
    // in place of making a socket of its own.
    env_vars.insert("WARP_SSH_REUSE_CONTROL_MASTER".into(), "1".into());
    Ok(SshLaunchPlan {
        launch: SshProfileLaunch::new(profile, asked_user, connection.line.clone()),
        env_vars,
        title: connection.title.clone(),
        connection,
        askpass_token,
    })
}

/// Plans the connection of `launch` once more, for a pane split from its session or
/// restored with its window: `None` when the profile is gone or can no longer be connected
/// to.
pub fn plan_ssh_launch_again<V: View>(
    launch: &SshProfileLaunch,
    ctx: &mut ViewContext<V>,
) -> Option<SshLaunchPlan> {
    let Some(profile) = launch.profile(SshProfiles::as_ref(ctx)) else {
        log::info!("ssh profiles: the profile of a session is no longer there");
        return None;
    };
    plan_ssh_launch(&profile, launch.asked_user.clone(), ctx)
        // The error names the host.
        .inspect_err(|_| log::warn!("ssh profiles: a session could not be opened again"))
        .ok()
}

/// Connects `terminal_view`, a terminal whose local shell is starting, as `plan` says: has
/// the terminal remember the launch, gives it the session's toolbar, has the session
/// followed (its login scripts, its backspace key, what becomes of it when ssh ends),
/// offers the profile's root password whenever `su` asks for one, and types the `ssh` line
/// once the shell is ready. With `types_after_login` the session types what the profile
/// types after login once the remote shell is ready. What listens for `su` belongs to
/// `ctx`'s view, the pane group or the workspace the terminal is in.
pub fn start_session<O: View>(
    terminal_view: &ViewHandle<TerminalView>,
    plan: SshLaunchPlan,
    types_after_login: bool,
    ctx: &mut ViewContext<O>,
) {
    let SshLaunchPlan {
        launch,
        connection,
        askpass_token,
        ..
    } = plan;
    let line = connection.line.clone();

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

    // The session is followed from before its ssh starts.
    SshSessions::handle(ctx).update(ctx, |sessions, ctx| {
        sessions.track(
            terminal_view,
            connection,
            askpass_token,
            types_after_login,
            ctx,
        );
    });
    let terminal_id = terminal_view.id();
    terminal_view.update(ctx, |view, ctx| {
        let toolbar = ctx.add_typed_action_view(|ctx| SshSessionToolbar::new(terminal_id, ctx));
        view.set_ssh_session_toolbar(Some(toolbar), ctx);
        view.set_ssh_profile_launch(launch);
        view.execute_command_or_set_pending(&line, ctx);
    });
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
