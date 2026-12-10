// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The profiles the pictures show: groups, one inside another, profiles with colours and
//! icons, a hidden one, one with forwarded ports, login scripts and a jump host. No host
//! named here exists.

use zap_ng_ssh_manager::profiles::{
    AuthMethod, CredentialKind, ForwardType, ForwardedPort, LoginScript, Profile, ProfileGroup,
    ProfileSettings, ProfilesDocument, SharedCredential,
};

pub const GROUP_PRODUCTION: &str = "g-production";
pub const GROUP_DATABASES: &str = "g-databases";
pub const GROUP_LAB: &str = "g-lab";
pub const GROUP_STAGING: &str = "g-staging";

pub const PROFILE_WEB_1: &str = "p-web-1";
pub const PROFILE_WEB_2: &str = "p-web-2";
pub const PROFILE_BASTION: &str = "p-bastion";
pub const PROFILE_DB_PRIMARY: &str = "p-db-primary";
pub const PROFILE_DB_REPLICA: &str = "p-db-replica";
pub const PROFILE_PI: &str = "p-raspberry-pi";
pub const PROFILE_OLD_NAS: &str = "p-old-nas";
pub const PROFILE_HOME: &str = "p-home-server";
pub const PROFILE_CJK: &str = "p-test-server";

/// The hosts written to the test's `~/.ssh/config`, which the app lists as imported.
pub const OPENSSH_CONFIG: &str = "Host github-work\n    HostName github.example.com\n    User git\n    IdentityFile ~/.ssh/work_ed25519\n\nHost nas\n    HostName 192.0.2.40\n    User admin\n    Port 2200\n";

fn group(id: &str, name: &str, parent: &str, icon: &str, color: &str) -> ProfileGroup {
    ProfileGroup {
        id: id.into(),
        name: name.into(),
        parent: parent.into(),
        icon: icon.into(),
        color: color.into(),
        defaults: ProfileSettings::default(),
    }
}

