// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::time::Duration;

use warp_terminal::shell::ShellType;

use super::{CursorLine, Step, ZmxPromptWatch, line_editor_reads};

const SECOND: Duration = Duration::from_secs(1);

fn watch(shell_type: ShellType) -> ZmxPromptWatch {
    ZmxPromptWatch::new("dev".to_owned(), shell_type)
}

fn line(before_cursor: &str) -> CursorLine {
    CursorLine {
        row: 3,
        before_cursor: before_cursor.to_owned(),
    }
}

/// The screen is not to be read.
fn unread() -> CursorLine {
    panic!("the screen says nothing while the terminal in the session can be looked at")
}

/// Asks every tenth of a second from one second to twenty, and says when the script is typed.
fn typed_at(
    watch: &mut ZmxPromptWatch,
    screen: impl Fn(Duration) -> CursorLine,
) -> Option<Duration> {
    let mut waited = SECOND;
    while waited <= 20 * SECOND {
        match watch.next_step(waited, false, || screen(waited)) {
            Step::Type => return Some(waited),
            Step::Wait => waited += SECOND / 10,
            step => panic!("{step:?} after {waited:?}"),
        }
    }
    None
}

#[test]
fn the_script_is_typed_as_soon_as_the_line_editor_says_that_it_waits() {
    for shell_type in [ShellType::Bash, ShellType::Zsh, ShellType::Fish] {
        assert_eq!(
            watch(shell_type).next_step(SECOND, true, unread),
            Step::Type
        );
    }
}

#[test]
fn nothing_is_typed_into_a_shell_that_is_still_starting() {
    let mut watch = watch(ShellType::Zsh);
    let mut looks = 0;
    let mut waited = SECOND;
    while waited < 30 * SECOND {
        match watch.next_step(waited, false, unread) {
            Step::Look => {
                looks += 1;
                assert_eq!(watch.looked(waited, Some(false)), Step::Wait);
            }
            step => assert_eq!(step, Step::Wait, "after {waited:?}"),
        }
        waited += SECOND / 20;
    }
    // Often enough that a shell which says nothing is not kept waiting, and seldom enough
    // for a host far away.
    assert!((8..=14).contains(&looks), "{looks} looks in 30 s");
    assert_eq!(watch.next_step(waited, true, unread), Step::Type);
}

#[test]
fn a_shell_that_says_nothing_is_typed_into_once_its_terminal_shows_a_line_editor() {
    let mut watch = watch(ShellType::Bash);
    assert_eq!(watch.next_step(SECOND, false, unread), Step::Look);
    assert_eq!(watch.looked(SECOND, Some(false)), Step::Wait);
    assert_eq!(watch.next_step(SECOND, false, unread), Step::Wait);
    assert_eq!(watch.next_step(2 * SECOND, false, unread), Step::Look);
    assert_eq!(watch.looked(2 * SECOND, Some(true)), Step::Type);
}

#[test]
fn a_prompt_on_the_screen_counts_only_where_nothing_else_can_be_seen() {
    let mut watch = watch(ShellType::Bash);
    assert_eq!(watch.looked(SECOND, None), Step::Wait);
    // The prompt is drawn after 4 seconds, and stands for one.
    let typed = typed_at(&mut watch, |waited| {
        line(if waited < 4 * SECOND {
            ""
        } else {
            "me@host:~$ "
        })
    })
    .expect("typed at the prompt");
    assert!(typed >= 5 * SECOND && typed < 6 * SECOND, "{typed:?}");
}

#[test]
fn a_zsh_that_says_nothing_is_given_longer_for_its_prompt() {
    let mut watch = watch(ShellType::Zsh);
    watch.looked(SECOND, None);
    let typed = typed_at(&mut watch, |_| line("~ %"));
    assert!(typed.is_some_and(|typed| typed >= 11 * SECOND), "{typed:?}");
}

