// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn ssh_gcloud_ssh_parsing() {
    assert!(parse_interactive_ssh_command("gcloud").is_none());
    assert!(parse_interactive_ssh_command("gcloud compute").is_none());
    assert!(parse_interactive_ssh_command("gcloud compute ss").is_none());
    assert!(parse_interactive_ssh_command("gcloud compute ssh").is_none());
    assert!(parse_interactive_ssh_command("command gcloud compute ssh").is_none());

    assert!(
        parse_interactive_ssh_command("command gcloud compute ssh --zone us-west1-a").is_some()
    );
    assert!(parse_interactive_ssh_command("gcloud compute ssh --zone us-west1-a").is_some());
    assert!(
        parse_interactive_ssh_command("gcloud compute ssh --zone us-west1-a my-instance").is_some()
    );
    assert!(
        parse_interactive_ssh_command(
            "gcloud compute ssh --zone us-west1-a my-instance --project my-project"
        )
        .is_some()
    );
}

#[test]
fn ssh_elastic_beanstalk_parsing() {
    assert!(parse_interactive_ssh_command("eb").is_none());
    assert!(parse_interactive_ssh_command("eb ss").is_none());
    assert!(parse_interactive_ssh_command("eb ssh").is_none());
    assert!(parse_interactive_ssh_command("command eb ssh").is_none());

    assert!(parse_interactive_ssh_command("command eb ssh --profile my-profile").is_some());
    assert!(parse_interactive_ssh_command("eb ssh --profile my-profile").is_some());
    assert!(parse_interactive_ssh_command("eb ssh --profile my-profile my-env").is_some());
}

#[test]
fn ssh_digital_ocean_droplet_parsing() {
    assert!(parse_interactive_ssh_command("doctl").is_none());
    assert!(parse_interactive_ssh_command("doctl compute").is_none());
    assert!(parse_interactive_ssh_command("doctl compute ss").is_none());
    assert!(parse_interactive_ssh_command("doctl compute ssh").is_none());
    assert!(parse_interactive_ssh_command("command doctl compute ssh").is_none());

    assert!(parse_interactive_ssh_command("command doctl compute ssh --region nyc1").is_some());
    assert!(parse_interactive_ssh_command("doctl compute ssh --region nyc1").is_some());
    assert!(parse_interactive_ssh_command("doctl compute ssh --region nyc1 my-droplet").is_some());
}

/// Verifies that commands resulting from shell alias expansion are correctly
/// detected as interactive SSH commands. When a user types an alias (e.g.
/// `myssh`), the terminal view expands it to the alias value before passing
/// it to `parse_interactive_ssh_command`. These tests cover representative
/// expanded forms.
#[test]
fn ssh_alias_expanded_commands() {
    // Simple alias: alias myssh='ssh user@host'
    assert_eq!(
        parse_interactive_ssh_command("ssh user@host").unwrap().host,
        Some("user@host".to_string())
    );

    // Alias with key and user: alias company1='ssh -i /path/to/key user@server'
    assert_eq!(
        parse_interactive_ssh_command("ssh -i /path/to/key user@server")
            .unwrap()
            .host,
        Some("user@server".to_string())
    );

    // Alias with extra args appended by the user: alias myssh='ssh -i key'
    // then the user types `myssh user@host` which expands to `ssh -i key user@host`
    assert_eq!(
        parse_interactive_ssh_command("ssh -i key user@host")
            .unwrap()
            .host,
        Some("user@host".to_string())
    );

    // Alias that isn't SSH should not match
    assert!(parse_interactive_ssh_command("ls -la").is_none());
}

