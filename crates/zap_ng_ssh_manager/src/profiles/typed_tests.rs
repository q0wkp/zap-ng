// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn parse(line: &str) -> Option<TypedSsh> {
    let tokens: Vec<String> = line.split_whitespace().map(str::to_string).collect();
    parse_typed_ssh(line, &tokens)
}

#[test]
fn reads_the_destination_user_and_port() {
    let typed = parse("ssh -p 2222 deploy@web-1").unwrap();
    assert_eq!(typed.destination, "deploy@web-1");
    assert_eq!(typed.host, "web-1");
    assert_eq!(typed.user.as_deref(), Some("deploy"));
    assert_eq!(typed.port, Some(2222));
    assert_eq!(typed.args, ["-p", "2222", "deploy@web-1"]);
    assert_eq!(typed.line, "ssh -p 2222 deploy@web-1");
}

#[test]
fn reads_values_joined_to_their_option_and_options_after_the_destination() {
    let typed = parse("ssh -vp2200 web-1 -lroot").unwrap();
    assert_eq!(typed.host, "web-1");
    assert_eq!(typed.port, Some(2200));
    assert_eq!(typed.user.as_deref(), Some("root"));
}

#[test]
fn skips_the_values_of_other_options() {
    let typed =
        parse("ssh -i ~/.ssh/id_ed25519 -J bastion -o ServerAliveInterval=30 web-1").unwrap();
    assert_eq!(typed.host, "web-1");
    assert_eq!(typed.user, None);
    assert_eq!(typed.port, None);
}

#[test]
fn reads_an_ssh_uri() {
    let typed = parse("ssh ssh://admin@[::1]:2022").unwrap();
    assert_eq!(typed.host, "::1");
    assert_eq!(typed.user.as_deref(), Some("admin"));
    assert_eq!(typed.port, Some(2022));
}

#[test]
fn takes_command_ssh_as_ssh() {
    assert_eq!(parse("command ssh web-1").unwrap().host, "web-1");
}

#[test]
fn refuses_what_is_no_session() {
    for line in [
        "ssh",
        "ssh -v",
        "ssh web-1 uptime",
        "ssh -T web-1 uptime",
        "ssh -W host:22 bastion",
        "ssh -fN web-1",
        "ssh -G web-1",
        "ssh -O check web-1",
        "ssh -s web-1 sftp",
        "ssh -p notaport web-1",
        "ssh -p",
        "ssh @web-1",
        "scp a web-1:b",
        "ssh-add",
    ] {
        assert_eq!(parse(line), None, "{line}");
    }
}

#[test]
fn tells_what_the_ssh_gives_the_user() {
    assert_eq!(parse("ssh web-1").unwrap().kind, TypedKind::Shell);
    let command = parse("ssh -t web-1 tmux attach").unwrap();
    assert_eq!(command.kind, TypedKind::Command);
    assert_eq!(command.remote_command, ["tmux", "attach"]);
    assert_eq!(command.destination, "web-1");
    assert_eq!(
        parse("ssh -N -L 8080:localhost:80 web-1").unwrap().kind,
        TypedKind::ForwardsOnly
    );
    assert_eq!(parse("ssh -T web-1").unwrap().kind, TypedKind::NoTerminal);
}

#[test]
fn takes_what_follows_the_destination_after_a_double_dash_as_its_command() {
    assert_eq!(parse("ssh -- web-1").unwrap().host, "web-1");
    assert_eq!(parse("ssh -- web-1 uptime"), None);
    let typed = parse("ssh -t -- web-1 htop").unwrap();
    assert_eq!(typed.remote_command, ["htop"]);
}

#[test]
fn keeps_the_options_apart_from_the_destination_and_the_command() {
    let typed = parse("ssh -i key -p2222 web-1 -l root -t htop -d 5").unwrap();
    assert_eq!(typed.options, ["-i", "key", "-p2222", "-l", "root", "-t"]);
    assert_eq!(typed.remote_command, ["htop", "-d", "5"]);
}

#[test]
fn another_connection_leaves_out_what_belongs_to_this_session_alone() {
    let typed = parse("ssh -tA -NL 8080:localhost:80 -R9000:x:90 -D 1080 -J bastion -p 2222 web-1")
        .unwrap();
    assert_eq!(
        typed.connection_args(),
        ["-A", "-J", "bastion", "-p", "2222", "web-1"]
    );
}

#[test]
fn its_profile_names_the_destination_with_the_options() {
    let profile = parse("ssh web-1").unwrap().profile();
    assert_eq!(profile.openssh_alias.as_deref(), Some("web-1"));
    assert!(profile.ssh_options.is_empty());
    assert!(profile.id.is_empty());
    let profile = parse("ssh -i ~/.ssh/work -l deploy -p 2222 -t web-1")
        .unwrap()
        .profile();
    assert_eq!(profile.openssh_alias.as_deref(), Some("web-1"));
    assert_eq!(
        profile.ssh_options,
        ["-i", "~/.ssh/work", "-l", "deploy", "-p", "2222"]
    );
    assert_eq!(profile.settings.user.as_deref(), Some("deploy"));
    assert_eq!(profile.settings.port, Some(2222));
}

