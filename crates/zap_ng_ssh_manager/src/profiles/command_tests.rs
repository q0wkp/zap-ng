// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::document::SharedCredential;
use crate::profiles::settings::{ForwardedPort, ProfileSettings};

fn verify() -> CommandOptions {
    CommandOptions {
        verify_host_keys: true,
        ..Default::default()
    }
}

fn profile(host: &str, change: impl FnOnce(&mut ProfileSettings)) -> Profile {
    let mut profile = Profile {
        name: host.into(),
        ..Default::default()
    };
    profile.settings.host = Some(host.into());
    // Keepalives are in every command line: leave them out of what the tests compare.
    profile.settings.keepalive_interval = Some(0);
    change(&mut profile.settings);
    profile
}

fn args_with(
    document: &ProfilesDocument,
    profile: &Profile,
    user: Option<&str>,
    options: &CommandOptions,
) -> Vec<String> {
    ssh_command(
        document,
        &[],
        &document.resolve(profile),
        user.map(str::to_string),
        options,
    )
    .expect("a command")
    .args
}

fn args(profile: &Profile, user: Option<&str>) -> Vec<String> {
    args_with(&ProfilesDocument::default(), profile, user, &verify())
}

#[test]
fn a_plain_profile_is_user_and_host() {
    assert_eq!(
        args(&profile("example.com", |_| {}), Some("root")),
        ["-l", "root", "--", "example.com"]
    );
}

#[test]
fn another_port_is_named() {
    let custom = profile("example.com", |s| s.port = Some(2222));
    assert_eq!(args(&custom, None), ["-p", "2222", "--", "example.com"]);
}

#[test]
fn a_host_that_looks_like_an_option_stays_a_host() {
    let odd = profile("-oProxyCommand=evil", |_| {});
    let args = args(&odd, None);
    assert_eq!(&args[args.len() - 2..], ["--", "-oProxyCommand=evil"]);
}

#[test]
fn the_user_setting_asks_names_or_reads_the_environment() {
    let env = |name: &str| (name == "SET").then(|| "from-env".to_string());
    assert_eq!(login_user("", env), LoginUser::Ask);
    assert_eq!(login_user("deploy", env), LoginUser::Named("deploy".into()));
    assert_eq!(login_user("$SET", env), LoginUser::Named("from-env".into()));
    assert_eq!(login_user("$UNSET", env), LoginUser::Named("$UNSET".into()));
}

#[test]
fn each_authentication_method_limits_ssh_to_it() {
    let with = |auth| args(&profile("h", |s| s.auth = Some(auth)), None).join(" ");
    assert_eq!(with(AuthMethod::Auto), "-- h");
    assert_eq!(
        with(AuthMethod::Password),
        "-o PreferredAuthentications=password -- h"
    );
    assert_eq!(
        with(AuthMethod::PublicKey),
        "-o PreferredAuthentications=publickey -- h"
    );
    assert_eq!(
        with(AuthMethod::KeyboardInteractive),
        "-o PreferredAuthentications=keyboard-interactive -- h"
    );
    assert_eq!(
        with(AuthMethod::Agent),
        "-o PreferredAuthentications=publickey -o IdentityFile=none -o IdentitiesOnly=no -- h"
    );
}

#[test]
fn private_keys_are_offered_unless_the_method_rules_them_out() {
    let keys = |auth| {
        let with_keys = profile("h", |s| {
            s.auth = Some(auth);
            s.private_keys = Some(vec!["file:///keys/a".into(), "/keys/%h".into()]);
        });
        args(&with_keys, None).join(" ")
    };
    assert_eq!(keys(AuthMethod::Auto), "-i /keys/a -i /keys/%h -- h");
    assert!(keys(AuthMethod::PublicKey).contains("-i /keys/a -i /keys/%h"));
    assert!(!keys(AuthMethod::Password).contains("-i"));
    assert!(!keys(AuthMethod::Agent).contains("-i /keys"));
}

