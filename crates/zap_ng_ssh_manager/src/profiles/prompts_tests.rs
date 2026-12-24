// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

// The texts are those of OpenSSH 9.6p1, and of 10.5p1 where a name says so.
const UNKNOWN_HOST: &str = "The authenticity of host 'web.example.com (10.0.0.7)' can't be established.\nED25519 key fingerprint is SHA256:mVPwvezndPv/ARoIadVY98vAC0g+P/5633yTC4d/wXE.\nThis key is not known by any other names.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";

const CHANGED: &str = "@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\r\n@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\r\n@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\r\nIT IS POSSIBLE THAT SOMEONE IS DOING SOMETHING NASTY!\r\nSomeone could be eavesdropping on you right now (man-in-the-middle attack)!\r\nIt is also possible that a host key has just been changed.\r\nThe fingerprint for the ED25519 key sent by the remote host is\r\nSHA256:mVPwvezndPv/ARoIadVY98vAC0g+P/5633yTC4d/wXE.\r\nPlease contact your system administrator.\r\nAdd correct host key in /home/me/.ssh/known_hosts to get rid of this message.\r\nOffending ECDSA key in /home/me/.ssh/known_hosts:12\r\n  remove with:\r\n  ssh-keygen -f \"/home/me/.ssh/known_hosts\" -R \"[web.example.com]:2222\"\r\nHost key for [web.example.com]:2222 has changed and you have requested strict checking.\r\nHost key verification failed.\r\n";

#[test]
fn an_unknown_host_is_a_host_key_question() {
    assert_eq!(
        parse_prompt(UNKNOWN_HOST, true),
        SshPrompt::HostKey {
            host: "web.example.com".into(),
            key_type: "ED25519".into(),
            fingerprint: "SHA256:mVPwvezndPv/ARoIadVY98vAC0g+P/5633yTC4d/wXE".into(),
        }
    );
}

/// Since OpenSSH 10.1: a colon before the fingerprint and no full stop after it.
const UNKNOWN_HOST_10_5: &str = "The authenticity of host '[127.0.0.1]:56199 ([127.0.0.1]:56199)' can't be established.\nED25519 key fingerprint is: SHA256:mVPwvezndPv/ARoIadVY98vAC0g+P/5633yTC4d/wXE\nThis key is not known by any other names.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";

#[test]
fn an_unknown_host_is_a_host_key_question_in_the_wording_of_openssh_10() {
    // ssh asks it without saying that it wants yes or no.
    for confirm in [false, true] {
        assert_eq!(
            parse_prompt(UNKNOWN_HOST_10_5, confirm),
            SshPrompt::HostKey {
                host: "[127.0.0.1]:56199".into(),
                key_type: "ED25519".into(),
                fingerprint: "SHA256:mVPwvezndPv/ARoIadVY98vAC0g+P/5633yTC4d/wXE".into(),
            }
        );
    }
}

#[test]
fn an_unknown_key_of_a_host_with_other_keys_is_a_host_key_question() {
    for (is, end) in [("is", "."), ("is:", "")] {
        let text = format!(
            "The authenticity of host 'web (10.0.0.7)' can't be established\nbut keys of different type are already known for this host.\nMLDSA44-ED25519 key fingerprint {is} SHA256:abc{end}\nNo matching host key fingerprint found in DNS.\nThis key is not known by any other names.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? "
        );
        assert_eq!(
            parse_prompt(&text, false),
            SshPrompt::HostKey {
                host: "web".into(),
                key_type: "MLDSA44-ED25519".into(),
                fingerprint: "SHA256:abc".into(),
            },
            "{text:?}"
        );
    }
}

#[test]
fn a_host_key_question_in_unknown_words_is_answered_with_yes_or_no() {
    for text in [
        "Warning: the ED25519 host key for 'web' differs from the key for the IP address '10.0.0.7'\nOffending key for IP in /home/me/.ssh/known_hosts:3\nAre you sure you want to continue connecting (yes/no)?",
        "The host 'web' is new, with the key SHA256:abc\nDo you want to continue connecting (yes/no/[fingerprint])?",
    ] {
        assert_eq!(
            parse_prompt(text, false),
            SshPrompt::Confirm { text: text.into() }
        );
    }
}

#[test]
fn a_password_question_names_user_and_host() {
    assert_eq!(
        parse_prompt("deploy@web.example.com's password: ", false),
        SshPrompt::Password {
            user: "deploy".into(),
            host: "web.example.com".into(),
        }
    );
    assert_eq!(
        parse_prompt("me@corp@10.0.0.7's password:", false),
        SshPrompt::Password {
            user: "me@corp".into(),
            host: "10.0.0.7".into(),
        }
    );
}

