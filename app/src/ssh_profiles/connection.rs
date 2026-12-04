// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! What every connection to a profile is started with, whether it carries a terminal session
//! or a file transfer, so that both name the same user and share the same connection.

use zap_ng_ssh_manager::profiles::{
    CommandOptions, LoginUser, ProfilesDocument, ResolvedProfile, control_path, login_user,
};

/// Who a connection to `profile` logs in as: `asked_user` when the user was asked for one,
/// otherwise what the profile says. Either is read as the profile's setting is, `$NAME`
/// standing for an environment variable. `None` leaves the user to ssh.
pub fn login_as(profile: &ResolvedProfile, asked_user: Option<&str>) -> Option<String> {
    let named = asked_user.unwrap_or(&profile.settings.user);
    match login_user(named, |name| std::env::var(name).ok()) {
        LoginUser::Named(user) => Some(user),
        LoginUser::Ask => None,
    }
}

/// The options ssh is started with for `profile`, logging in as `user`. The connections of a
/// profile that reuses its session share one socket: ssh makes the first of them the shared
/// connection, and the others go over it.
pub fn command_options(
    document: &ProfilesDocument,
    profile: &ResolvedProfile,
    user: Option<&str>,
) -> CommandOptions {
    CommandOptions {
        control_path: profile.settings.reuse_session.then(|| {
            control_path(
                &crate::terminal::local_tty::shell::ssh_socket_dir(),
                profile,
                user,
            )
        }),
        verify_host_keys: document.options.verify_host_keys,
        agent_path: document.options.agent_path.clone(),
        proxy_helper: std::env::current_exe()
            .ok()
            .map(|program| program.to_string_lossy().to_string()),
        ..Default::default()
    }
}

#[cfg(test)]
#[path = "connection_tests.rs"]
mod tests;