#[test]
fn takes_off_what_the_warpify_wrapper_adds() {
    let args: Vec<String> = [
        "-o",
        "ControlMaster=yes",
        "-o",
        "ControlPath=/tmp/warp_ssh_1",
        "-o",
        "ServerAliveInterval=5",
        "-o",
        "ServerAliveCountMax=10",
        "-o",
        "ConnectTimeout=20",
        "-t",
        "-p",
        "2222",
        "web-1",
        "\nexport TERM_PROGRAM='WarpTerminal'\nexport WARP_IS_SSH='1'\n...",
    ]
    .map(str::to_string)
    .to_vec();
    assert_eq!(
        without_warpify_wrapper(&args),
        UnwrappedArgs {
            args: ["-p", "2222", "web-1"].map(str::to_string).to_vec(),
            control_path: Some("/tmp/warp_ssh_1".to_string()),
        }
    );
    // An ssh the wrapper did not run, whatever its options.
    let plain: Vec<String> = ["-o", "ControlPath=/tmp/mine", "-t", "web-1", "htop"]
        .map(str::to_string)
        .to_vec();
    assert_eq!(
        without_warpify_wrapper(&plain),
        UnwrappedArgs {
            args: plain.clone(),
            control_path: None,
        }
    );
}

#[test]
fn reads_where_ssh_g_says_it_connects() {
    let output = "user deploy\nhostname 10.0.0.5\nport 2222\nidentityfile ~/.ssh/id_rsa\n";
    assert_eq!(
        resolve_destination(output),
        ResolvedDestination {
            host: Some("10.0.0.5".to_string()),
            user: Some("deploy".to_string()),
            port: Some(2222),
        }
    );
}

#[test]
fn its_master_listens_at_the_socket_with_the_connection_arguments() {
    let typed = parse("ssh -t -p 2222 web-1 htop").unwrap();
    let args = master_args("/tmp/s", &typed.connection_args());
    assert_eq!(&args[..2], ["-f", "-N"]);
    assert!(args.contains(&"ControlMaster=yes".to_string()));
    assert!(args.contains(&"ControlPath=/tmp/s".to_string()));
    assert_eq!(&args[args.len() - 3..], ["-p", "2222", "web-1"]);
    // Ahead of the arguments of the tab's ssh: ssh keeps the first value it is given.
    let place = |option: &str| args.iter().position(|arg| arg == option);
    for option in ["ClearAllForwardings=yes", "PermitLocalCommand=no"] {
        assert!(place(option).expect(option) < place("-p").expect("the port"));
    }
}

#[test]
fn the_control_path_of_sshs_configuration_is_read_unless_it_names_none() {
    let printed = |line: &str| format!("host web-1\nuser me\n{line}port 22\n");
    assert_eq!(
        configured_control_path(&printed("controlpath /home/me/.ssh/cm-0a1b\n")).as_deref(),
        Some("/home/me/.ssh/cm-0a1b")
    );
    assert_eq!(
        configured_control_path(&printed("controlpath none\n")),
        None
    );
    assert_eq!(configured_control_path(&printed("")), None);
}

#[test]
fn a_typed_ssh_takes_the_ssh_managers_defaults_in_seconds() {
    // Tabby's defaults: a keepalive every 5 s, given up after 10, no connect timeout.
    assert_eq!(
        TypedSshTimeouts::of(&ResolvedSettings::default()),
        TypedSshTimeouts {
            keepalive_interval: 5,
            keepalive_count_max: 10,
            connect_timeout: 0,
        }
    );
    let defaults = ResolvedSettings {
        keepalive_interval: 400,
        keepalive_count_max: 3,
        ready_timeout: 2500,
        ..ResolvedSettings::default()
    };
    // Rounded to whole seconds, never down to none.
    assert_eq!(
        TypedSshTimeouts::of(&defaults),
        TypedSshTimeouts {
            keepalive_interval: 1,
            keepalive_count_max: 3,
            connect_timeout: 3,
        }
    );
    let none = ResolvedSettings {
        keepalive_interval: 0,
        ..ResolvedSettings::default()
    };
    assert_eq!(TypedSshTimeouts::of(&none).keepalive_interval, 0);
}

#[test]
fn the_wrapper_reads_the_defaults_from_its_environment() {
    let timeouts = TypedSshTimeouts {
        keepalive_interval: 5,
        keepalive_count_max: 10,
        connect_timeout: 0,
    };
    assert_eq!(
        timeouts.env(),
        [
            ("ZAP_NG_SSH_KEEPALIVE_INTERVAL", "5".to_string()),
            ("ZAP_NG_SSH_KEEPALIVE_COUNT", "10".to_string()),
            ("ZAP_NG_SSH_CONNECT_TIMEOUT", "0".to_string()),
        ]
    );
}