#[test]
fn a_passphrase_question_names_the_key() {
    assert_eq!(
        parse_prompt(
            "Enter passphrase for key '/home/me/.ssh/id_ed25519': ",
            false
        ),
        SshPrompt::Passphrase {
            key: "/home/me/.ssh/id_ed25519".into(),
        }
    );
}

#[test]
fn a_passphrase_question_of_ssh_add_names_the_key() {
    for text in [
        "Enter passphrase for /home/me/.ssh/id_ed25519: ",
        "Enter passphrase for /home/me/.ssh/id_ed25519 (will confirm each use): ",
        "Bad passphrase, try again for /home/me/.ssh/id_ed25519: ",
        "Bad passphrase, try again for /home/me/.ssh/id_ed25519 (will confirm each use): ",
    ] {
        assert_eq!(
            parse_prompt(text, false),
            SshPrompt::Passphrase {
                key: "/home/me/.ssh/id_ed25519".into(),
            },
            "{text:?}"
        );
    }
}

#[test]
fn a_security_key_s_pin_is_passed_on_as_it_is() {
    for text in [
        "Enter PIN for ED25519-SK key SHA256:abc:",
        "Enter PIN and confirm user presence for ED25519-SK key SHA256:abc:",
    ] {
        assert_eq!(
            parse_prompt(text, false),
            SshPrompt::Other { text: text.into() }
        );
    }
}

#[test]
fn other_questions_are_passed_on_as_they_are() {
    assert_eq!(
        parse_prompt("Verification code: ", false),
        SshPrompt::Other {
            text: "Verification code:".into(),
        }
    );
    assert_eq!(
        parse_prompt("Allow use of key id_ed25519?", true),
        SshPrompt::Confirm {
            text: "Allow use of key id_ed25519?".into(),
        }
    );
}

#[test]
fn a_question_worded_with_password_counts_as_one() {
    assert!(asks_for_password("Password: "));
    assert!(asks_for_password("(deploy@web) Password for deploy:"));
    assert!(!asks_for_password("Verification code: "));
}

#[test]
fn a_changed_host_key_is_read_from_the_refusal() {
    assert_eq!(
        parse_changed_host_key(CHANGED),
        Some(ChangedHostKey {
            host: "[web.example.com]:2222".into(),
            key_type: "ED25519".into(),
            fingerprint: "SHA256:mVPwvezndPv/ARoIadVY98vAC0g+P/5633yTC4d/wXE".into(),
            known_hosts_file: "/home/me/.ssh/known_hosts".into(),
            line: 12,
        })
    );
    // The colon OpenSSH 10.1 put before the fingerprint in the other question.
    let with_colon = CHANGED.replace("remote host is\r\n", "remote host is:\r\n");
    assert_ne!(with_colon, CHANGED);
    assert_eq!(
        parse_changed_host_key(&with_colon),
        parse_changed_host_key(CHANGED)
    );
    assert_eq!(
        parse_changed_host_key("Host key verification failed.\n"),
        None
    );
}

#[test]
fn a_rejection_is_recognised() {
    assert!(authentication_was_rejected(
        "deploy@web: Permission denied (publickey,password).\r\n"
    ));
    assert!(authentication_was_rejected(
        "Received disconnect from 10.0.0.7 port 22:2: Too many authentication failures\n"
    ));
    assert!(!authentication_was_rejected(
        "Permission denied, please try again.\n"
    ));
    assert!(!authentication_was_rejected("Last login: today\n"));
}

#[test]
fn remarks_made_while_connecting_are_told_from_failures() {
    for line in [
        "** WARNING: connection is not using a post-quantum key exchange algorithm.\r",
        "** This session may be vulnerable to \"store now, decrypt later\" attacks.",
        "** The server may need to be upgraded. See https://openssh.com/pq.html",
        "WARNING: rekeyed connection is not using a post-quantum key exchange algorithm: \"curve25519-sha256\"",
        "Warning: Permanently added 'web' (ED25519) to the list of known hosts.",
        "Warning: this server does not support rekeying.",
        "This session will eventually fail",
    ] {
        assert!(is_connection_remark(line), "{line:?}");
    }
    for line in [
        "ssh: connect to host web port 22: Connection refused",
        "deploy@web: Permission denied (publickey).",
        "Warning: Identity file /home/me/key not accessible: No such file or directory.",
        "",
    ] {
        assert!(!is_connection_remark(line), "{line:?}");
    }
}

#[test]
fn a_security_key_is_waited_for_until_it_is_touched() {
    let asked = "Confirm user presence for key ED25519-SK SHA256:abc\r\n";
    assert!(waits_for_security_key(asked));
    assert!(!waits_for_security_key(&format!(
        "{asked}User presence confirmed\r\n"
    )));
    assert!(!waits_for_security_key(""));
}

