// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

// The texts are those of OpenSSH 9.6p1.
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
