// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::fs;

use super::*;
use crate::profiles::settings::ForwardType;

/// A home directory with `~/.ssh/config` holding `config`, and the other files given.
fn home_with(config: &str, files: &[(&str, &str)]) -> tempfile::TempDir {
    let home = tempfile::tempdir().expect("a temporary directory");
    fs::create_dir_all(home.path().join(".ssh")).unwrap();
    fs::write(home.path().join(".ssh/config"), config).unwrap();
    for (path, content) in files {
        let path = home.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    home
}

fn import(home: &tempfile::TempDir) -> Vec<Profile> {
    import_openssh_profiles(&home.path().join(".ssh/config"), home.path(), "me")
}

#[test]
fn each_alias_becomes_a_read_only_profile() {
    let home = home_with(
        "Host web db\n  HostName 10.0.0.1\n  User deploy\n  Port 2222\n",
        &[],
    );
    let profiles = import(&home);
    assert_eq!(profiles.len(), 2);
    let db = &profiles[0];
    assert_eq!(db.name, "db (.ssh/config)");
    assert_eq!(db.group, IMPORTED_GROUP_NAME);
    assert!(db.is_builtin);
    assert_eq!(db.openssh_alias.as_deref(), Some("db"));
    assert_eq!(db.id, imported_profile_id("db"));
    assert_eq!(db.settings.host.as_deref(), Some("10.0.0.1"));
    assert_eq!(db.settings.user.as_deref(), Some("deploy"));
    assert_eq!(db.settings.port, Some(2222));
    assert_eq!(profiles[1].openssh_alias.as_deref(), Some("web"));
}

#[test]
fn the_id_is_the_same_for_the_same_alias() {
    assert_eq!(imported_profile_id("web"), imported_profile_id("web"));
    assert_ne!(imported_profile_id("web"), imported_profile_id("db"));
    assert!(imported_profile_id("web").starts_with("openssh-config:"));
    assert_eq!(
        imported_profile_id("web").len(),
        "openssh-config:".len() + 64
    );
}

#[test]
fn a_host_without_settings_is_its_alias_under_the_local_login() {
    let home = home_with("Host plain\n", &[]);
    let profile = &import(&home)[0];
    assert_eq!(profile.settings.host.as_deref(), Some("plain"));
    assert_eq!(profile.settings.user.as_deref(), Some("me"));
    assert_eq!(profile.settings.port, None);
}

#[test]
fn patterns_give_no_profile_but_their_settings_apply() {
    let home = home_with(
        "Host web\n  HostName web.example.com\nHost *.example.com !bad.example.com\n  Port 9\nHost *\n  User fallback\n  Port 2200\n",
        &[],
    );
    let profiles = import(&home);
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].settings.user.as_deref(), Some("fallback"));
    // The patterns are matched against the alias, as ssh does, and the first value wins.
    assert_eq!(profiles[0].settings.port, Some(2200));
}

#[test]
fn the_first_value_of_a_setting_wins() {
    let home = home_with("User early\nHost web\n  User late\n", &[]);
    assert_eq!(import(&home)[0].settings.user.as_deref(), Some("early"));
}

#[test]
fn a_match_block_is_not_applied() {
    let home = home_with(
        "Host web\n  Port 1\nMatch all\n  User matched\nHost other\n  Port 2\n",
        &[],
    );
    let profiles = import(&home);
    assert_eq!(profiles.len(), 2);
    assert!(
        profiles
            .iter()
            .all(|profile| profile.settings.user.as_deref() == Some("me"))
    );
}

#[test]
fn keys_and_equals_signs_and_quotes_are_read() {
    let home = home_with(
        "host=web\n  hostname = \"10.0.0.2\"\n  IDENTITYFILE ~/.ssh/id web\n",
        &[],
    );
    let profile = &import(&home)[0];
    assert_eq!(profile.settings.host.as_deref(), Some("10.0.0.2"));
    let expected = home.path().join(".ssh/id").to_string_lossy().to_string();
    assert_eq!(profile.settings.private_keys, Some(vec![expected]));
}