#[test]
fn a_shared_credential_supplies_the_user_and_the_key() {
    let mut document = ProfilesDocument::default();
    document.credentials.push(SharedCredential {
        id: "c".into(),
        username: "ops".into(),
        kind: CredentialKind::Key,
        key_path: "/keys/ops".into(),
        ..Default::default()
    });
    let shared = profile("h", |s| s.credential = Some("c".into()));
    assert_eq!(
        args_with(&document, &shared, Some("root"), &verify()).join(" "),
        "-o PreferredAuthentications=publickey -i /keys/ops -l ops -- h"
    );
    document.credentials[0].kind = CredentialKind::Password;
    assert_eq!(
        args_with(&document, &shared, Some("root"), &verify()).join(" "),
        "-o PreferredAuthentications=password -l ops -- h"
    );
}

#[test]
fn keepalive_and_timeout_are_given_in_seconds() {
    let tuned = profile("h", |s| {
        s.keepalive_interval = Some(5000);
        s.keepalive_count_max = Some(4);
        s.ready_timeout = Some(20_400);
    });
    assert_eq!(
        args(&tuned, None).join(" "),
        "-o ServerAliveInterval=5 -o ServerAliveCountMax=4 -o ConnectTimeout=20 -- h"
    );
    let short = profile("h", |s| s.keepalive_interval = Some(200));
    assert!(
        args(&short, None)
            .join(" ")
            .contains("ServerAliveInterval=1 ")
    );
}

#[test]
fn chosen_algorithms_are_passed_and_empty_lists_left_to_ssh() {
    let chosen = profile("h", |s| {
        s.cipher = Some(vec!["aes256-ctr".into(), "aes128-ctr".into()]);
        s.compression = Some(vec!["zlib".into()]);
    });
    assert_eq!(
        args(&chosen, None).join(" "),
        "-o Ciphers=aes256-ctr,aes128-ctr -o Compression=yes -- h"
    );
}

#[test]
fn forwards_and_session_options_are_added() {
    let rich = profile("h", |s| {
        s.x11 = Some(true);
        s.agent_forward = Some(true);
        s.skip_banner = Some(true);
        s.forwarded_ports = Some(vec![
            ForwardedPort::default(),
            ForwardedPort {
                kind: ForwardType::Remote,
                host: "::1".into(),
                port: 9000,
                target_address: "localhost".into(),
                target_port: 3000,
                description: String::new(),
            },
            ForwardedPort {
                kind: ForwardType::Dynamic,
                port: 1080,
                ..Default::default()
            },
        ]);
    });
    assert_eq!(
        args(&rich, None).join(" "),
        "-o LogLevel=ERROR -X -A -L 127.0.0.1:8000:127.0.0.1:80 -R [::1]:9000:localhost:3000 -D 127.0.0.1:1080 -- h"
    );
}

#[test]
fn host_keys_are_not_checked_when_turned_off() {
    let plain = profile("h", |_| {});
    let off = args_with(
        &ProfilesDocument::default(),
        &plain,
        None,
        &CommandOptions::default(),
    );
    assert_eq!(
        off.join(" "),
        "-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -- h"
    );
}

#[test]
fn a_known_hosts_file_stands_in_for_sshs_own_where_keys_are_checked() {
    let options = CommandOptions {
        known_hosts_file: Some("/run/zap/known_hosts".into()),
        ..verify()
    };
    let document = ProfilesDocument::default();
    let profile = profile("h", |s| s.reuse_session = Some(false));
    assert_eq!(
        args_with(&document, &profile, None, &options).join(" "),
        "-o UserKnownHostsFile=/run/zap/known_hosts -- h"
    );
    let unchecked = CommandOptions {
        verify_host_keys: false,
        ..options
    };
    assert_eq!(
        args_with(&document, &profile, None, &unchecked).join(" "),
        "-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -- h"
    );
}

#[test]
fn a_shared_socket_is_named_only_for_a_profile_that_reuses_its_session() {
    let options = CommandOptions {
        control_path: Some("/run/zap/%C".into()),
        ..verify()
    };
    let document = ProfilesDocument::default();
    let reusing = profile("h", |_| {});
    assert_eq!(
        args_with(&document, &reusing, None, &options).join(" "),
        "-o ControlMaster=auto -o ControlPath=/run/zap/%C -o ControlPersist=5 -- h"
    );
    let alone = profile("h", |s| s.reuse_session = Some(false));
    assert_eq!(
        args_with(&document, &alone, None, &options).join(" "),
        "-- h"
    );
}

