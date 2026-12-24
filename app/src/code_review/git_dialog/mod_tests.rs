// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn a_refusal_by_ssh_is_an_authentication_error_whatever_methods_it_lists() {
    for error in [
        "git@github.com: Permission denied (publickey).",
        "git@git.example.com: Permission denied (publickey,password).",
        "git@git.example.com: Permission denied (publickey,gssapi-with-mic,keyboard-interactive).",
    ] {
        assert_eq!(
            user_facing_git_error(error),
            crate::t!("code-review-git-error-auth"),
            "{error:?}"
        );
    }
}

#[test]
fn a_connection_that_timed_out_is_a_network_error_on_linux_and_macos() {
    for error in [
        "ssh: connect to host github.com port 22: Connection timed out",
        "ssh: connect to host github.com port 22: Operation timed out",
    ] {
        assert_eq!(
            user_facing_git_error(error),
            crate::t!("code-review-git-error-network"),
            "{error:?}"
        );
    }
}
