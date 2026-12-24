// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn reads_as(command: &str, form: &str) -> bool {
    commands_in(command, EscapeChar::Backslash)
        .iter()
        .any(|found| found == form)
}

#[test]
fn wrappers_are_taken_off_one_by_one() {
    assert_eq!(
        forms("sudo -u root env A=1 nohup rm x"),
        [
            "sudo -u root env A=1 nohup rm x",
            "env A=1 nohup rm x",
            "nohup rm x",
            "rm x",
        ]
    );
}

#[test]
fn a_command_is_read_without_its_wrapper() {
    for command in [
        "sudo rm x",
        "/usr/bin/sudo rm x",
        "\\sudo rm x",
        "sudo -n -E rm x",
        "sudo -u root rm x",
        "sudo -uroot rm x",
        "sudo -Eu root rm x",
        "sudo --user=root rm x",
        "sudo --user root rm x",
        "sudo -p 'the password: ' rm x",
        "sudo -- rm x",
        "sudo A=1 B='a b' rm x",
        "doas -u root rm x",
        "pkexec --user root rm x",
        "env rm x",
        "env -i A=1 rm x",
        "env - A=1 rm x",
        "env -u HOME --chdir /tmp A=1 rm x",
        "A=1 env B=2 rm x",
        "nohup rm x",
        "time rm x",
        "time -p rm x",
        "/usr/bin/time -f '%e s' -o log rm x",
        "nice rm x",
        "nice -n 10 rm x",
        "nice -10 rm x",
        "nice --adjustment=10 rm x",
        "ionice -c 2 -n7 rm x",
        "setsid -f rm x",
        "stdbuf -oL -e 0 rm x",
        "timeout 10 rm x",
        "timeout -k 5 --signal KILL 10s rm x",
        "taskset 0x3 rm x",
        "taskset -c 0,1 rm x",
        "chrt -f 99 rm x",
        "caffeinate -i -t 60 rm x",
        "exec -a name rm x",
        "command rm x",
        "command -p rm x",
        "builtin rm x",
        "busybox rm x",
        "sudo sudo nice -n 5 time doas rm x",
        "if true; then rm x; fi",
        "while rm x; do ls; done",
        "for i in 1; do sudo rm x; done",
        "! rm x",
        "ls && sudo rm x | cat",
        "echo $(sudo rm x)",
    ] {
        assert!(
            reads_as(command, "rm x"),
            "{command:?}: {:?}",
            commands_in(command, EscapeChar::Backslash)
        );
    }
}

#[test]
fn what_is_no_wrapper_stays() {
    for command in [
        "echo rm x",
        "echo sudo rm x",
        "git commit -m 'sudo rm x'",
        "sudo -u rm x",
        "command -v rm x",
        "command -V rm x",
        "man rm x",
        "./sudo rm x",
        "sudo",
        "sudo -n",
        "timeout 10",
        "sh -c 'rm x'",
    ] {
        assert!(!reads_as(command, "rm x"), "{command:?}");
    }
}

#[test]
fn a_command_is_read_in_a_plain_spelling() {
    for (command, form) in [
        ("rm   -r \t x", "rm -r x"),
        ("rm -r x # all of it", "rm -r x"),
        ("/bin/rm x", "rm x"),
        ("/usr/local/bin/rm x", "rm x"),
        ("\\rm x", "rm x"),
        ("'rm' \"x\"", "rm x"),
        ("rm \"$HOME\"/x", "rm $HOME/x"),
        ("rm ${HOME}/x", "rm $HOME/x"),
        ("rm \"${HOME}/x\"", "rm $HOME/x"),
        ("dd of='/dev/sda'", "dd of=/dev/sda"),
        ("rm 'a\nb' x", "rm 'a b' x"),
    ] {
        assert!(
            reads_as(command, form),
            "{command:?}: {:?}",
            commands_in(command, EscapeChar::Backslash)
        );
    }
}

#[test]
fn a_plain_spelling_keeps_the_meaning() {
    for (command, form) in [
        ("rm '~'", "rm ~"),
        ("rm \"~\"", "rm ~"),
        ("rm '$HOME'", "rm $HOME"),
        ("rm '*'", "rm *"),
        ("rm \"a b\"", "rm a b"),
        ("./rm x", "rm x"),
        ("/tmp/rm x", "rm x"),
        ("rm a#b", "rm a"),
    ] {
        assert!(!reads_as(command, form), "{command:?}");
    }
}

#[test]
fn a_function_definition_is_read_as_a_whole() {
    assert_eq!(function_definitions("f () { ls -l; }; f"), ["f(){ls-l;}"]);
    assert_eq!(function_definitions(":(){ :|:& };:"), [":(){:|:&}"]);
    assert!(function_definitions("echo ':(){ :|:& };:'").is_empty());
    assert!(function_definitions("echo \"f() { ls }\"").is_empty());
    assert!(function_definitions("ls").is_empty());
}