#[test]
fn a_profile_that_does_not_share_its_connection_listens_at_a_socket_of_its_own() {
    let options = CommandOptions {
        control_path: Some("/run/zap/shared".into()),
        own_control_path: Some("/run/zap/own".into()),
        ..verify()
    };
    let document = ProfilesDocument::default();
    let alone = profile("h", |s| s.reuse_session = Some(false));
    assert_eq!(
        args_with(&document, &alone, None, &options).join(" "),
        "-o ControlMaster=auto -o ControlPath=/run/zap/own -o ControlPersist=no -- h"
    );
    // A profile that shares its connection uses the shared socket.
    let reusing = profile("h", |_| {});
    assert!(
        args_with(&document, &reusing, None, &options)
            .contains(&"ControlPath=/run/zap/shared".to_string())
    );
}

#[test]
fn a_socket_of_its_own_is_named_after_the_nonce() {
    let path = own_control_path("~/.ssh/", "one");
    assert!(path.starts_with("~/.ssh/zap-ng-"));
    assert_eq!(path.len(), "~/.ssh/zap-ng-".len() + 16);
    assert_eq!(path, own_control_path("~/.ssh", "one"));
    assert_ne!(path, own_control_path("~/.ssh", "two"));
}

#[test]
fn a_live_connection_is_told_through_its_socket_alone() {
    let forward = ForwardedPort::default();
    assert_eq!(
        control_args("~/.ssh/s", ControlOperation::Forward, Some(&forward)).join(" "),
        "-F /dev/null -S ~/.ssh/s -O forward -L 127.0.0.1:8000:127.0.0.1:80 zap-ng"
    );
    assert_eq!(
        control_args("~/.ssh/s", ControlOperation::Cancel, Some(&forward)).join(" "),
        "-F /dev/null -S ~/.ssh/s -O cancel -L 127.0.0.1:8000:127.0.0.1:80 zap-ng"
    );
    assert_eq!(
        control_args("~/.ssh/s", ControlOperation::Check, Some(&forward)).join(" "),
        "-F /dev/null -S ~/.ssh/s -O check zap-ng"
    );
    assert_eq!(
        control_args("~/.ssh/s", ControlOperation::Exit, Some(&forward)).join(" "),
        "-F /dev/null -S ~/.ssh/s -O exit zap-ng"
    );
}

#[test]
fn the_agent_socket_can_be_set() {
    let options = CommandOptions {
        agent_path: "/run/agent.sock".into(),
        ..verify()
    };
    let plain = profile("h", |_| {});
    let args = args_with(&ProfilesDocument::default(), &plain, None, &options);
    assert_eq!(args.join(" "), "-o IdentityAgent=/run/agent.sock -- h");
}

#[test]
fn proxies_become_a_proxy_command() {
    let command = profile("h", |s| s.proxy_command = Some("corp-tunnel %h %p".into()));
    assert_eq!(
        args(&command, None).join(" "),
        "-o ProxyCommand=corp-tunnel %h %p -- h"
    );
    let socks = profile("h", |s| s.socks_proxy_host = Some("proxy".into()));
    assert_eq!(
        args(&socks, None).join(" "),
        "-o ProxyCommand=nc -X 5 -x proxy:1080 %h %p -- h"
    );
    let http = profile("h", |s| {
        s.http_proxy_host = Some("proxy".into());
        s.http_proxy_port = Some(3128);
    });
    let options = CommandOptions {
        proxy_helper: Some("/opt/zap ng/zap-ng".into()),
        ..verify()
    };
    assert_eq!(
        args_with(&ProfilesDocument::default(), &http, None, &options).join(" "),
        "-o ProxyCommand='/opt/zap ng/zap-ng' ssh-proxy http proxy 3128 %h %p -- h"
    );
}

#[test]
fn a_jump_host_carries_its_own_options_and_only_the_connection() {
    let mut document = ProfilesDocument::default();
    let bastion = document.write_profile(profile("bastion", |s| {
        s.port = Some(2200);
        s.user = Some("jump".into());
        s.private_keys = Some(vec!["/keys/%h".into()]);
        s.agent_forward = Some(true);
        s.forwarded_ports = Some(vec![ForwardedPort::default()]);
    }));
    let target = profile("inner", |s| s.jump_host = Some(bastion.clone()));
    assert_eq!(
        args_with(&document, &target, Some("root"), &verify()).join(" "),
        "-o ProxyCommand=ssh -W %h:%p -o ControlPath=none -i '/keys/%%h' -p 2200 -l jump -- bastion -l root -- inner"
    );
}

