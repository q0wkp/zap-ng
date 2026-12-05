// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use zap_ng_ssh_manager::profiles::{ForwardHost, Profile, ProfileSettings};

use super::host_of_profile;

#[test]
fn a_stored_profile_is_kept_by_its_id() {
    let profile = Profile {
        id: "p1".into(),
        name: "web".into(),
        ..Default::default()
    };
    assert_eq!(
        host_of_profile(&profile),
        ForwardHost::Profile { id: "p1".into() }
    );
}

#[test]
fn a_typed_ssh_keeps_its_options_and_destination() {
    let profile = Profile {
        openssh_alias: Some("deploy@web-1".into()),
        ssh_options: vec!["-J".into(), "bastion".into()],
        ..Default::default()
    };
    assert_eq!(
        host_of_profile(&profile),
        ForwardHost::Command {
            options: vec!["-J".into(), "bastion".into()],
            destination: "deploy@web-1".into(),
        }
    );
}

#[test]
fn a_quick_connection_keeps_its_user_and_port() {
    let profile = Profile {
        settings: ProfileSettings {
            host: Some("db.example".into()),
            port: Some(2222),
            user: Some("admin".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        host_of_profile(&profile),
        ForwardHost::Command {
            options: ["-p", "2222", "-l", "admin"].map(str::to_string).to_vec(),
            destination: "db.example".into(),
        }
    );
}