#[test]
fn nothing_is_typed_as_an_answer_or_while_the_output_goes_on() {
    let screens: [fn(Duration) -> CursorLine; 3] = [
        |_| line("Enter passphrase for key '/home/me/.ssh/id_ed25519': "),
        |_| line("Loading plugins..."),
        |waited| line(&format!("{waited:?} %")),
    ];
    for screen in screens {
        let mut watch = watch(ShellType::Bash);
        watch.looked(SECOND, None);
        assert_eq!(typed_at(&mut watch, screen), None);
    }
}

#[test]
fn the_wait_ends_after_ten_minutes() {
    let mut watch = watch(ShellType::Zsh);
    assert_eq!(watch.next_step(600 * SECOND, false, unread), Step::GiveUp);
}

#[test]
fn a_wait_is_for_one_shell_of_one_session() {
    let watch = watch(ShellType::Zsh);
    assert!(watch.is_for("dev", ShellType::Zsh));
    assert!(!watch.is_for("build", ShellType::Zsh));
    assert!(!watch.is_for("dev", ShellType::Bash));
}

/// What `stty -a` and `ps` print on Linux for the bash 70 of a session.
fn linux(settings: &str, processes: &str) -> String {
    format!(
        "speed 38400 baud; rows 45; columns 155; line = 0;\n\
         intr = ^C; quit = ^\\; erase = ^?; kill = ^U; eof = ^D; eol = <undef>;\n\
         {settings}\n\
         isig iexten echoe echok -echonl -noflsh\n{processes}"
    )
}

const AT_PROMPT: &str =
    "werase = ^W; lnext = <undef>; discard = ^O; min = 1; time = 0;\n-icrnl -icanon -echo";
const BASH: &str = "   60     1    60    -1 ?        zmx\n   70    60    70    70 pts/4    bash\n";

#[test]
fn a_line_editor_is_known_by_the_settings_of_its_terminal() {
    assert_eq!(line_editor_reads(&linux(AT_PROMPT, BASH), 70), Some(true));

    let starting = "werase = ^W; lnext = ^V; discard = ^O; min = 1; time = 0;\nicrnl icanon echo";
    assert_eq!(line_editor_reads(&linux(starting, BASH), 70), Some(false));

    // `read -sn1` in a startup file.
    let one_key = "werase = ^W; lnext = ^V; discard = ^O; min = 1; time = 0;\nicrnl -icanon -echo";
    assert_eq!(line_editor_reads(&linux(one_key, BASH), 70), Some(false));

    // A program with a line editor that a startup file runs.
    let program = format!("{BASH}   75    70    70    70 pts/4    gum\n");
    assert_eq!(
        line_editor_reads(&linux(AT_PROMPT, &program), 70),
        Some(false)
    );
}

#[test]
fn a_line_editor_is_known_on_macos() {
    let output = "speed 38400 baud; 45 rows; 155 columns;\n\
         lflags: -icanon isig iexten -echo echoe -echok echoke -echonl echoctl\n\
         iflags: -istrip -icrnl -inlcr -igncr ixon -ixoff ixany imaxbel iutf8\n\
         cchars: discard = ^O; dsusp = <undef>; eof = ^D; eol = <undef>;\n\
         \teol2 = <undef>; erase = ^?; intr = ^C; kill = ^U; lnext = <undef>;\n\
         \tmin = 1; quit = ^\\; reprint = ^R; start = ^Q; status = ^T;\n\
         \x20 660     1   660     0 ??       /Users/me/.local/bin/zmx\n\
         \x20 670   660   670   670 ttys004  -bash\n";
    assert_eq!(line_editor_reads(output, 670), Some(true));
}

#[test]
fn what_could_not_be_seen_tells_nothing() {
    assert_eq!(line_editor_reads("", 70), None);
    assert_eq!(line_editor_reads(BASH, 70), None);
    assert_eq!(line_editor_reads(&linux(AT_PROMPT, BASH), 71), None);
}
