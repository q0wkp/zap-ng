// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn parse(line: &str) -> Option<ForwardingSsh> {
    // The lines here hold no quotes.
    let tokens: Vec<String> = line.split_whitespace().map(str::to_string).collect();
    parse_forwarding_ssh(line, &tokens)
}

fn local(host: &str, port: u16, target: &str, target_port: u16) -> ForwardedPort {
    ForwardedPort {
        kind: ForwardType::Local,
        host: host.into(),
        port,
        target_address: target.into(),
        target_port,
        description: String::new(),
    }
}

#[test]
fn takes_an_ssh_that_only_forwards() {
    let forwarding = parse("ssh -N -L 8080:localhost:80 web-1").expect("a forward");
    assert_eq!(
        forwarding.ports,
        [local("localhost", 8080, "localhost", 80)]
    );
    assert_eq!(forwarding.ssh.destination, "web-1");
}

#[test]
fn takes_one_sent_to_the_background_too() {
    for line in [
        "ssh -f -N -D 1080 web-1",
        "ssh -fN -D 1080 web-1",
        "ssh -NfD1080 web-1",
    ] {
        let forwarding = parse(line).unwrap_or_else(|| panic!("{line} forwards"));
        assert_eq!(forwarding.ports.len(), 1, "{line}");
        assert_eq!(forwarding.ports[0].kind, ForwardType::Dynamic, "{line}");
        assert_eq!(forwarding.ports[0].port, 1080, "{line}");
    }
}

#[test]
fn leaves_alone_what_does_more_or_less_than_forward() {
    for line in [
        // A session that also forwards stays the terminal's.
        "ssh -L 8080:localhost:80 web-1",
        // No forward at all.
        "ssh -N web-1",
        // A remote command.
        "ssh -f web-1 sleep 60",
        // A forward of standard input and output.
        "ssh -N -W host:22 web-1",
        // A Unix socket, and a remote SOCKS proxy.
        "ssh -N -L /tmp/a.sock:localhost:80 web-1",
        "ssh -N -R 1080 web-1",
        "ls -N -L 1:a:2 x",
    ] {
        assert_eq!(parse(line), None, "{line}");
    }
}

#[test]
fn reads_every_form_of_a_forward() {
    assert_eq!(
        parse_forward_spec(ForwardType::Local, "127.0.0.1:8080:db:5432"),
        Some(local("127.0.0.1", 8080, "db", 5432))
    );
    assert_eq!(
        parse_forward_spec(ForwardType::Local, "[::1]:8080:[fe80::1]:80"),
        Some(local("::1", 8080, "fe80::1", 80))
    );
    // An empty address listens on every interface.
    assert_eq!(
        parse_forward_spec(ForwardType::Local, ":8080:db:5432"),
        Some(local("*", 8080, "db", 5432))
    );
    assert_eq!(
        parse_forward_spec(ForwardType::Remote, "9000:localhost:3000").map(|port| port.kind),
        Some(ForwardType::Remote)
    );
    assert_eq!(parse_forward_spec(ForwardType::Local, "8080:db"), None);
    assert_eq!(parse_forward_spec(ForwardType::Local, "0:db:1"), None);
    assert_eq!(parse_forward_spec(ForwardType::Dynamic, "x"), None);
}

#[test]
fn keeps_the_connection_options_and_drops_what_belongs_to_the_one_session() {
    let forwarding =
        parse("ssh -fN -i ~/.ssh/work -J bastion -L 8080:localhost:80 -p 2222 deploy@web-1")
            .expect("a forward");
    let forward = forwarding.app_forward("f1".into());
    assert_eq!(
        forward.host,
        ForwardHost::Command {
            options: ["-i", "~/.ssh/work", "-J", "bastion", "-p", "2222"]
                .map(str::to_string)
                .to_vec(),
            destination: "deploy@web-1".into(),
        }
    );
    let profile = forward
        .profile(&ProfilesDocument::default(), &[])
        .expect("a profile");
    assert_eq!(profile.openssh_alias.as_deref(), Some("deploy@web-1"));
    assert_eq!(
        forward.title("web-1"),
        "-L 8080:localhost:80 \u{2192} web-1"
    );
}

