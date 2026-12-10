// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::document::{Profile, ProfileGroup, SharedCredential};
use crate::profiles::settings::{AuthMethod, ForwardedPort, LoginScript};

fn sample() -> ProfilesDocument {
    let mut document = ProfilesDocument::default();
    document.options.show_recent_profiles = 5;
    document.options.hidden = vec!["x".into()];
    document.defaults.keepalive_interval = Some(30_000);
    let mut group = ProfileGroup {
        id: "g".into(),
        name: "prod".into(),
        color: "#d9534f".into(),
        ..Default::default()
    };
    group.defaults.user = Some("deploy".into());
    document.groups.push(group);
    document.credentials.push(SharedCredential {
        id: "c".into(),
        label: "ops".into(),
        username: "ops".into(),
        ..Default::default()
    });
    let mut profile = Profile {
        id: "p".into(),
        name: "web".into(),
        group: "g".into(),
        icon: "server".into(),
        ..Default::default()
    };
    profile.settings.host = Some("web.example.com".into());
    profile.settings.auth = Some(AuthMethod::PublicKey);
    profile.settings.private_keys = Some(vec!["/keys/id".into()]);
    profile.settings.forwarded_ports = Some(vec![ForwardedPort::default()]);
    profile.settings.scripts = Some(vec![LoginScript {
        expect: "$ ".into(),
        send: "uptime".into(),
        optional: true,
        ..Default::default()
    }]);
    document.profiles.push(profile);
    document
}

#[test]
fn a_file_that_does_not_exist_reads_as_empty() {
    let directory = tempfile::tempdir().unwrap();
    let document = load_profiles(&directory.path().join(PROFILES_FILE_NAME)).unwrap();
    assert_eq!(document, ProfilesDocument::default());
    assert_eq!(
        load_state(&directory.path().join(STATE_FILE_NAME)).unwrap(),
        ManagerState::default()
    );
}

#[test]
fn the_document_reads_back_as_it_was_written() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("nested").join(PROFILES_FILE_NAME);
    let document = sample();
    save_profiles(&path, &document).unwrap();
    assert_eq!(load_profiles(&path).unwrap(), document);
}

#[test]
fn only_what_a_profile_overrides_is_written() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(PROFILES_FILE_NAME);
    save_profiles(&path, &sample()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("host = \"web.example.com\""), "{text}");
    assert!(text.contains("auth = \"public-key\""), "{text}");
    assert!(!text.contains("port = 22"), "{text}");
    assert!(!text.contains("term ="), "{text}");
}

#[test]
fn a_hand_written_file_with_few_keys_is_read() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(PROFILES_FILE_NAME);
    std::fs::write(
        &path,
        "[[profiles]]\nid = \"a\"\nname = \"box\"\nhost = \"box.lan\"\nport = 2222\n",
    )
    .unwrap();
    let document = load_profiles(&path).unwrap();
    assert_eq!(document.options.show_recent_profiles, 3);
    let resolved = document.resolve(&document.profiles[0]);
    assert_eq!(
        (resolved.settings.host.as_str(), resolved.settings.port),
        ("box.lan", 2222)
    );
}

#[test]
fn a_broken_file_is_an_error_and_is_left_alone() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(PROFILES_FILE_NAME);
    std::fs::write(&path, "[[profiles]\n").unwrap();
    assert!(matches!(
        load_profiles(&path),
        Err(StoreError::Parse { .. })
    ));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[[profiles]\n");
}

#[test]
fn the_state_reads_back_as_it_was_written() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(STATE_FILE_NAME);
    let mut state = ManagerState::default();
    state.note_launch(&sample().profiles[0], 3);
    state.set_collapsed("g", true);
    save_state(&path, &state).unwrap();
    assert_eq!(load_state(&path).unwrap(), state);
}
