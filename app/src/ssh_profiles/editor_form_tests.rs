// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn group(id: &str, name: &str, defaults: ProfileSettings) -> ProfileGroup {
    ProfileGroup {
        id: id.into(),
        name: name.into(),
        defaults,
        ..Default::default()
    }
}

fn stored(id: &str, name: &str, group: &str, settings: ProfileSettings) -> Profile {
    Profile {
        id: id.into(),
        name: name.into(),
        group: group.into(),
        settings,
        ..Default::default()
    }
}

/// Global defaults with port 2200, a group "lab" whose profiles log in as `ops`, and a
/// profile "web" in it that sets only its host.
fn document() -> ProfilesDocument {
    let mut document = ProfilesDocument {
        defaults: ProfileSettings {
            port: Some(2200),
            ..Default::default()
        },
        ..Default::default()
    };
    document.groups.push(group(
        "lab",
        "Lab",
        ProfileSettings {
            user: Some("ops".into()),
            ..Default::default()
        },
    ));
    document.groups.push(group(
        "home",
        "Home",
        ProfileSettings {
            user: Some("me".into()),
            x11: Some(true),
            ..Default::default()
        },
    ));
    document.profiles.push(stored(
        "web",
        "web",
        "lab",
        ProfileSettings {
            host: Some("web.lan".into()),
            ..Default::default()
        },
    ));
    document
}

fn web_form(document: &ProfilesDocument) -> EditorForm {
    EditorForm::for_profile(document, document.profile("web").unwrap())
}

/// Settings that differ from the built-in defaults in every field.
fn nothing_default() -> ResolvedSettings {
    ResolvedSettings {
        color: "#010203".into(),
        disable_dynamic_title: false,
        behavior_on_session_end: SessionEndBehavior::Close,
        clear_service_messages_on_connect: false,
        terminal_color_scheme: "Dracula".into(),
        host: "h".into(),
        port: 1,
        user: "u".into(),
        auth: AuthMethod::Agent,
        private_keys: vec!["k".into()],
        keepalive_interval: 1,
        keepalive_count_max: 1,
        ready_timeout: 1,
        x11: true,
        skip_banner: true,
        jump_host: "j".into(),
        agent_forward: true,
        warn_on_close: WarnOnClose::No,
        kex: vec!["a".into()],
        host_key: vec!["b".into()],
        cipher: vec!["c".into()],
        hmac: vec!["d".into()],
        compression: vec!["e".into()],
        proxy_command: "p".into(),
        forwarded_ports: vec![ForwardedPort::default()],
        scripts: vec![LoginScript::default()],
        socks_proxy_host: "s".into(),
        socks_proxy_port: 1,
        http_proxy_host: "t".into(),
        http_proxy_port: 1,
        reuse_session: false,
        backspace: BackspaceMode::Delete,
        cwd: "/".into(),
        remember_cwd: true,
        term: "vt100".into(),
        zmx_session: "z".into(),
        notes: "n".into(),
        credential: "c".into(),
    }
}

#[test]
fn every_setting_has_a_key() {
    let other = nothing_default();
    let mut copy = ResolvedSettings::default();
    for key in SettingKey::ALL {
        key.copy(&other, &mut copy);
    }
    assert_eq!(copy, other);

    let full = ProfileSettings::from_resolved(&other);
    let empty = ProfileSettings::default();
    for key in SettingKey::ALL {
        assert!(key.is_set(&full), "{key:?}");
        assert!(!key.is_set(&empty), "{key:?}");
    }
}

#[test]
fn the_form_starts_from_the_resolved_values() {
    let document = document();
    let form = web_form(&document);
    assert_eq!(form.kind(), FormKind::Profile);
    assert!(!form.is_new());
    assert_eq!(form.id(), "web");
    assert_eq!(form.text(TextField::Name), "web");
    assert_eq!(form.text(TextField::Host), "web.lan");
    assert_eq!(form.text(TextField::Port), "2200");
    assert_eq!(form.text(TextField::User), "ops");
    assert_eq!(form.group(), "lab");
    assert!(form.overrides(SettingKey::Host));
    assert!(!form.overrides(SettingKey::Port));
    assert!(!form.overrides(SettingKey::User));
}

