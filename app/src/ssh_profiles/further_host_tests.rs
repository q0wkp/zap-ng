// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use warp_core::SessionId;

use super::{ShellAtPrompt, Step, WayToFurtherHost};

/// The shell that the SSH session `login` logged in to, reached by a line and the SSH session
/// it ran in.
fn shell(login: u64, reached_by: Option<(&str, u64)>) -> ShellAtPrompt {
    ShellAtPrompt {
        login: SessionId::from(login),
        is_of_login: true,
        reached_by: reached_by.map(|(line, ran_in)| (line.to_string(), SessionId::from(ran_in))),
    }
}

fn way(lines: &[&str]) -> WayToFurtherHost {
    WayToFurtherHost::new(
        lines.iter().map(|line| line.to_string()).collect(),
        "dev".to_string(),
    )
}

fn run(line: &str) -> Step {
    Step::Run(line.to_string())
}

#[test]
fn each_line_runs_in_the_shell_the_one_before_logged_in_to() {
    let mut way = way(&["ssh db", "ssh cache"]);
    assert_eq!(way.next_step(&shell(1, None)), run("ssh db"));
    // The first host's prompt is looked at again before the second host's shell is there.
    assert_eq!(way.next_step(&shell(1, None)), Step::Wait);
    // The block of an `ssh` ends when its shell takes the terminal over.
    way.command_ended("ssh db");
    assert_eq!(
        way.next_step(&shell(2, Some(("ssh db", 1)))),
        run("ssh cache")
    );
    way.command_ended("ssh cache");
    let Step::Attach(line) = way.next_step(&shell(3, Some(("ssh cache", 2)))) else {
        panic!("the last host's shell attaches");
    };
    assert!(
        line.contains("zmx attach") && line.contains("dev"),
        "{line}"
    );
}

#[test]
fn an_ssh_that_ended_without_a_shell_ends_the_way() {
    let mut way = way(&["ssh db"]);
    assert_eq!(way.next_step(&shell(1, None)), run("ssh db"));
    way.command_ended("ls");
    assert_eq!(way.next_step(&shell(1, None)), Step::Wait);
    way.command_ended(" ssh db ");
    assert_eq!(way.next_step(&shell(1, None)), Step::GiveUp);
}

#[test]
fn nothing_runs_in_a_shell_the_way_does_not_lead_through() {
    // Another user's, or a container's, on the first host.
    let mut way = way(&["ssh db"]);
    let root = ShellAtPrompt {
        is_of_login: false,
        ..shell(1, None)
    };
    assert_eq!(way.next_step(&root), Step::Wait);
    // A host the user went to by a line of their own, before the way began and during it.
    assert_eq!(way.next_step(&shell(9, Some(("ssh other", 1)))), Step::Wait);
    assert_eq!(way.next_step(&shell(1, None)), run("ssh db"));
    assert_eq!(way.next_step(&shell(9, Some(("ssh other", 1)))), Step::Wait);
    // The same line, run in another host's shell.
    assert_eq!(way.next_step(&shell(9, Some(("ssh db", 8)))), Step::Wait);
}