#[test]
fn the_mapped_settings_are_carried_over() {
    let home = home_with(
        "Host web\n  ForwardX11 yes\n  ForwardAgent yes\n  ServerAliveInterval 30\n  ServerAliveCountMax 4\n  ConnectTimeout 7\n  ProxyJump bastion\n  IdentityFile ~/.ssh/a\n  IdentityFile /abs/b\n",
        &[],
    );
    let settings = &import(&home)[0].settings;
    assert_eq!(settings.x11, Some(true));
    assert_eq!(settings.agent_forward, Some(true));
    assert_eq!(settings.keepalive_interval, Some(30_000));
    assert_eq!(settings.keepalive_count_max, Some(4));
    assert_eq!(settings.ready_timeout, Some(7_000));
    assert_eq!(settings.jump_host, Some(imported_profile_id("bastion")));
    assert_eq!(settings.private_keys.as_ref().map(Vec::len), Some(2));
}

#[test]
fn a_proxy_command_keeps_its_words() {
    let home = home_with("Host web\n  ProxyCommand nc -X 5 %h %p\n", &[]);
    assert_eq!(
        import(&home)[0].settings.proxy_command.as_deref(),
        Some("nc -X 5 %h %p")
    );
}

#[test]
fn forwards_are_read_with_their_bind_address() {
    let home = home_with(
        "Host web\n  LocalForward 8080 db:5432\n  RemoteForward 0.0.0.0:9000 localhost:3000\n  DynamicForward 1080\n",
        &[],
    );
    let forwards = import(&home)[0].settings.forwarded_ports.clone().unwrap();
    assert_eq!(forwards.len(), 3);
    assert_eq!(forwards[0].kind, ForwardType::Local);
    assert_eq!(
        (forwards[0].host.as_str(), forwards[0].port),
        ("127.0.0.1", 8080)
    );
    assert_eq!(
        (forwards[0].target_address.as_str(), forwards[0].target_port),
        ("db", 5432)
    );
    assert_eq!(forwards[0].description, "8080 db:5432");
    assert_eq!(forwards[1].kind, ForwardType::Remote);
    assert_eq!(
        (forwards[1].host.as_str(), forwards[1].port),
        ("0.0.0.0", 9000)
    );
    assert_eq!(forwards[2].kind, ForwardType::Dynamic);
    assert_eq!(forwards[2].port, 1080);
}

#[test]
fn included_files_are_read_where_they_stand() {
    let home = home_with(
        "Include conf.d/*\nHost main\n  User late\n",
        &[
            (".ssh/conf.d/10-a", "Host inc\n  Port 10\n"),
            (".ssh/conf.d/20-b", "Host *\n  User from-include\n"),
        ],
    );
    let profiles = import(&home);
    let names: Vec<_> = profiles
        .iter()
        .filter_map(|p| p.openssh_alias.clone())
        .collect();
    assert_eq!(names, ["inc", "main"]);
    assert_eq!(profiles[1].settings.user.as_deref(), Some("from-include"));
}

#[test]
fn an_include_inside_a_block_applies_only_to_that_block() {
    let home = home_with(
        "Host only\n  Include extra\nHost other\n",
        &[(".ssh/extra", "User scoped\n")],
    );
    let profiles = import(&home);
    assert_eq!(profiles[0].settings.user.as_deref(), Some("scoped"));
    assert_eq!(profiles[1].settings.user.as_deref(), Some("me"));
}

#[test]
fn a_file_that_includes_itself_is_read_once() {
    let home = home_with("Include config\nHost web\n", &[]);
    assert_eq!(import(&home).len(), 1);
}

#[test]
fn a_missing_file_gives_no_profile() {
    let home = tempfile::tempdir().unwrap();
    assert!(import_openssh_profiles(&home.path().join("none"), home.path(), "me").is_empty());
}

#[test]
fn only_private_halves_are_offered_as_default_keys() {
    let home = home_with(
        "",
        &[
            (".ssh/id_ed25519", ""),
            (".ssh/id_ed25519.pub", ""),
            (".ssh/id_rsa", ""),
            (".ssh/known_hosts", ""),
        ],
    );
    let names: Vec<String> = default_private_keys(home.path())
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    assert_eq!(names, ["id_ed25519", "id_rsa"]);
}