#[test]
fn saving_an_untouched_profile_writes_it_back_as_it_was() {
    let mut document = document();
    let before = document.clone();
    let form = web_form(&document);
    assert_eq!(form.save(&mut document).unwrap(), "web");
    assert_eq!(document, before);
}

#[test]
fn every_text_field_round_trips() {
    let document = document();
    let mut form = web_form(&document);
    for (index, field) in TextField::ALL.iter().enumerate() {
        let text = match field {
            TextField::Color | TextField::GroupColor => format!("#0000{index:02}"),
            TextField::Port
            | TextField::SocksProxyPort
            | TextField::HttpProxyPort
            | TextField::KeepaliveInterval
            | TextField::KeepaliveCountMax
            | TextField::ReadyTimeout
            | TextField::ForwardPort
            | TextField::ForwardTargetPort => (1000 + index).to_string(),
            _ => format!("text {index}"),
        };
        form.set_text(*field, &text);
        assert_eq!(form.text(*field), text, "{field:?}");
    }
    assert!(form.errors().is_empty());
    let values = form.values();
    assert_eq!(values.port, 1004);
    assert_eq!(values.socks_proxy_port, 1007);
    assert_eq!(values.http_proxy_port, 1009);
    assert_eq!(values.keepalive_interval, 1015);
    assert_eq!(values.keepalive_count_max, 1016);
    assert_eq!(values.ready_timeout, 1017);
    assert_eq!(values.host, "text 3");
    assert_eq!(values.proxy_command, "text 5");
    assert_eq!(values.socks_proxy_host, "text 6");
    assert_eq!(values.http_proxy_host, "text 8");
    assert_eq!(values.user, "text 10");
    assert_eq!(values.zmx_session, "text 11");
    assert_eq!(values.notes, "text 12");
    assert_eq!(values.cwd, "text 13");
    assert_eq!(values.term, "text 14");
}

