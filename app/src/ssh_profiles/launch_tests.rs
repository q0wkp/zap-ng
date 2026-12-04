// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use zap_ng_ssh_manager::profiles::{parse_quick_connect, ProfilesDocument};

use super::*;

fn stored_profile() -> Profile {
    let mut profile = Profile {
        id: "web".into(),
        name: "Web".into(),
        ..Default::default()
    };
    profile.settings.host = Some("web.lan".into());
    profile
}

fn builtin_profile() -> Profile {
    let mut profile = Profile {
        id: "openssh:bastion".into(),
        name: "bastion".into(),
        is_builtin: true,
        openssh_alias: Some("bastion".into()),
        ..Default::default()
    };
    profile.settings.host = Some("bastion.lan".into());
    profile
}

fn quick_profile() -> Profile {
    let mut profile = Profile {
        name: "ops@db.lan:2222".into(),
        ..Default::default()
    };
    profile.settings.host = Some("db.lan".into());
    profile.settings.port = Some(2222);
    profile.settings.user = Some("ops".into());
    profile
}

fn profiles(directory: &tempfile::TempDir) -> SshProfiles {
    let mut document = ProfilesDocument::default();
    document.profiles.push(stored_profile());
    SshProfiles::for_test_with(directory.path(), document, vec![builtin_profile()])
}

#[test]
fn a_stored_profile_is_remembered_by_its_id() {
    let launch = SshProfileLaunch::new(&stored_profile(), None, "ssh web.lan".into());
    assert_eq!(launch.profile_id, "web");
    assert_eq!(launch.quick_connect, None);

    let directory = tempfile::tempdir().unwrap();
    assert_eq!(
        launch.profile(&profiles(&directory)),
        Some(stored_profile())
    );
}

#[test]
fn a_built_in_profile_is_found_again_with_its_alias() {
    let launch = SshProfileLaunch::new(&builtin_profile(), None, "ssh bastion".into());
    assert_eq!(launch.quick_connect, None);

    let directory = tempfile::tempdir().unwrap();
    let found = launch.profile(&profiles(&directory)).unwrap();
    assert_eq!(found.openssh_alias.as_deref(), Some("bastion"));
}

#[test]
fn a_quick_connect_is_kept_whole() {
    let launch = SshProfileLaunch::new(&quick_profile(), None, "ssh ops@db.lan".into());
    assert_eq!(launch.profile_id, "");

    // It is in no document.
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(launch.profile(&profiles(&directory)), Some(quick_profile()));
}

#[test]
fn a_deleted_profile_is_gone() {
    let launch = SshProfileLaunch::new(&stored_profile(), None, "ssh web.lan".into());
    let directory = tempfile::tempdir().unwrap();
    let empty = SshProfiles::for_test_with(directory.path(), ProfilesDocument::default(), vec![]);
    assert_eq!(launch.profile(&empty), None);
}

#[test]
fn the_session_is_recognised_by_the_line_typed() {
    let launch = SshProfileLaunch::new(&stored_profile(), None, "ssh -p 22 web.lan".into());
    assert!(launch.started("ssh -p 22 web.lan"));
    assert!(launch.started("  ssh -p 22 web.lan \n"));
    assert!(!launch.started("ssh other.lan"));
    assert!(!launch.started(""));

    // A launch that typed nothing yet starts no session.
    let pending = SshProfileLaunch::new(&stored_profile(), None, String::new());
    assert!(!pending.started(""));
}

#[test]
fn a_split_inherits_the_launch_of_the_session_it_is_in() {
    let launch = SshProfileLaunch::new(
        &stored_profile(),
        Some("deploy".into()),
        "ssh deploy@web.lan".into(),
    );

    // The pane is in the launched session: the split connects to the same profile, as the
    // same user.
    let inherited = launch_of_session(Some(&launch), "ssh deploy@web.lan").unwrap();
    assert_eq!(inherited.profile_id, "web");
    assert_eq!(inherited.asked_user.as_deref(), Some("deploy"));

    // The user left it and typed an ssh command of their own.
    assert_eq!(launch_of_session(Some(&launch), "ssh elsewhere.lan"), None);
    // No profile was launched here.
    assert_eq!(launch_of_session(None, "ssh deploy@web.lan"), None);
}

#[test]
fn a_stored_launch_reads_back() {
    let launch = SshProfileLaunch::new(
        &stored_profile(),
        Some("deploy".into()),
        "ssh deploy@web.lan".into(),
    );
    let read = SshProfileLaunch::from_stored(&launch.to_stored().unwrap()).unwrap();
    assert_eq!(read.profile_id, "web");
    assert_eq!(read.asked_user.as_deref(), Some("deploy"));
    assert_eq!(read.quick_connect, None);
    // The line belongs to the session that ended.
    assert_eq!(read.command, "");
}

#[test]
fn a_stored_quick_connect_reads_back_with_its_settings() {
    let profile = parse_quick_connect("ops@db.lan:2222").unwrap_or_else(quick_profile);
    let launch = SshProfileLaunch::new(&profile, None, "ssh ops@db.lan".into());
    let read = SshProfileLaunch::from_stored(&launch.to_stored().unwrap()).unwrap();
    let kept = read.quick_connect.as_deref().unwrap();
    assert_eq!(kept.settings.host, profile.settings.host);
    assert_eq!(kept.settings.port, profile.settings.port);
    assert_eq!(kept.settings.user, profile.settings.user);
    assert_eq!(kept.name, profile.name);
}

#[test]
fn text_that_names_no_profile_is_no_launch() {
    assert_eq!(SshProfileLaunch::from_stored(""), None);
    assert_eq!(SshProfileLaunch::from_stored("asked_user = \"x\""), None);
    assert_eq!(SshProfileLaunch::from_stored("not toml ["), None);
}