#[test]
fn jump_hosts_chain() {
    let mut document = ProfilesDocument::default();
    let outer = document.write_profile(profile("outer", |s| s.user = Some("".into())));
    let middle = document.write_profile(profile("middle", |s| s.jump_host = Some(outer.clone())));
    let target = profile("inner", |s| s.jump_host = Some(middle.clone()));
    let line = args_with(&document, &target, None, &verify()).join(" ");
    assert_eq!(
        line,
        "-o ProxyCommand=ssh -W %h:%p -o ControlPath=none -o 'ProxyCommand=ssh -W %%h:%%p -o ControlPath=none -- outer' -l root -- middle -- inner"
    );
}

#[test]
fn a_missing_or_circular_jump_host_is_an_error() {
    let mut document = ProfilesDocument::default();
    let lost = profile("inner", |s| s.jump_host = Some("gone".into()));
    let error = ssh_command(&document, &[], &document.resolve(&lost), None, &verify()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "inner: jump host \"gone\" not found in your config"
    );

    let a = document.write_profile(profile("a", |_| {}));
    let b = document.write_profile(profile("b", |s| s.jump_host = Some(a.clone())));
    let mut first = document.profile(&a).unwrap().clone();
    first.settings.jump_host = Some(b);
    document.write_profile(first.clone());
    let error =
        ssh_command(&document, &[], &document.resolve(&first), None, &verify()).unwrap_err();
    assert!(matches!(error, CommandError::JumpHostLoop { .. }));
}

#[test]
fn an_imported_host_is_named_by_its_alias_also_as_a_jump_host() {
    let imported = Profile {
        id: "openssh-config:x".into(),
        name: "box (.ssh/config)".into(),
        is_builtin: true,
        openssh_alias: Some("box".into()),
        ..Default::default()
    };
    let document = ProfilesDocument::default();
    let command = ssh_command(
        &document,
        &[],
        &document.resolve(&imported),
        Some("root".into()),
        &verify(),
    )
    .unwrap();
    assert_eq!(command.args, ["box"]);
    let target = profile("inner", |s| s.jump_host = Some("openssh-config:x".into()));
    let builtins = [imported];
    let command = ssh_command(
        &document,
        &builtins,
        &document.resolve(&target),
        None,
        &verify(),
    )
    .unwrap();
    assert_eq!(
        command.args.join(" "),
        "-o ProxyCommand=ssh -W %h:%p -o ControlPath=none box -- inner"
    );
}

#[test]
fn a_profile_without_a_host_cannot_connect_unless_a_command_stands_in() {
    let document = ProfilesDocument::default();
    let empty = profile("", |_| {});
    assert_eq!(
        ssh_command(&document, &[], &document.resolve(&empty), None, &verify()),
        Err(CommandError::NoHost)
    );
    let through = profile("", |s| s.proxy_command = Some("tunnel".into()));
    assert!(ssh_command(&document, &[], &document.resolve(&through), None, &verify()).is_ok());
}

#[test]
fn the_shell_line_sets_the_terminal_type_and_quotes_its_words() {
    let odd = profile("h", |s| {
        s.term = Some("vt100".into());
        s.proxy_command = Some("tunnel 'a b' %h".into());
    });
    let document = ProfilesDocument::default();
    let command = ssh_command(&document, &[], &document.resolve(&odd), None, &verify()).unwrap();
    assert_eq!(
        command.shell_line(),
        r#"TERM=vt100 ssh -o 'ProxyCommand=tunnel '\''a b'\'' %h' -- h"#
    );
}

#[test]
fn the_directory_to_change_to_is_quoted() {
    let mut settings = ResolvedSettings::default();
    assert_eq!(change_directory_line(&settings), None);
    settings.cwd = "/srv/my app".into();
    assert_eq!(
        change_directory_line(&settings).as_deref(),
        Some(" cd -- '/srv/my app'")
    );
}

#[test]
fn a_live_forward_is_named_as_on_the_command_line() {
    assert_eq!(
        forward_args(&ForwardedPort::default()),
        ["-L", "127.0.0.1:8000:127.0.0.1:80"]
    );
}