#[test]
fn every_setting_is_saved_and_read_back() {
    let mut document = document();
    let mut form = web_form(&document);
    form.set_text(TextField::Name, "db");
    form.set_text(TextField::Color, "#ABCDEF");
    form.set_text(TextField::Host, "db.lan");
    form.set_text(TextField::Port, "2022");
    form.set_text(TextField::User, "postgres");
    form.set_text(TextField::ZmxSession, "main");
    form.set_text(TextField::Notes, "first line\nsecond line");
    form.set_text(TextField::Cwd, "/srv");
    form.set_text(TextField::Term, "vt100");
    form.set_text(TextField::KeepaliveInterval, "30000");
    form.set_text(TextField::KeepaliveCountMax, "4");
    form.set_text(TextField::ReadyTimeout, "9000");
    for flag in BoolField::ALL {
        form.toggle(*flag);
    }
    form.set_auth(AuthMethod::PublicKey);
    form.set_session_end(SessionEndBehavior::Reconnect);
    form.set_backspace(BackspaceMode::CtrlH);
    form.set_warn_on_close(WarnOnClose::Yes);
    form.set_credential("cred");
    form.set_color_scheme("Dracula");
    form.add_private_key("~/.ssh/id_ed25519");
    form.add_private_key("~/.ssh/id_ed25519");
    form.set_text(TextField::ForwardPort, "9000");
    form.set_text(TextField::ForwardDescription, "web");
    assert!(form.add_forward());
    form.add_script();
    form.set_script_expect(0, "login:");
    form.set_script_send(0, "me");
    form.toggle_script_regex(0);
    form.toggle_script_optional(0);
    form.toggle_algorithm(AlgorithmKind::Cipher, "b");
    form.toggle_algorithm(AlgorithmKind::Cipher, "a");
    form.toggle_algorithm(AlgorithmKind::Kex, "k");
    form.toggle_algorithm(AlgorithmKind::Hmac, "m");
    form.toggle_algorithm(AlgorithmKind::HostKey, "h");
    form.toggle_algorithm(AlgorithmKind::Compression, "zlib");
    form.toggle_algorithm(AlgorithmKind::Compression, "none");
    form.set_mode(ConnectionMode::SocksProxy);
    form.set_text(TextField::SocksProxyHost, "proxy.lan");
    form.set_text(TextField::SocksProxyPort, "1081");
    form.set_icon("globe");

    form.save(&mut document).unwrap();
    let profile = document.profile("web").unwrap().clone();
    assert_eq!(profile.name, "db");
    assert_eq!(profile.icon, "globe");
    let resolved = document.resolve(&profile).settings;
    assert_eq!(resolved.color, "#abcdef");
    assert_eq!(resolved.host, "db.lan");
    assert_eq!(resolved.port, 2022);
    assert_eq!(resolved.user, "postgres");
    assert_eq!(resolved.zmx_session, "main");
    assert_eq!(resolved.notes, "first line\nsecond line");
    assert_eq!(resolved.cwd, "/srv");
    assert_eq!(resolved.term, "vt100");
    assert_eq!(resolved.keepalive_interval, 30000);
    assert_eq!(resolved.keepalive_count_max, 4);
    assert_eq!(resolved.ready_timeout, 9000);
    assert!(!resolved.disable_dynamic_title);
    assert!(!resolved.clear_service_messages_on_connect);
    assert!(resolved.x11);
    assert!(resolved.agent_forward);
    assert!(resolved.skip_banner);
    assert!(!resolved.reuse_session);
    assert!(resolved.remember_cwd);
    assert_eq!(resolved.auth, AuthMethod::PublicKey);
    assert_eq!(
        resolved.behavior_on_session_end,
        SessionEndBehavior::Reconnect
    );
    assert_eq!(resolved.backspace, BackspaceMode::CtrlH);
    assert_eq!(resolved.warn_on_close, WarnOnClose::Yes);
    assert_eq!(resolved.credential, "cred");
    assert_eq!(resolved.terminal_color_scheme, "Dracula");
    assert_eq!(resolved.private_keys, vec!["~/.ssh/id_ed25519"]);
    assert_eq!(
        resolved.forwarded_ports,
        vec![ForwardedPort {
            port: 9000,
            description: "web".into(),
            ..Default::default()
        }]
    );
    assert_eq!(
        resolved.scripts,
        vec![LoginScript {
            expect: "login:".into(),
            send: "me".into(),
            is_regex: true,
            optional: true,
        }]
    );
    assert_eq!(resolved.cipher, vec!["a", "b"]);
    assert_eq!(resolved.kex, vec!["k"]);
    assert_eq!(resolved.hmac, vec!["m"]);
    assert_eq!(resolved.host_key, vec!["h"]);
    assert_eq!(resolved.compression, vec!["zlib", "none"]);
    assert_eq!(resolved.connection_mode(), ConnectionMode::SocksProxy);
    assert_eq!(resolved.socks_proxy_host, "proxy.lan");
    assert_eq!(resolved.socks_proxy_port, 1081);

    // Opening it again shows the same.
    let again = EditorForm::for_profile(&document, &profile);
    assert_eq!(again.values(), &resolved);
    assert_eq!(again.mode(), ConnectionMode::SocksProxy);
}

#[test]
fn a_value_set_to_what_it_inherits_is_not_stored() {
    let mut document = document();
    document.profiles[0].settings.port = Some(22);
    let mut form = web_form(&document);
    assert!(form.overrides(SettingKey::Port));
    form.set_text(TextField::Port, "2200");
    assert!(!form.overrides(SettingKey::Port));
    form.save(&mut document).unwrap();
    assert_eq!(document.profile("web").unwrap().settings.port, None);
    assert_eq!(
        document.profile("web").unwrap().settings.host.as_deref(),
        Some("web.lan")
    );
}

#[test]
fn only_what_differs_from_the_group_and_the_global_defaults_is_stored() {
    let mut document = document();
    let mut form = web_form(&document);
    form.set_text(TextField::User, "root");
    form.toggle(BoolField::X11);
    form.save(&mut document).unwrap();
    let settings = &document.profile("web").unwrap().settings;
    // `root` is the built-in default, but the group says `ops`: it is an override here.
    assert_eq!(settings.user.as_deref(), Some("root"));
    assert_eq!(settings.x11, Some(true));
    assert_eq!(
        *settings,
        ProfileSettings {
            host: Some("web.lan".into()),
            user: Some("root".into()),
            x11: Some(true),
            ..Default::default()
        }
    );
}

