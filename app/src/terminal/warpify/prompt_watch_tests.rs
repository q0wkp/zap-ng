use std::time::Duration;

use warp_terminal::shell::ShellType;

use super::{CursorLine, LOOK_INTERVAL, ShellPromptWatch, Step};

const SECOND: Duration = Duration::from_secs(1);

fn line(before_cursor: &str) -> CursorLine {
    CursorLine {
        row: 3,
        before_cursor: before_cursor.to_owned(),
    }
}

/// Looks at `screen` for a minute, and says when the script is typed.
fn typed_at(
    watch: &mut ShellPromptWatch,
    screen: impl Fn(Duration) -> (bool, CursorLine),
) -> Option<Duration> {
    let mut waited = Duration::ZERO;
    while waited < 60 * SECOND {
        let (says_it_reads, line) = screen(waited);
        match watch.next_step(waited, says_it_reads, line) {
            Step::Type => return Some(waited),
            Step::Wait => waited += LOOK_INTERVAL,
            Step::GiveUp => return None,
        }
    }
    None
}

#[test]
fn a_slow_shell_is_typed_into_once_it_says_that_it_reads() {
    for shell_type in [
        None,
        Some(ShellType::Bash),
        Some(ShellType::Zsh),
        Some(ShellType::Fish),
    ] {
        let mut watch = ShellPromptWatch::of_starting_shell(shell_type);
        let typed = typed_at(&mut watch, |waited| {
            let reads = waited >= 30 * SECOND;
            (reads, line(if reads { "~ % " } else { "" }))
        })
        .expect("typed at the prompt");
        assert!(
            typed > 30 * SECOND && typed < 31 * SECOND,
            "{shell_type:?}: {typed:?}"
        );
    }
}

#[test]
fn a_command_typed_ahead_runs_before_the_script_is_typed() {
    // The first prompt runs at once what `poetry shell` typed, for two seconds.
    let mut watch = ShellPromptWatch::of_starting_shell(Some(ShellType::Zsh));
    let typed = typed_at(&mut watch, |waited| {
        if waited < SECOND {
            (false, line(""))
        } else if waited < SECOND + LOOK_INTERVAL {
            (true, line("~ % "))
        } else if waited < 3 * SECOND {
            (false, line("~ % source activate"))
        } else {
            let mut prompt = line("(venv) ~ % ");
            prompt.row += 1;
            (true, prompt)
        }
    })
    .expect("typed at the second prompt");
    assert!(typed > 3 * SECOND && typed < 4 * SECOND, "{typed:?}");
}

#[test]
fn a_shell_that_says_nothing_is_typed_into_once_its_prompt_stands_still() {
    for (mut watch, still) in [
        (
            ShellPromptWatch::of_starting_shell(Some(ShellType::Bash)),
            1,
        ),
        (ShellPromptWatch::of_starting_shell(None), 1),
        (ShellPromptWatch::of_next_prompt(), 1),
        (
            ShellPromptWatch::of_starting_shell(Some(ShellType::Zsh)),
            10,
        ),
    ] {
        let typed = typed_at(&mut watch, |waited| {
            (
                false,
                line(if waited < 4 * SECOND {
                    ""
                } else {
                    "bash-3.2$ "
                }),
            )
        });
        assert_eq!(typed, Some((4 + still) * SECOND));
    }
}

#[test]
fn nothing_is_typed_as_an_answer_or_while_the_output_goes_on() {
    let screens: [fn(Duration) -> CursorLine; 4] = [
        |_| line(""),
        |_| line("[sudo] password for me: "),
        |_| line("Loading plugins..."),
        |waited| line(&format!("{waited:?} %")),
    ];
    for screen in screens {
        let mut watch = ShellPromptWatch::of_starting_shell(None);
        assert_eq!(typed_at(&mut watch, |waited| (false, screen(waited))), None);
    }
}

#[test]
fn the_shell_behind_a_password_is_typed_into_after_the_answer() {
    let mut watch = ShellPromptWatch::of_starting_shell(None);
    let question = line("Password: ");
    for key in [b"s", b"e", b"\r"] {
        assert_eq!(watch.next_step(SECOND, false, question.clone()), Step::Wait);
        watch.user_typed(key, false, &question);
    }
    assert_eq!(watch.next_step(2 * SECOND, true, line("# ")), Step::Wait);
    assert_eq!(watch.next_step(3 * SECOND, true, line("# ")), Step::Type);
}

#[test]
fn a_shell_the_user_types_in_is_left_alone() {
    // At the prompt of a shell that says nothing.
    let mut watch = ShellPromptWatch::of_starting_shell(None);
    assert_eq!(watch.next_step(SECOND, false, line("$ ")), Step::Wait);
    watch.user_typed(b"l", false, &line("$ "));
    assert_eq!(watch.next_step(SECOND, false, line("$ l")), Step::GiveUp);

    // While the shell is still starting: the line is there when it begins to read.
    let mut watch = ShellPromptWatch::of_starting_shell(None);
    watch.user_typed(b"ls", false, &line(""));
    assert_eq!(watch.next_step(SECOND, false, line("")), Step::Wait);
    assert_eq!(watch.next_step(2 * SECOND, true, line("$ ls")), Step::Wait);
    assert_eq!(
        watch.next_step(3 * SECOND, true, line("$ ls")),
        Step::GiveUp
    );
}

#[test]
fn the_wait_ends_after_ten_minutes() {
    let mut watch = ShellPromptWatch::of_starting_shell(None);
    assert_eq!(watch.next_step(599 * SECOND, false, line("")), Step::Wait);
    assert_eq!(watch.next_step(600 * SECOND, false, line("")), Step::GiveUp);
}