#[test]
fn after_login_the_scripts_the_directory_and_the_zmx_session_are_typed_in_that_order() {
    let mut settings = ResolvedSettings::default();
    assert_eq!(after_login_line(&settings), None);
    settings.scripts = vec![
        crate::profiles::LoginScript {
            send: "source env.sh\\n".into(),
            ..Default::default()
        },
        crate::profiles::LoginScript {
            expect: "$ ".into(),
            send: "later".into(),
            ..Default::default()
        },
    ];
    settings.cwd = "/srv/my app".into();
    settings.zmx_session = "main".into();
    assert_eq!(
        after_login_line(&settings).as_deref(),
        Some("source env.sh;  cd -- '/srv/my app'; zmx attach main")
    );
}

#[test]
fn the_shared_socket_is_named_after_the_profile_and_the_user() {
    let mut document = ProfilesDocument::default();
    let id = document.write_profile(Profile {
        name: "web".into(),
        ..Default::default()
    });
    let profile = document.resolve(document.profile(&id).unwrap());
    let path = control_path("~/.ssh/", &profile, Some("root"));
    assert!(path.starts_with("~/.ssh/zap-ng-"));
    assert_eq!(path.len(), "~/.ssh/zap-ng-".len() + 16);
    assert_eq!(path, control_path("~/.ssh", &profile, Some("root")));
    assert_ne!(path, control_path("~/.ssh", &profile, Some("deploy")));
    assert_ne!(path, control_path("~/.ssh", &profile, None));

    let quick = document.resolve(&crate::profiles::parse_quick_connect("me@host:2222").unwrap());
    let other = document.resolve(&crate::profiles::parse_quick_connect("me@host").unwrap());
    assert_ne!(
        control_path("~/.ssh", &quick, Some("me")),
        control_path("~/.ssh", &other, Some("me"))
    );
}

#[test]
fn the_user_is_asked_for_only_when_nothing_names_one() {
    let mut document = ProfilesDocument::default();
    let named = profile("h", |s| s.user = Some("me".into()));
    assert!(!asks_for_user(&document, &document.resolve(&named)));

    let unnamed = profile("h", |s| s.user = Some(String::new()));
    assert!(asks_for_user(&document, &document.resolve(&unnamed)));

    // ssh's own configuration says who logs in to an imported host.
    let mut imported = unnamed.clone();
    imported.openssh_alias = Some("h".into());
    assert!(!asks_for_user(&document, &document.resolve(&imported)));

    // A shared credential brings its user, unless it names none either.
    document.credentials.push(SharedCredential {
        id: "c".into(),
        username: "ops".into(),
        ..Default::default()
    });
    let shared = profile("h", |s| {
        s.user = Some(String::new());
        s.credential = Some("c".into());
    });
    assert!(!asks_for_user(&document, &document.resolve(&shared)));
    document.credentials[0].username.clear();
    assert!(asks_for_user(&document, &document.resolve(&shared)));
}

/// The options every SFTP invocation starts with.
const SFTP_FIRST: &str = "-o ForwardX11=no -o ForwardAgent=no -o ClearAllForwardings=yes \
    -o PermitLocalCommand=no -o RemoteCommand=none -o RequestTTY=no";

fn sftp_args_with(
    document: &ProfilesDocument,
    builtins: &[Profile],
    profile: &Profile,
    user: Option<&str>,
    options: &CommandOptions,
) -> String {
    let command = sftp_command(
        document,
        builtins,
        &document.resolve(profile),
        user.map(str::to_string),
        options,
    )
    .expect("a command");
    // The file transfer has no terminal: nothing is set for one.
    assert!(command.env.is_empty());
    command.args.join(" ")
}

#[test]
fn sftp_asks_for_the_subsystem_on_the_same_user_port_and_keys() {
    let keyed = profile("example.com", |s| {
        s.port = Some(2222);
        s.auth = Some(AuthMethod::PublicKey);
        s.private_keys = Some(vec!["file:///keys/%h_%r".into()]);
    });
    assert_eq!(
        sftp_args_with(
            &ProfilesDocument::default(),
            &[],
            &keyed,
            Some("root"),
            &verify()
        ),
        format!(
            "{SFTP_FIRST} -o PreferredAuthentications=publickey -i /keys/%h_%r -p 2222 -l root \
             -s -- example.com sftp"
        )
    );
}

