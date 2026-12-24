// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What every connection to a profile is started with, whether it carries a terminal session
//! or a file transfer, so that both name the same user and share the same connection.

use zap_ng_ssh_manager::profiles::{
    CommandOptions, LoginUser, ProfilesDocument, ResolvedProfile, control_path, login_user,
    own_control_path,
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
                &warp_terminal::local_tty::shell::ssh_socket_dir(),
                profile,
                user,
            )
        }),
        verify_host_keys: document.options.verify_host_keys,
        agent_path: document.options.agent_path.clone(),
        proxy_helper: std::env::current_exe()
            .ok()
            .map(|program| program.to_string_lossy().to_string()),
        // A test's host keys stay out of the user's own file: ssh finds that one without
        // `HOME`.
        #[cfg(feature = "integration_tests")]
        known_hosts_file: crate::integration_testing::ssh_profiles::test_known_hosts_file(),
        ..Default::default()
    }
}

/// The options a terminal session of `profile` starts its ssh with, and the socket at which
/// that connection takes commands while it runs (forwarding a port, being asked whether it
/// is there). Where the profile's connections share a socket it is that one, the same a
/// file transfer goes over; a profile that shares none gets a socket of this connection
/// alone, named after `nonce`. So does one that leaves its command to ssh's own configuration:
/// the command names no socket, and the toolbar's own connection for this tab listens there.
pub fn session_command_options(
    document: &ProfilesDocument,
    profile: &ResolvedProfile,
    user: Option<&str>,
    nonce: &str,
) -> (CommandOptions, String) {
    let mut options = command_options(document, profile, user);
    let socket = match &options.control_path {
        Some(shared) if profile.openssh_alias.is_none() => shared.clone(),
        _ => {
            let own = own_control_path(&warp_terminal::local_tty::shell::ssh_socket_dir(), nonce);
            options.own_control_path = Some(own.clone());
            own
        }
    };
    (options, socket)
}

#[cfg(test)]
#[path = "connection_tests.rs"]
mod tests;