#[test]
fn a_stored_profile_that_is_gone_gives_none() {
    let forward = AppForward {
        id: "f1".into(),
        host: ForwardHost::Profile { id: "gone".into() },
        ports: Vec::new(),
    };
    assert_eq!(forward.profile(&ProfilesDocument::default(), &[]), None);
}

#[test]
fn tells_what_ssh_says() {
    assert_eq!(
        classify_forward_line("debug1: Entering interactive session."),
        ForwardLine::Established
    );
    assert_eq!(
        classify_forward_line("bind [127.0.0.1]:8080: Address already in use"),
        ForwardLine::ForwardFailed("bind [127.0.0.1]:8080: Address already in use".into())
    );
    assert_eq!(
        classify_forward_line("Error: remote port forwarding failed for listen port 9000"),
        ForwardLine::ForwardFailed(
            "Error: remote port forwarding failed for listen port 9000".into()
        )
    );
    assert_eq!(
        classify_forward_line("ssh: connect to host web-1 port 22: Connection refused\r"),
        ForwardLine::Message("ssh: connect to host web-1 port 22: Connection refused".into())
    );
    assert_eq!(
        classify_forward_line("debug1: Reading configuration data /etc/ssh/ssh_config"),
        ForwardLine::Debug
    );
    assert_eq!(
        classify_forward_line("Warning: Permanently added 'web-1' (ED25519) to the list"),
        ForwardLine::Debug
    );
    // OpenSSH 10.1 and later say so on every connection to an older server.
    assert_eq!(
        classify_forward_line(
            "** The server may need to be upgraded. See https://openssh.com/pq.html\r"
        ),
        ForwardLine::Debug
    );
    assert_eq!(
        classify_forward_line("Could not request remote forwarding."),
        ForwardLine::ForwardFailed("Could not request remote forwarding.".into())
    );
}

#[test]
fn waits_longer_each_time_up_to_a_minute() {
    let delays: Vec<u64> = (1..=9).map(|n| reconnect_delay(n).as_secs()).collect();
    assert_eq!(delays, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
}

#[test]
fn decides_what_follows_the_end_of_ssh() {
    let reconnecting = ForwardStatus::Reconnecting {
        attempt: 3,
        delay: Duration::from_secs(4),
    };
    assert_eq!(
        after_exit(&ForwardStatus::Up, true, None, None),
        AfterExit::Stop
    );
    assert_eq!(
        after_exit(&ForwardStatus::Up, false, None, None),
        AfterExit::Reconnect(1)
    );
    assert_eq!(
        after_exit(&reconnecting, false, None, Some("Connection refused")),
        AfterExit::Reconnect(4)
    );
    // A port that is taken stays taken: no point trying again.
    assert_eq!(
        after_exit(
            &ForwardStatus::Up,
            false,
            Some("Address already in use"),
            None
        ),
        AfterExit::Fail("Address already in use".into())
    );
    assert_eq!(
        after_exit(
            &ForwardStatus::Connecting,
            false,
            None,
            Some("Permission denied (publickey).")
        ),
        AfterExit::Fail("Permission denied (publickey).".into())
    );
}

#[test]
fn keeps_the_forwards_in_a_file() {
    let directory = tempfile::tempdir().expect("a directory");
    let path = directory.path().join(APP_FORWARDS_FILE_NAME);
    assert_eq!(
        load_app_forwards(&path).expect("no file reads"),
        Default::default()
    );
    let file = AppForwardsFile {
        forwards: vec![
            AppForward {
                id: "a".into(),
                host: ForwardHost::Profile { id: "p1".into() },
                ports: vec![local("localhost", 8080, "db", 5432)],
            },
            parse("ssh -N -J bastion -D 1080 web-1")
                .expect("a forward")
                .app_forward("b".into()),
        ],
    };
    save_app_forwards(&path, &file).expect("written");
    assert_eq!(load_app_forwards(&path).expect("read back"), file);
}