#[test]
fn sftp_leaves_out_what_only_a_session_needs() {
    let rich = profile("h", |s| {
        s.x11 = Some(true);
        s.agent_forward = Some(true);
        s.forwarded_ports = Some(vec![ForwardedPort::default()]);
    });
    assert_eq!(
        sftp_args_with(&ProfilesDocument::default(), &[], &rich, None, &verify()),
        format!("{SFTP_FIRST} -s -- h sftp")
    );
}

#[test]
fn sftp_goes_over_the_connection_the_sessions_share() {
    let options = CommandOptions {
        control_path: Some("/run/zap/%C".into()),
        ..verify()
    };
    let document = ProfilesDocument::default();
    assert_eq!(
        sftp_args_with(&document, &[], &profile("h", |_| {}), None, &options),
        format!(
            "{SFTP_FIRST} -o ControlMaster=auto -o ControlPath=/run/zap/%C -o ControlPersist=5 \
             -s -- h sftp"
        )
    );
    let alone = profile("h", |s| s.reuse_session = Some(false));
    assert_eq!(
        sftp_args_with(&document, &[], &alone, None, &options),
        format!("{SFTP_FIRST} -s -- h sftp")
    );
}

#[test]
fn sftp_reaches_the_host_through_its_jump_host_or_proxy() {
    let mut document = ProfilesDocument::default();
    let bastion = document.write_profile(profile("bastion", |s| s.user = Some("jump".into())));
    let target = profile("inner", |s| s.jump_host = Some(bastion.clone()));
    assert_eq!(
        sftp_args_with(&document, &[], &target, Some("root"), &verify()),
        format!(
            "{SFTP_FIRST} -o ProxyCommand=ssh -W %h:%p -o ControlPath=none -l jump -- bastion \
             -l root -s -- inner sftp"
        )
    );

    let proxied = profile("inner", |s| {
        s.socks_proxy_host = Some("proxy.lan".into());
        s.socks_proxy_port = Some(1080);
    });
    let options = CommandOptions {
        proxy_helper: Some("/opt/zap-ng".into()),
        ..verify()
    };
    assert_eq!(
        sftp_args_with(&document, &[], &proxied, None, &options),
        format!(
            "{SFTP_FIRST} -o ProxyCommand=/opt/zap-ng ssh-proxy socks5 proxy.lan 1080 %h %p \
             -s -- inner sftp"
        )
    );
}

#[test]
fn sftp_names_an_imported_host_by_its_alias() {
    let imported = Profile {
        id: "openssh-config:x".into(),
        name: "box (.ssh/config)".into(),
        is_builtin: true,
        openssh_alias: Some("box".into()),
        ..Default::default()
    };
    assert_eq!(
        sftp_args_with(
            &ProfilesDocument::default(),
            &[],
            &imported,
            None,
            &verify()
        ),
        format!("{SFTP_FIRST} -s box sftp")
    );
}

#[test]
fn sftp_gives_a_typed_ssh_its_options_before_the_destination() {
    let typed = Profile {
        name: "web-1".into(),
        openssh_alias: Some("web-1".into()),
        ssh_options: ["-i", "/k", "-J", "bastion"].map(String::from).to_vec(),
        ..Default::default()
    };
    assert_eq!(
        sftp_args_with(&ProfilesDocument::default(), &[], &typed, None, &verify()),
        format!("{SFTP_FIRST} -s -i /k -J bastion web-1 sftp")
    );
}

#[test]
fn sftp_cannot_connect_without_a_host() {
    let document = ProfilesDocument::default();
    let nowhere = profile("", |_| {});
    assert_eq!(
        sftp_command(&document, &[], &document.resolve(&nowhere), None, &verify()),
        Err(CommandError::NoHost)
    );
}

#[test]
fn a_connection_made_again_attaches_to_the_zmx_session_it_was_in() {
    let settings = ResolvedSettings {
        cwd: "/srv".into(),
        zmx_session: "work".into(),
        ..Default::default()
    };
    assert_eq!(
        reattach_after_login_line(&settings, "me-build log", true),
        " cd -- /srv; ZMX_SESSION_PREFIX= zmx attach 'me-build log'"
    );
    assert_eq!(
        reattach_after_login_line(&settings, "dev", false),
        "ZMX_SESSION_PREFIX= zmx attach dev"
    );
}