fn profile(
    id: &str,
    name: &str,
    group: &str,
    icon: &str,
    color: &str,
    host: &str,
    user: &str,
) -> Profile {
    Profile {
        id: id.into(),
        name: name.into(),
        group: group.into(),
        icon: icon.into(),
        settings: ProfileSettings {
            color: (!color.is_empty()).then(|| color.to_string()),
            host: Some(host.into()),
            user: Some(user.into()),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// The profile with everything set: forwarded ports of each kind, login scripts, a jump
/// host, private keys, algorithms, a directory, a zmx session and notes.
fn web_1() -> Profile {
    let mut web = profile(
        PROFILE_WEB_1,
        "web-1",
        GROUP_PRODUCTION,
        "globe",
        "#30a46c",
        "web-1.example.com",
        "deploy",
    );
    let settings = &mut web.settings;
    settings.port = Some(2222);
    settings.auth = Some(AuthMethod::PublicKey);
    settings.private_keys = Some(vec!["~/.ssh/id_ed25519".into(), "~/.ssh/work_rsa".into()]);
    settings.jump_host = Some(PROFILE_BASTION.into());
    settings.x11 = Some(true);
    settings.agent_forward = Some(true);
    settings.keepalive_interval = Some(15000);
    settings.ready_timeout = Some(20000);
    settings.cipher = Some(vec![
        "chacha20-poly1305@openssh.com".into(),
        "aes256-gcm@openssh.com".into(),
    ]);
    settings.kex = Some(vec!["curve25519-sha256".into()]);
    settings.cwd = Some("/srv/www/current".into());
    settings.remember_cwd = Some(true);
    settings.zmx_session = Some("main".into());
    settings.notes = Some(
        "Front end of the shop.\nDeploys go through the bastion; ask ops before restarting nginx."
            .into(),
    );
    settings.forwarded_ports = Some(vec![
        ForwardedPort {
            kind: ForwardType::Local,
            host: "127.0.0.1".into(),
            port: 8080,
            target_address: "127.0.0.1".into(),
            target_port: 80,
            description: "nginx".into(),
        },
        ForwardedPort {
            kind: ForwardType::Remote,
            host: "0.0.0.0".into(),
            port: 9000,
            target_address: "127.0.0.1".into(),
            target_port: 3000,
            description: "dev server shown to the host".into(),
        },
        ForwardedPort {
            kind: ForwardType::Dynamic,
            host: "127.0.0.1".into(),
            port: 1080,
            target_address: String::new(),
            target_port: 0,
            description: String::new(),
        },
    ]);
    settings.scripts = Some(vec![
        LoginScript {
            expect: "Select environment:".into(),
            send: "production\\n".into(),
            is_regex: false,
            optional: false,
        },
        LoginScript {
            expect: "\\[sudo\\] password for \\w+:".into(),
            send: "\\n".into(),
            is_regex: true,
            optional: true,
        },
    ]);
    web
}

/// The profiles every picture starts from.
pub fn seed_document() -> ProfilesDocument {
    let mut document = ProfilesDocument::default();
    document.defaults.keepalive_interval = Some(15000);

    let mut production = group(GROUP_PRODUCTION, "Production", "", "rocket", "#e5484d");
    production.defaults.user = Some("deploy".into());
    production.defaults.port = Some(2222);
    document.groups = vec![
        production,
        group(
            GROUP_DATABASES,
            "Databases",
            GROUP_PRODUCTION,
            "layers",
            "#f5a623",
        ),
        group(GROUP_LAB, "Lab", "", "bug", ""),
        group(GROUP_STAGING, "Staging", "", "", ""),
    ];

    document.credentials = vec![
        SharedCredential {
            id: "c-ops".into(),
            label: "Ops team".into(),
            username: "ops".into(),
            kind: CredentialKind::Password,
            key_path: String::new(),
        },
        SharedCredential {
            id: "c-deploy-key".into(),
            label: "Deploy key".into(),
            username: "deploy".into(),
            kind: CredentialKind::Key,
            key_path: "~/.ssh/deploy_ed25519".into(),
        },
    ];

    let mut bastion = profile(
        PROFILE_BASTION,
        "bastion",
        GROUP_PRODUCTION,
        "lock",
        "",
        "bastion.example.com",
        "deploy",
    );
    bastion.settings.port = Some(2222);

    let mut db_primary = profile(
        PROFILE_DB_PRIMARY,
        "db-primary",
        GROUP_DATABASES,
        "docker",
        "#f5a623",
        "db-1.internal.example.com",
        "postgres",
    );
    db_primary.settings.credential = Some("c-ops".into());

    let db_replica = profile(
        PROFILE_DB_REPLICA,
        "db-replica-eu-central-1-read-only-analytics",
        GROUP_DATABASES,
        "",
        "",
        "db-replica-eu-central-1.internal.example.com",
        "postgres",
    );

    // No user: the app asks who to log in as on every connection.
    let pi = profile(
        PROFILE_PI,
        "raspberry-pi",
        GROUP_LAB,
        "linux",
        "#0090ff",
        "192.0.2.50",
        "",
    );

    let old_nas = profile(
        PROFILE_OLD_NAS,
        "old-nas",
        GROUP_LAB,
        "",
        "",
        "192.0.2.60",
        "admin",
    );

    let mut home = profile(
        PROFILE_HOME,
        "home-server",
        "",
        "ubuntu",
        "#8e4ec6",
        "home.example.net",
        "sky",
    );
    home.settings.socks_proxy_host = Some("127.0.0.1".into());
    home.settings.socks_proxy_port = Some(1080);

    let cjk = profile(
        PROFILE_CJK,
        "测试服务器",
        "",
        "",
        "",
        "198.51.100.7",
        "root",
    );

    document.profiles = vec![
        web_1(),
        profile(
            PROFILE_WEB_2,
            "web-2",
            GROUP_PRODUCTION,
            "server",
            "#0090ff",
            "web-2.example.com",
            "deploy",
        ),
        bastion,
        db_primary,
        db_replica,
        pi,
        old_nas,
        home,
        cjk,
    ];
    document.options.hidden = vec![PROFILE_OLD_NAS.into()];
    document
}