#[test]
fn resetting_gives_back_what_is_inherited() {
    let document = document();
    let mut form = web_form(&document);
    form.set_text(TextField::Port, "99");
    form.set_text(TextField::User, "someone");
    form.reset(&[SettingKey::Port]);
    assert_eq!(form.text(TextField::Port), "2200");
    assert_eq!(form.text(TextField::User), "someone");
    form.reset_all();
    assert_eq!(form.text(TextField::User), "ops");
    assert_eq!(form.text(TextField::Host), "");
    assert!(form.layer().is_empty());
}

#[test]
fn changing_the_group_changes_what_was_not_overridden() {
    let mut document = document();
    let mut form = web_form(&document);
    form.set_text(TextField::Term, "vt100");
    form.set_group(&document, "home");
    // The host and the terminal type were the profile's own; the user came from the group.
    assert_eq!(form.text(TextField::Host), "web.lan");
    assert_eq!(form.text(TextField::Term), "vt100");
    assert_eq!(form.text(TextField::User), "me");
    assert!(form.flag(BoolField::X11));
    assert!(!form.overrides(SettingKey::User));

    form.set_group(&document, "");
    assert_eq!(form.text(TextField::User), "root");
    assert!(!form.flag(BoolField::X11));
    assert_eq!(form.text(TextField::Port), "2200");

    form.save(&mut document).unwrap();
    let profile = document.profile("web").unwrap();
    assert_eq!(profile.group, "");
    assert_eq!(
        profile.settings,
        ProfileSettings {
            host: Some("web.lan".into()),
            term: Some("vt100".into()),
            ..Default::default()
        }
    );
}

#[test]
fn a_number_being_typed_survives_a_change_of_group() {
    let document = document();
    let mut form = web_form(&document);
    form.set_text(TextField::Port, "22x");
    form.set_group(&document, "home");
    assert_eq!(form.text(TextField::Port), "22x");
    assert_eq!(
        form.error_for(TextField::Port),
        Some(FormError::InvalidNumber(TextField::Port))
    );
}

#[test]
fn a_group_named_in_the_dialog_is_created_on_save() {
    let mut document = document();
    let mut form = web_form(&document);
    form.set_new_group(&document, " Cloud ");
    let pending = form.pending_group().unwrap().clone();
    assert_eq!(pending.name, "Cloud");
    assert_eq!(form.group(), pending.id);
    assert_eq!(form.text(TextField::User), "root");
    assert!(document.group(&pending.id).is_none());

    form.save(&mut document).unwrap();
    assert_eq!(document.group(&pending.id).unwrap().name, "Cloud");
    assert_eq!(document.profile("web").unwrap().group, pending.id);
}

#[test]
fn a_group_named_and_then_left_is_not_created() {
    let mut document = document();
    let mut form = web_form(&document);
    form.set_new_group(&document, "Cloud");
    form.set_group(&document, "lab");
    form.save(&mut document).unwrap();
    assert_eq!(document.groups.len(), 2);
    assert_eq!(document.profile("web").unwrap().group, "lab");
}

#[test]
fn naming_an_existing_group_chooses_it() {
    let document = document();
    let mut form = web_form(&document);
    form.set_new_group(&document, "Home");
    assert!(form.pending_group().is_none());
    assert_eq!(form.group(), "home");
}

#[test]
fn the_mode_is_read_from_the_settings_and_the_others_are_emptied_on_save() {
    let mut document = document();
    document.profiles[0].settings.jump_host = Some("bastion".into());
    let mut form = web_form(&document);
    assert_eq!(form.mode(), ConnectionMode::JumpHost);

    form.set_mode(ConnectionMode::HttpProxy);
    form.set_text(TextField::HttpProxyHost, "proxy.lan");
    // Nothing typed is lost by looking at another mode.
    form.set_mode(ConnectionMode::ProxyCommand);
    form.set_text(TextField::ProxyCommand, "nc %h %p");
    form.set_mode(ConnectionMode::HttpProxy);
    assert_eq!(form.text(TextField::HttpProxyHost), "proxy.lan");
    assert_eq!(form.values().jump_host, "bastion");

    form.save(&mut document).unwrap();
    let settings = &document.profile("web").unwrap().settings;
    assert_eq!(settings.http_proxy_host.as_deref(), Some("proxy.lan"));
    assert_eq!(settings.jump_host, None);
    assert_eq!(settings.proxy_command, None);
    assert_eq!(
        document
            .resolve(document.profile("web").unwrap())
            .settings
            .connection_mode(),
        ConnectionMode::HttpProxy
    );
}