#[test]
fn a_saved_password_answers_once_and_then_the_user_is_asked() {
    let mut prompts = PasswordPrompts::default();
    assert_eq!(
        prompts.next(Some("s3cret".into())),
        PasswordAnswer::UseSaved("s3cret".into())
    );
    assert_eq!(
        prompts.next(Some("s3cret".into())),
        PasswordAnswer::Ask {
            prefill: Some("s3cret".into()),
        }
    );
    assert_eq!(
        PasswordPrompts::default().next(None),
        PasswordAnswer::Ask { prefill: None }
    );
}

#[test]
fn a_typed_ssh_asks_for_the_password_of_its_user_and_host() {
    let hosts = ["web-1", "web.lan"];
    for output in [
        "deploy@web-1's password: ",
        "Warning: Permanently added 'web.lan' (ED25519) to the list of known hosts.\r\ndeploy@WEB.lan's password: ",
        "(deploy@web.lan) Password: ",
    ] {
        assert!(
            typed_password_question(output, "deploy", &hosts),
            "{output:?}"
        );
    }
}

#[test]
fn a_typed_ssh_is_not_answered_for_another_question() {
    let hosts = ["web-1"];
    for output in [
        "root@web-1's password: ",
        "deploy@jump's password: ",
        "Enter passphrase for key '/home/deploy/.ssh/id_ed25519': ",
        "deploy@web-1's password: \r\nPermission denied, please try again.\r\n",
        "Are you sure you want to continue connecting (yes/no/[fingerprint])? ",
        "Password: ",
    ] {
        assert!(
            !typed_password_question(output, "deploy", &hosts),
            "{output:?}"
        );
    }
}

const HOST_KEY_QUESTION: &str = "\rThe authenticity of host '[127.0.0.1]:42231 \
    ([127.0.0.1]:42231)' can't be established.\r\nED25519 key fingerprint is \
    SHA256:Dwdf0RCHLC30pZcCTJBEI6zHSBkO8xiVBnRaby/DYzY.\r\nThis key is not known by any other \
    names.\r\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";

#[test]
fn a_login_question_waits_until_its_line_ends() {
    // As OpenSSH 9.6 writes them to a terminal.
    for question in [
        HOST_KEY_QUESTION,
        "\rEnter passphrase for key '/home/me/.ssh/id_ed25519': ",
        "\rme@web.lan's password: ",
        "\r(me@web.lan) Verification code: ",
    ] {
        assert_eq!(login_output(question), LoginOutput::Asking, "{question:?}");
        assert_eq!(
            login_output(&format!("{question}\r\n")),
            LoginOutput::Answered,
            "{question:?}"
        );
        // The next question, after an answer that was not accepted.
        assert_eq!(
            login_output(&format!("{question}\r\n{question}")),
            LoginOutput::Asking,
            "{question:?}"
        );
    }
    // An answer that is shown while it is typed.
    for typed in [
        format!("{HOST_KEY_QUESTION}ye"),
        format!("{HOST_KEY_QUESTION}maybe\r\n\rPlease type 'yes', 'no' or the fingerprint: ye"),
        "\r(me@web.lan) Verification code: 12".to_string(),
    ] {
        assert_eq!(login_output(&typed), LoginOutput::Asking, "{typed:?}");
    }
}

#[test]
fn what_ssh_says_of_the_login_may_be_followed_by_more() {
    let accepted = format!(
        "{HOST_KEY_QUESTION}yes\r\nWarning: Permanently added '[127.0.0.1]:42231' (ED25519) to \
         the list of known hosts.\r\r\n"
    );
    assert_eq!(login_output(&accepted), LoginOutput::Answered);
    assert_eq!(
        login_output("me@web.lan's password: \r\nPermission denied, please try again.\r\n"),
        LoginOutput::Answered
    );
    let touch = "Confirm user presence for key ED25519-SK SHA256:abc\r\n";
    assert_eq!(login_output(touch), LoginOutput::Asking);
    assert_eq!(
        login_output(&format!("{touch}User presence confirmed\r\n")),
        LoginOutput::Answered
    );
}

#[test]
fn an_ssh_that_asked_nothing_is_quiet() {
    assert_eq!(login_output(""), LoginOutput::Quiet);
    assert_eq!(login_output("Welcome to web.\r\n"), LoginOutput::Quiet);
    // What the remote shell prints is no question of ssh's any more.
    assert_eq!(
        login_output("me@web.lan's password: \r\nLast login: today\r\nls\r\n"),
        LoginOutput::Quiet
    );
}
