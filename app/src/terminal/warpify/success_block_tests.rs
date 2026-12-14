// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::switches_user;

#[test]
fn commands_that_enter_a_shell_of_another_user() {
    for command in [
        "sudo -s",
        "sudo -i",
        "su",
        "su - deploy",
        "/usr/bin/sudo -s",
        "doas -s",
    ] {
        assert!(switches_user(command), "{command}");
    }
    for command in [
        "zsh",
        "bash -l",
        "docker exec -it box bash",
        "sudoedit x",
        "",
    ] {
        assert!(!switches_user(command), "{command}");
    }
}