#[test]
fn choosing_direct_overrides_a_mode_the_group_gives() {
    let mut document = document();
    document.groups[0].defaults.jump_host = Some("bastion".into());
    let mut form = web_form(&document);
    assert_eq!(form.mode(), ConnectionMode::JumpHost);
    assert!(!form.overrides_any(CONNECTION_SETTINGS));
    form.set_mode(ConnectionMode::Direct);
    assert!(form.overrides_any(CONNECTION_SETTINGS));
    form.save(&mut document).unwrap();
    assert_eq!(
        document
            .profile("web")
            .unwrap()
            .settings
            .jump_host
            .as_deref(),
        Some("")
    );

    // Resetting the connection takes the group's way again.
    let mut form = web_form(&document);
    assert_eq!(form.mode(), ConnectionMode::Direct);
    form.reset(CONNECTION_SETTINGS);
    assert_eq!(form.mode(), ConnectionMode::JumpHost);
}

#[test]
fn a_profile_needs_a_host_unless_a_command_is_the_connection() {
    let document = document();
    let mut form = web_form(&document);
    form.set_text(TextField::Host, "  ");
    assert_eq!(form.errors(), vec![FormError::HostMissing]);
    assert_eq!(
        form.error_for(TextField::Host),
        Some(FormError::HostMissing)
    );
    assert!(form.save(&mut document.clone()).is_err());
    form.set_mode(ConnectionMode::ProxyCommand);
    assert!(form.errors().is_empty());
}

#[test]
fn a_profile_saved_without_a_name_is_named_after_its_address() {
    let mut document = document();
    let mut form = web_form(&document);
    form.set_text(TextField::Name, " ");
    form.save(&mut document).unwrap();
    assert_eq!(document.profile("web").unwrap().name, "ops@web.lan:2200");
}

#[test]
fn numbers_and_colours_are_checked() {
    let document = document();
    let mut form = web_form(&document);
    form.set_text(TextField::Port, "70000");
    form.set_text(TextField::KeepaliveInterval, "-1");
    form.set_text(TextField::Color, "blue");
    assert_eq!(
        form.errors(),
        vec![
            FormError::InvalidColor(TextField::Color),
            FormError::InvalidNumber(TextField::Port),
            FormError::InvalidNumber(TextField::KeepaliveInterval),
        ]
    );
    // The value keeps what it last was while the text does not read as a number.
    assert_eq!(form.values().port, 2200);
}

#[test]
fn an_empty_number_field_means_the_default() {
    let document = document();
    let mut form = web_form(&document);
    for field in [
        TextField::Port,
        TextField::SocksProxyPort,
        TextField::HttpProxyPort,
        TextField::KeepaliveInterval,
        TextField::KeepaliveCountMax,
        TextField::ReadyTimeout,
    ] {
        form.set_text(field, "");
    }
    assert!(form.errors().is_empty());
    let values = form.values();
    assert_eq!(values.port, 22);
    assert_eq!(values.socks_proxy_port, 0);
    assert_eq!(values.http_proxy_port, 0);
    assert_eq!(values.keepalive_interval, 0);
    assert_eq!(values.keepalive_count_max, 10);
    assert_eq!(values.ready_timeout, 0);
}

#[test]
fn zero_ports_and_timeouts_show_as_empty() {
    let document = document();
    let form = web_form(&document);
    assert_eq!(form.text(TextField::SocksProxyPort), "");
    assert_eq!(form.text(TextField::HttpProxyPort), "");
    assert_eq!(form.text(TextField::ReadyTimeout), "");
    assert_eq!(form.text(TextField::KeepaliveInterval), "5000");
    assert_eq!(form.text(TextField::KeepaliveCountMax), "10");
}

