// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::{ForegroundProgram, ProcessTable, may_type_script};

fn program(table: &str, group: i32) -> Option<ForegroundProgram> {
    ProcessTable::parse(table).foreground_program(group)
}

#[test]
fn a_shell_started_at_the_prompt_reads_the_keys() {
    // Linux: the outer bash 5130 ran `zsh`, which leads the foreground job.
    let table = "\
   5129       1    5129      -1 ?        sshd
   5130    5129    5130    6155 pts/0    bash
   6155    5130    6155    6155 pts/0    zsh
";
    assert_eq!(
        program(table, 6155),
        Some(ForegroundProgram::Shell {
            on_given_terminal: true
        })
    );
}

#[test]
fn macos_paths_and_login_shells_are_named_by_their_program() {
    let table = "\
    1     0     1    0 ??       /sbin/launchd
  700     1   700  812 ttys003  -zsh
  812   700   812  812 ttys003  /opt/homebrew/bin/fish
  900     1   900  900 ttys004  /Applications/Some App.app/Contents/MacOS/Some App
";
    assert_eq!(
        program(table, 812),
        Some(ForegroundProgram::Shell {
            on_given_terminal: true
        })
    );
    assert_eq!(
        program(table, 700),
        Some(ForegroundProgram::Shell {
            on_given_terminal: true
        })
    );
    assert_eq!(
        program(table, 900),
        Some(ForegroundProgram::Other("Some App".to_owned()))
    );
}

#[test]
fn sudo_asking_for_a_password_is_no_shell() {
    let table = "\
   5130    5129    5130    6200 pts/0    bash
   6200    5130    6200    6200 pts/0    sudo
";
    assert_eq!(
        program(table, 6200),
        Some(ForegroundProgram::Other("sudo".to_owned()))
    );
}

#[test]
fn the_shell_on_the_terminal_sudo_opened_reads_the_keys() {
    // sudo with a terminal of its own: the shell leads the foreground job of pts/5.
    let table = "\
   5130    5129    5130    6200 pts/0    bash
   6200    5130    6200    6200 pts/0    sudo
   6201    6200    6201    6202 pts/5    sudo
   6202    6201    6202    6202 pts/5    zsh
";
    assert_eq!(
        program(table, 6200),
        Some(ForegroundProgram::Shell {
            on_given_terminal: false
        })
    );
}

#[test]
fn a_command_running_in_the_inner_shell_is_no_shell() {
    let table = "\
   5130    5129    5130    6200 pts/0    bash
   6200    5130    6200    6200 pts/0    sudo
   6201    6200    6201    6300 pts/5    sudo
   6202    6201    6202    6300 pts/5    zsh
   6300    6202    6300    6300 pts/5    vim
";
    assert_eq!(
        program(table, 6200),
        Some(ForegroundProgram::Other("vim".to_owned()))
    );
}

#[test]
fn su_is_a_shell_only_once_its_shell_leads_the_job() {
    let asking = "\
   5130    5129    5130    6400 pts/0    bash
   6400    5130    6400    6400 pts/0    su
";
    assert_eq!(
        program(asking, 6400),
        Some(ForegroundProgram::Other("su".to_owned()))
    );
    let entered = "\
   5130    5129    5130    6401 pts/0    bash
   6400    5130    6400    6401 pts/0    su
   6401    6400    6401    6401 pts/0    bash
";
    assert_eq!(
        program(entered, 6401),
        Some(ForegroundProgram::Shell {
            on_given_terminal: true
        })
    );
}

#[test]
fn an_interpreter_and_a_multiplexer_are_no_shells() {
    let table = "\
   5130    5129    5130    6500 pts/0    bash
   6500    5130    6500    6500 pts/0    python3
   5200    5129    5200    6600 pts/1    bash
   6600    5200    6600    6600 pts/1    tmux: client
";
    assert_eq!(
        program(table, 6500),
        Some(ForegroundProgram::Other("python3".to_owned()))
    );
    assert_eq!(
        program(table, 6600),
        Some(ForegroundProgram::Other("tmux: client".to_owned()))
    );
}

#[test]
fn a_container_or_host_behind_a_client_cannot_be_seen() {
    let table = "\
   5130    5129    5130    6700 pts/0    bash
   6700    5130    6700    6700 pts/0    docker
   5200    5129    5200    6800 pts/1    bash
   6800    5200    6800    6800 pts/1    ssh
";
    assert_eq!(program(table, 6700), Some(ForegroundProgram::Relay));
    assert_eq!(program(table, 6800), Some(ForegroundProgram::Relay));
}

#[test]
fn a_group_the_table_lacks_gives_nothing() {
    assert_eq!(program("   1 0 1 -1 ? init\n", 4242), None);
    assert_eq!(program("not a process table\n", 1), None);
}

#[test]
fn the_foreground_group_of_a_process_is_read_from_its_line() {
    let table = ProcessTable::parse(
        "\
   5130    5129    5130    6155 pts/0    bash
   6155    5130    6155    6155 pts/0    zsh
   7000       1    7000      -1 ?        cron
",
    );
    assert_eq!(table.foreground_group_of(5130), Some(6155));
    assert_eq!(table.foreground_group_of(7000), None);
    assert_eq!(table.foreground_group_of(1), None);
}

#[test]
fn a_command_of_a_startup_file_in_the_shells_job_is_no_shell() {
    let table = "\
   5130    5129    5130    6155 pts/0    bash
   6155    5130    6155    6155 pts/0    zsh
   6156    6155    6155    6155 pts/0    fzf
";
    assert_eq!(
        program(table, 6155),
        Some(ForegroundProgram::Other("fzf".to_owned()))
    );
}

#[test]
fn the_script_is_typed_only_into_a_shell_that_reads() {
    let direct = ForegroundProgram::Shell {
        on_given_terminal: true,
    };
    let inner = ForegroundProgram::Shell {
        on_given_terminal: false,
    };
    let other = ForegroundProgram::Other("sudo".to_owned());

    // A shell on the terminal itself: either sign of its line editor is enough.
    assert!(may_type_script(Some(&direct), true, false));
    assert!(may_type_script(Some(&direct), false, true));
    assert!(!may_type_script(Some(&direct), false, false));
    // A shell behind sudo's terminal, a container or a host: the terminal's mode is the
    // relay's, so only the line editor's own sign counts.
    for program in [Some(&inner), Some(&ForegroundProgram::Relay), None] {
        assert!(may_type_script(program, true, true));
        assert!(!may_type_script(program, false, true));
    }
    // Another program never gets it, whatever the signs.
    assert!(!may_type_script(Some(&other), true, true));
}