#[test]
fn a_remote_command_runs_after_the_host_without_a_terminal() {
    let rich = profile("example.com", |s| {
        s.port = Some(2222);
        s.x11 = Some(true);
        s.forwarded_ports = Some(vec![ForwardedPort::default()]);
    });
    let document = ProfilesDocument::default();
    let command = remote_command(
        &document,
        &[],
        &document.resolve(&rich),
        Some("root".into()),
        &verify(),
        "zmx list",
    )
    .expect("a command");
    assert!(command.env.is_empty());
    assert_eq!(
        command.args.join(" "),
        format!("{SFTP_FIRST} -p 2222 -l root -- example.com zmx list")
    );
}

#[test]
fn a_remote_command_goes_over_the_connection_the_sessions_share() {
    let options = CommandOptions {
        control_path: Some("/run/zap/%C".into()),
        ..verify()
    };
    let document = ProfilesDocument::default();
    let command = remote_command(
        &document,
        &[],
        &document.resolve(&profile("h", |_| {})),
        None,
        &options,
        "true",
    )
    .expect("a command");
    assert_eq!(
        command.args.join(" "),
        format!(
            "{SFTP_FIRST} -o ControlMaster=auto -o ControlPath=/run/zap/%C -o ControlPersist=5 \
             -- h true"
        )
    );
}

#[test]
fn a_command_over_a_live_connection_never_connects_anew() {
    assert_eq!(
        control_command_args("/tmp/sock", "zmx list").join(" "),
        "-F /dev/null -S /tmp/sock -o ControlMaster=no -o BatchMode=yes -T zap-ng zmx list"
    );
}

/// The options every invocation that only forwards starts with.
const FORWARD_FIRST: &str = "-o ForwardX11=no -o ForwardAgent=no -o PermitLocalCommand=no \
    -o RemoteCommand=none -o RequestTTY=no -o ExitOnForwardFailure=yes -v -N \
    -o ControlPath=none";

fn forward_args_with(profile: &Profile, forwards: &[ForwardedPort]) -> String {
    let document = ProfilesDocument::default();
    forward_command(
        &document,
        &[],
        &document.resolve(profile),
        None,
        &verify(),
        forwards,
    )
    .expect("a command")
    .args
    .join(" ")
}

#[test]
fn a_forward_carries_its_ports_alone_on_a_connection_of_its_own() {
    let shared = profile("h", |s| {
        s.x11 = Some(true);
        s.agent_forward = Some(true);
        s.skip_banner = Some(true);
        s.reuse_session = Some(true);
        s.forwarded_ports = Some(vec![ForwardedPort {
            port: 9999,
            ..Default::default()
        }]);
    });
    let document = ProfilesDocument::default();
    let command = forward_command(
        &document,
        &[],
        &document.resolve(&shared),
        None,
        &CommandOptions {
            control_path: Some("/tmp/shared".into()),
            ..verify()
        },
        &[ForwardedPort::default()],
    )
    .expect("a command");
    assert_eq!(
        command.args.join(" "),
        format!(
            "{FORWARD_FIRST} -o ServerAliveInterval=15 -o ServerAliveCountMax=3 \
             -L 127.0.0.1:8000:127.0.0.1:80 -- h"
        )
    );
    assert!(command.env.is_empty());
}

#[test]
fn a_forward_checks_the_connection_as_the_profile_says() {
    let checked = profile("h", |s| {
        s.keepalive_interval = Some(30_000);
        s.keepalive_count_max = Some(5);
    });
    assert_eq!(
        forward_args_with(&checked, &[]),
        format!("{FORWARD_FIRST} -o ServerAliveInterval=30 -o ServerAliveCountMax=5 -- h")
    );
}

#[test]
fn a_forward_through_a_typed_destination_puts_the_ports_before_it() {
    let typed = Profile {
        name: "web-1".into(),
        openssh_alias: Some("web-1".into()),
        ssh_options: vec!["-J".into(), "bastion".into()],
        ..Default::default()
    };
    assert_eq!(
        forward_args_with(
            &typed,
            &[ForwardedPort {
                kind: ForwardType::Dynamic,
                host: "localhost".into(),
                port: 1080,
                ..Default::default()
            }]
        ),
        format!(
            "{FORWARD_FIRST} -J bastion -o ServerAliveInterval=15 -o ServerAliveCountMax=3 \
             -D localhost:1080 web-1"
        )
    );
}
