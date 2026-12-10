// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::document::ProfilesDocument;

fn parts(query: &str) -> (Option<String>, String, Option<u16>) {
    let profile = parse_quick_connect(query).expect("parses");
    (
        profile.settings.user,
        profile.settings.host.expect("a host"),
        profile.settings.port,
    )
}

#[test]
fn a_bare_host_leaves_user_and_port_to_the_defaults() {
    assert_eq!(parts("example.com"), (None, "example.com".into(), None));
    let document = ProfilesDocument::default();
    let resolved = document.resolve(&parse_quick_connect("example.com").unwrap());
    assert_eq!(resolved.settings.user, "root");
    assert_eq!(resolved.settings.port, 22);
}

#[test]
fn user_host_and_port_are_read() {
    assert_eq!(
        parts("deploy@example.com:2222"),
        (Some("deploy".into()), "example.com".into(), Some(2222))
    );
}

#[test]
fn the_last_at_sign_ends_the_user() {
    assert_eq!(
        parts("me@corp@example.com"),
        (Some("me@corp".into()), "example.com".into(), None)
    );
}

#[test]
fn ipv6_takes_a_port_only_in_brackets() {
    assert_eq!(parts("[::1]:2222"), (None, "::1".into(), Some(2222)));
    assert_eq!(parts("[::1]"), (None, "::1".into(), None));
    assert_eq!(
        parts("root@fe80::1"),
        (Some("root".into()), "fe80::1".into(), None)
    );
}

#[test]
fn what_has_no_host_or_a_bad_port_is_refused() {
    assert!(parse_quick_connect("").is_none());
    assert!(parse_quick_connect("user@").is_none());
    assert!(parse_quick_connect("host:ssh").is_none());
    assert!(parse_quick_connect("host:70000").is_none());
    assert!(parse_quick_connect("two words").is_none());
}

#[test]
fn the_profile_is_named_after_the_text_and_has_no_id() {
    let profile = parse_quick_connect(" me@host:22 ").unwrap();
    assert_eq!(profile.name, "me@host:22");
    assert!(profile.id.is_empty());
}

#[test]
fn the_address_of_a_profile_reads_back_as_the_same_host() {
    let document = ProfilesDocument::default();
    for query in [
        "example.com",
        "deploy@example.com:2222",
        "[::1]:2222",
        "me@fe80::1",
    ] {
        let resolved = document.resolve(&parse_quick_connect(query).unwrap());
        let again =
            document.resolve(&parse_quick_connect(&quick_connect_string(&resolved)).unwrap());
        assert_eq!(again.settings, resolved.settings, "{query}");
    }
}

#[test]
fn root_and_port_22_are_left_out_of_the_address() {
    let document = ProfilesDocument::default();
    let resolved = document.resolve(&parse_quick_connect("root@example.com:22").unwrap());
    assert_eq!(quick_connect_string(&resolved), "example.com");
}