#[test]
fn ssh_interactive_shell_parsing() {
    assert!(parse_interactive_ssh_command("").is_none());
    assert!(parse_interactive_ssh_command("ls").is_none());
    assert!(parse_interactive_ssh_command("ssh-add-key").is_none());

    // Basic interactive command
    assert!(
        parse_interactive_ssh_command("ssh localhost").unwrap().host
            == Some("localhost".to_string())
    );
    assert!(
        parse_interactive_ssh_command("command ssh localhost")
            .unwrap()
            .host
            == Some("localhost".to_string())
    );
    assert!(
        parse_interactive_ssh_command("ssh root@127.14.80.1 -p 2222")
            .unwrap()
            .host
            == Some("root@127.14.80.1".to_string())
    );
    assert!(
        parse_interactive_ssh_command("ssh -4vw root@127.14.80.1 -p 2222")
            .unwrap()
            .host
            == Some("root@127.14.80.1".to_string())
    );

    // Commands with -T or -W, which are non-interactive
    assert!(parse_interactive_ssh_command("ssh -T user@host").is_none());
    assert!(parse_interactive_ssh_command("ssh -v user@host -W localhost:22").is_none());
    assert!(parse_interactive_ssh_command("ssh -o IdentityFile=/etc/file -T user@host").is_none());

    // Commands with multiple positional arguments, implying non-interactive
    assert!(parse_interactive_ssh_command("ssh user@host ls").is_none());
    assert!(parse_interactive_ssh_command("ssh user@host echo 'Hello, World!'").is_none());

    // Weird spacing and shell characters shouldn't matter
    assert!(
        parse_interactive_ssh_command("ssh     user@host")
            .unwrap()
            .host
            == Some("user@host".to_string())
    );
    assert!(
        parse_interactive_ssh_command("ssh -4 -- localhost")
            .unwrap()
            .host
            == Some("localhost".to_string())
    );
}

#[test]
fn replayable_ssh_command_keeps_plain_ssh_verbatim() {
    assert_eq!(replayable_ssh_command("ssh host"), Some("ssh host"));
    assert_eq!(
        replayable_ssh_command("  ssh -p 2222 -i ~/.ssh/id_work user@host  "),
        Some("ssh -p 2222 -i ~/.ssh/id_work user@host")
    );
    assert_eq!(
        replayable_ssh_command("ssh -J bastion -o 'ProxyCommand=nc %h %p' host"),
        Some("ssh -J bastion -o 'ProxyCommand=nc %h %p' host")
    );
    assert_eq!(
        replayable_ssh_command("command ssh host"),
        Some("command ssh host")
    );
}

#[test]
fn replayable_ssh_command_rejects_other_commands() {
    // Not a literal ssh.
    assert!(replayable_ssh_command("gcloud compute ssh --zone us-west1-a vm").is_none());
    assert!(replayable_ssh_command("sshpass -p secret ssh host").is_none());
    assert!(replayable_ssh_command("FOO=1 ssh host").is_none());
    assert!(replayable_ssh_command("s host").is_none());
    // Not an interactive session with a destination.
    assert!(replayable_ssh_command("ssh").is_none());
    assert!(replayable_ssh_command("ssh -v").is_none());
    assert!(replayable_ssh_command("ssh host uptime").is_none());
    assert!(replayable_ssh_command("ssh -T host").is_none());
}

#[test]
fn replayable_ssh_command_rejects_shell_syntax() {
    for command in [
        "ssh host; rm -rf ~",
        "ssh host && echo done",
        "ssh host | tee log",
        "ssh host > log",
        "ssh $HOST",
        "ssh `pick-host`",
        "ssh $(pick-host)",
        "ssh host{1,2}",
        "ssh web*",
        "ssh !!",
        "ssh host\nrm -rf ~",
        "ssh host\u{7}",
    ] {
        assert!(replayable_ssh_command(command).is_none(), "{command:?}");
    }
}

#[test]
fn ssh_remarks_while_connecting_are_no_finished_login() {
    for output in [
        "Warning: Permanently added 'web' (ED25519) to the list of known hosts.",
        "** WARNING: connection is not using a post-quantum key exchange algorithm.\n** This session may be vulnerable to \"store now, decrypt later\" attacks.\n** The server may need to be upgraded. See https://openssh.com/pq.html",
        "Enter PIN and confirm user presence for ED25519-SK key SHA256:abc: ",
        "Confirm user presence for key ED25519-SK SHA256:abc",
    ] {
        assert!(
            matches!(check_ssh_login_state(output), SshLoginState::Authenticating),
            "{output:?}"
        );
    }
    assert!(matches!(
        check_ssh_login_state("** The server may need to be upgraded.\nWelcome"),
        SshLoginState::NonSshOutput
    ));
}
