// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use zap_ng_ssh_manager::profiles::Profile;

use super::*;

fn profile(change: impl FnOnce(&mut Profile)) -> Profile {
    let mut profile = Profile {
        id: "p1".into(),
        name: "web".into(),
        ..Default::default()
    };
    profile.settings.host = Some("web.lan".into());
    profile.settings.user = Some("deploy".into());
    change(&mut profile);
    profile
}

#[test]
fn the_user_asked_for_stands_before_the_profiles() {
    let document = ProfilesDocument::default();
    let named = document.resolve(&profile(|_| {}));
    assert_eq!(login_as(&named, None).as_deref(), Some("deploy"));
    assert_eq!(login_as(&named, Some("root")).as_deref(), Some("root"));

    // A profile that names nobody leaves the user to ssh until one is given.
    let unnamed = document.resolve(&profile(|p| p.settings.user = Some(String::new())));
    assert_eq!(login_as(&unnamed, None), None);
    assert_eq!(login_as(&unnamed, Some("me")).as_deref(), Some("me"));
}

#[test]
fn a_profile_that_reuses_its_session_shares_one_socket_per_user() {
    let mut document = ProfilesDocument::default();
    document.options.verify_host_keys = false;
    document.options.agent_path = "/run/agent.sock".into();
    let shared = document.resolve(&profile(|_| {}));

    let options = command_options(&document, &shared, Some("deploy"));
    assert!(!options.verify_host_keys);
    assert_eq!(options.agent_path, "/run/agent.sock");
    let socket = options.control_path.expect("a shared socket");
    // A terminal session and a file transfer of the same profile and user meet at it.
    assert_eq!(
        command_options(&document, &shared, Some("deploy")).control_path,
        Some(socket.clone())
    );
    assert_ne!(
        command_options(&document, &shared, Some("root")).control_path,
        Some(socket)
    );

    let alone = document.resolve(&profile(|p| p.settings.reuse_session = Some(false)));
    assert_eq!(
        command_options(&document, &alone, Some("deploy")).control_path,
        None
    );
}

#[test]
fn a_terminal_session_always_has_a_socket() {
    let document = ProfilesDocument::default();
    // Where the profile shares its connection, the session is at the socket a file
    // transfer goes over.
    let shared = document.resolve(&profile(|_| {}));
    let (options, socket) = session_command_options(&document, &shared, Some("deploy"), "one");
    assert_eq!(
        Some(socket),
        command_options(&document, &shared, Some("deploy")).control_path
    );
    assert_eq!(options.own_control_path, None);

    // Where it shares none, each session has its own.
    let alone = document.resolve(&profile(|p| p.settings.reuse_session = Some(false)));
    let (options, first) = session_command_options(&document, &alone, Some("deploy"), "one");
    assert_eq!(options.control_path, None);
    assert_eq!(options.own_control_path, Some(first.clone()));
    let (_, second) = session_command_options(&document, &alone, Some("deploy"), "two");
    assert_ne!(first, second);
}

#[test]
fn each_session_left_to_sshs_configuration_has_a_socket_of_its_own() {
    // The command names none, so that two tabs share nothing the toolbar's connection of one
    // could end under the other.
    let document = ProfilesDocument::default();
    let host = document.resolve(&profile(|p| p.openssh_alias = Some("web".into())));
    assert!(host.settings.reuse_session);
    let (_, first) = session_command_options(&document, &host, None, "one");
    let (_, second) = session_command_options(&document, &host, None, "two");
    assert_ne!(first, second);
}