#[test]
fn colours_are_stored_as_six_lower_case_digits() {
    assert_eq!(normalize_color(""), Some(String::new()));
    assert_eq!(normalize_color(" #0275D8 "), Some("#0275d8".into()));
    assert_eq!(normalize_color("abc"), Some("#aabbcc".into()));
    assert_eq!(normalize_color("#12345"), None);
    assert_eq!(normalize_color("red"), None);
    assert_eq!(color_components("#0275d8"), Some((0x02, 0x75, 0xd8)));
    assert_eq!(color_components(""), None);
}

#[test]
fn a_forward_is_added_from_its_fields_and_removed_back_into_them() {
    let document = document();
    let mut form = web_form(&document);
    assert_eq!(form.forward(), &ForwardDraft::default());
    assert_eq!(form.text(TextField::ForwardHost), "127.0.0.1");
    assert_eq!(form.text(TextField::ForwardPort), "8000");
    assert_eq!(form.text(TextField::ForwardTargetPort), "80");

    form.set_text(TextField::ForwardPort, "x");
    assert!(!form.add_forward());
    assert_eq!(
        form.forward_errors(),
        vec![FormError::InvalidNumber(TextField::ForwardPort)]
    );
    assert!(form.values().forwarded_ports.is_empty());

    form.set_text(TextField::ForwardPort, "1080");
    form.set_forward_kind(ForwardType::Dynamic);
    form.set_text(TextField::ForwardTargetPort, "nonsense");
    assert!(form.add_forward());
    assert_eq!(
        form.values().forwarded_ports,
        vec![ForwardedPort {
            kind: ForwardType::Dynamic,
            host: "127.0.0.1".into(),
            port: 1080,
            target_address: String::new(),
            target_port: 0,
            description: String::new(),
        }]
    );
    assert_eq!(form.forward(), &ForwardDraft::default());

    form.remove_forward(0);
    assert!(form.values().forwarded_ports.is_empty());
    assert_eq!(form.forward().kind, ForwardType::Dynamic);
    assert_eq!(form.text(TextField::ForwardPort), "1080");
}

#[test]
fn scripts_are_added_moved_and_removed() {
    let document = document();
    let mut form = web_form(&document);
    for name in ["a", "b", "c"] {
        form.add_script();
        let last = form.scripts().len() - 1;
        form.set_script_expect(last, name);
    }
    let order = |form: &EditorForm| -> Vec<String> {
        form.scripts()
            .iter()
            .map(|script| script.expect.clone())
            .collect()
    };
    form.move_script(0, -1);
    form.move_script(2, 1);
    assert_eq!(order(&form), ["a", "b", "c"]);
    form.move_script(0, 1);
    assert_eq!(order(&form), ["b", "a", "c"]);
    form.move_script(2, -1);
    assert_eq!(order(&form), ["b", "c", "a"]);
    form.remove_script(1);
    assert_eq!(order(&form), ["b", "a"]);
    form.remove_script(7);
    assert_eq!(order(&form), ["b", "a"]);
}

#[test]
fn unticking_the_last_algorithm_leaves_the_choice_to_ssh() {
    let mut document = document();
    let mut form = web_form(&document);
    form.toggle_algorithm(AlgorithmKind::Kex, "curve25519-sha256");
    assert!(form.overrides(SettingKey::Kex));
    form.toggle_algorithm(AlgorithmKind::Kex, "curve25519-sha256");
    assert!(form.algorithms(AlgorithmKind::Kex).is_empty());
    assert!(!form.overrides(SettingKey::Kex));
    form.save(&mut document).unwrap();
    assert_eq!(document.profile("web").unwrap().settings.kex, None);
}

