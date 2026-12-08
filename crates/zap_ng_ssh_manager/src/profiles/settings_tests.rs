// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn built_in_defaults_are_those_of_an_ssh_profile() {
    let defaults = ResolvedSettings::default();
    assert_eq!(defaults.port, 22);
    assert_eq!(defaults.user, "root");
    assert_eq!(defaults.auth, AuthMethod::Auto);
    assert!(defaults.disable_dynamic_title);
    assert!(defaults.clear_service_messages_on_connect);
    assert!(defaults.reuse_session);
    assert_eq!(defaults.keepalive_interval, 5000);
    assert_eq!(defaults.keepalive_count_max, 10);
    assert_eq!(defaults.term, "xterm-256color");
}

#[test]
fn a_layer_overrides_only_what_it_sets() {
    let layer = ProfileSettings {
        port: Some(2222),
        ..Default::default()
    };
    let resolved = layer.over(&ResolvedSettings::default());
    assert_eq!(resolved.port, 2222);
    assert_eq!(resolved.user, "root");
}

#[test]
fn a_list_replaces_the_inherited_one() {
    let base = ProfileSettings {
        private_keys: Some(vec!["a".into(), "b".into()]),
        ..Default::default()
    }
    .over(&ResolvedSettings::default());
    let layer = ProfileSettings {
        private_keys: Some(vec!["c".into()]),
        ..Default::default()
    };
    assert_eq!(layer.over(&base).private_keys, vec!["c".to_string()]);
}

#[test]
fn stripping_drops_what_equals_the_inherited_value() {
    let mut layer = ProfileSettings {
        port: Some(22),
        user: Some("deploy".into()),
        ..Default::default()
    };
    layer.strip_inherited(&ResolvedSettings::default());
    assert_eq!(layer.port, None);
    assert_eq!(layer.user.as_deref(), Some("deploy"));
}

#[test]
fn a_stripped_profile_follows_a_later_change_of_the_defaults() {
    let mut profile = ProfileSettings::from_resolved(&ResolvedSettings::default());
    profile.strip_inherited(&ResolvedSettings::default());
    assert!(profile.is_empty());
    let new_defaults = ProfileSettings {
        port: Some(2200),
        ..Default::default()
    }
    .over(&ResolvedSettings::default());
    assert_eq!(profile.over(&new_defaults).port, 2200);
}

#[test]
fn the_connection_mode_follows_the_filled_settings_in_order() {
    let mut settings = ResolvedSettings::default();
    assert_eq!(settings.connection_mode(), ConnectionMode::Direct);
    settings.http_proxy_host = "proxy".into();
    assert_eq!(settings.connection_mode(), ConnectionMode::HttpProxy);
    settings.socks_proxy_host = "socks".into();
    assert_eq!(settings.connection_mode(), ConnectionMode::SocksProxy);
    settings.jump_host = "id".into();
    assert_eq!(settings.connection_mode(), ConnectionMode::JumpHost);
    settings.proxy_command = "nc %h %p".into();
    assert_eq!(settings.connection_mode(), ConnectionMode::ProxyCommand);
}

#[test]
fn keeping_one_mode_empties_the_others() {
    let mut layer = ProfileSettings {
        proxy_command: Some("nc %h %p".into()),
        jump_host: Some("id".into()),
        socks_proxy_host: Some("socks".into()),
        ..Default::default()
    };
    layer.keep_only_mode(ConnectionMode::JumpHost);
    let resolved = layer.over(&ResolvedSettings::default());
    assert_eq!(resolved.connection_mode(), ConnectionMode::JumpHost);
    assert!(resolved.proxy_command.is_empty());
    assert!(resolved.socks_proxy_host.is_empty());
}

#[test]
fn proxy_ports_have_their_defaults() {
    let mut settings = ResolvedSettings::default();
    assert_eq!(settings.socks_port(), 1080);
    assert_eq!(settings.http_port(), 8080);
    settings.socks_proxy_port = 9050;
    assert_eq!(settings.socks_port(), 9050);
}

#[test]
fn a_blank_terminal_type_falls_back() {
    let settings = ResolvedSettings {
        term: "  ".into(),
        ..Default::default()
    };
    assert_eq!(settings.term_or_default(), "xterm-256color");
}

#[test]
fn a_forward_reads_as_its_two_ends() {
    assert_eq!(
        ForwardedPort::default().to_string(),
        "(local) 127.0.0.1:8000 \u{2192} (remote) 127.0.0.1:80"
    );
    let dynamic = ForwardedPort {
        kind: ForwardType::Dynamic,
        port: 1080,
        ..Default::default()
    };
    assert_eq!(dynamic.to_string(), "(dynamic) 127.0.0.1:1080");
}

#[test]
fn backspace_modes_send_their_bytes() {
    assert_eq!(BackspaceMode::Backspace.bytes(), b"\x7f");
    assert_eq!(BackspaceMode::CtrlH.bytes(), b"\x08");
    assert_eq!(BackspaceMode::Delete.bytes(), b"\x1b[3~");
}