#[test]
fn a_new_profile_is_created_with_the_id_the_form_gave_it() {
    let mut document = document();
    let template = zap_ng_ssh_manager::profiles::template_profile();
    let mut form = EditorForm::for_profile(&document, &template);
    assert!(form.is_new());
    assert!(!form.id().is_empty());
    assert_ne!(form.id(), template.id);
    assert_eq!(form.text(TextField::Name), "");
    assert_eq!(form.errors(), vec![FormError::HostMissing]);

    form.set_text(TextField::Name, "new");
    form.set_text(TextField::Host, "new.lan");
    let id = form.save(&mut document).unwrap();
    assert_eq!(id, form.id());
    let profile = document.profile(&id).unwrap();
    assert_eq!(profile.name, "new");
    // The template's port and user are what a profile inherits anyway, but for the port,
    // which the global defaults here set to 2200.
    assert_eq!(
        profile.settings,
        ProfileSettings {
            host: Some("new.lan".into()),
            port: Some(22),
            ..Default::default()
        }
    );
}

#[test]
fn a_group_keeps_its_own_fields_and_only_the_defaults_that_differ() {
    let mut document = document();
    let lab = document.group("lab").unwrap().clone();
    let mut form = EditorForm::for_group(&document, &lab);
    assert_eq!(form.kind(), FormKind::Group);
    assert!(form.is_defaults());
    assert_eq!(form.text(TextField::Name), "Lab");
    assert_eq!(form.text(TextField::User), "ops");
    // A group's defaults lie over the global ones.
    assert_eq!(form.text(TextField::Port), "2200");
    assert!(form.overrides(SettingKey::User));
    assert!(!form.overrides(SettingKey::Port));

    form.set_text(TextField::Name, "Laboratory");
    form.set_text(TextField::GroupColor, "5CB85C");
    form.set_icon("folder");
    form.set_group(&document, "home");
    form.set_text(TextField::User, "root");
    form.set_text(TextField::Port, "22");
    form.save(&mut document).unwrap();

    let saved = document.group("lab").unwrap();
    assert_eq!(saved.name, "Laboratory");
    assert_eq!(saved.color, "#5cb85c");
    assert_eq!(saved.icon, "folder");
    assert_eq!(saved.parent, "home");
    assert_eq!(
        saved.defaults,
        ProfileSettings {
            port: Some(22),
            ..Default::default()
        }
    );
}

#[test]
fn a_group_needs_a_name_but_no_host() {
    let mut document = document();
    let mut form = EditorForm::for_group(
        &document,
        &ProfileGroup {
            id: "new".into(),
            ..Default::default()
        },
    );
    assert!(form.is_new());
    assert_ne!(form.id(), "new");
    assert_eq!(form.errors(), vec![FormError::NameMissing]);
    form.set_text(TextField::Name, "Fresh");
    let id = form.save(&mut document).unwrap();
    assert_eq!(document.group(&id).unwrap().name, "Fresh");
    assert!(document.group(&id).unwrap().defaults.is_empty());
}

#[test]
fn a_group_cannot_be_opened_inside_a_group_below_it() {
    let mut document = document();
    document.groups[1].parent = "lab".into();
    let mut lab = document.group("lab").unwrap().clone();
    lab.parent = "home".into();
    let form = EditorForm::for_group(&document, &lab);
    assert_eq!(form.group(), "");
}

#[test]
fn the_global_defaults_keep_only_what_differs_from_the_built_in_ones() {
    let mut document = document();
    let mut form = EditorForm::for_global_defaults(&document);
    assert_eq!(form.kind(), FormKind::GlobalDefaults);
    assert_eq!(form.text(TextField::Port), "2200");
    assert!(form.overrides(SettingKey::Port));
    assert!(form.errors().is_empty());

    form.set_text(TextField::Port, "22");
    form.set_text(TextField::User, "admin");
    form.toggle(BoolField::DisableDynamicTitle);
    assert_eq!(form.save(&mut document).unwrap(), "");
    assert_eq!(
        document.defaults,
        ProfileSettings {
            user: Some("admin".into()),
            disable_dynamic_title: Some(false),
            ..Default::default()
        }
    );
}

#[test]
fn the_form_tells_whether_anything_changed() {
    let document = document();
    let opened = web_form(&document);
    let mut form = opened.clone();
    assert_eq!(form, opened);
    form.set_text(TextField::Notes, "x");
    assert_ne!(form, opened);
    form.set_text(TextField::Notes, "");
    assert_eq!(form, opened);
}
