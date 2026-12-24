// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn blacklist(patterns: &[&str]) -> Vec<AgentModeCommandExecutionPredicate> {
    patterns
        .iter()
        .map(|pattern| AgentModeCommandExecutionPredicate::new_regex(pattern).unwrap())
        .collect()
}

fn blocks(patterns: &[&str], command: &str) -> bool {
    matches(&blacklist(patterns), command, EscapeChar::Backslash)
}

#[test]
fn an_entry_matches_a_whole_command_only() {
    let list = ["rm -rf /"];
    assert!(blocks(&list, "rm -rf /"));
    assert!(blocks(&list, "  rm -rf /  "));
    assert!(!blocks(&list, "rm -rf /tmp/build"));
    assert!(!blocks(&list, "echo rm -rf /"));
    assert!(!blocks(&[], "rm -rf /"));
}

#[test]
fn every_command_of_a_command_line_is_checked() {
    let list = ["rm -rf /", "mkfs.*"];
    for command in [
        "cd /tmp && rm -rf /",
        "true || rm -rf /",
        "ls; rm -rf /",
        "ls\nrm -rf /",
        "ls | mkfs.ext4 /dev/sda1",
        "sleep 1 & rm -rf /",
        "echo $(rm -rf /)",
        "rm -rf \\\n/",
        "rm -rf\\\n /",
        "rm -r\\\nf /",
        "rm -rf \\\n  \\\n /",
    ] {
        assert!(blocks(&list, command), "{command:?}");
    }
    assert!(!blocks(&list, "cd /tmp && ls; echo done | cat"));
}

#[test]
fn leading_variable_assignments_do_not_hide_a_command() {
    assert!(blocks(&["rm -rf /"], "FORCE=1 LANG=C rm -rf /"));
    assert!(blocks(&["rm -rf /"], "ls && FORCE=1 rm -rf /"));
}

#[test]
fn a_powershell_line_continuation_is_joined() {
    assert!(matches(
        &blacklist(&["Remove-Item -Recurse /"]),
        "Remove-Item -Recurse `\n/",
        EscapeChar::Backtick
    ));
}

/// What the list does not see, so that nobody takes a change here for a regression: a command
/// inside a quoted string.
#[test]
fn quoted_commands_are_not_seen() {
    let list = ["rm -rf /"];
    assert!(!blocks(&list, "sh -c 'rm -rf /'"));
    assert!(!blocks(&list, "echo 'rm -rf /'"));
}

#[test]
fn wrappers_do_not_hide_a_command() {
    let list = ["rm -rf /"];
    for command in [
        "sudo rm -rf /",
        "sudo -u root env A=1 nohup rm -rf /",
        "cd /tmp && time nice -n 5 rm -rf /",
        "if true; then rm -rf /; fi",
    ] {
        assert!(blocks(&list, command), "{command:?}");
    }
    // An entry can still name the wrapper.
    assert!(blocks(&["sudo .*"], "sudo ls"));
    assert!(blocks(&["(sudo +)?rm -rf /"], "sudo rm -rf /"));
    assert!(!blocks(&["sudo .*"], "ls"));
}

/// For each shipped entry, commands that it alone matches.
const SHIPPED_MATCHES: [&[&str]; 6] = [
    &[
        "rm -rf /",
        "rm -fr /",
        "rm -r -f /",
        "rm -f -r /",
        "rm -Rf /",
        "rm --recursive --force /",
        "rm --force --recursive /",
        "rm -rf --no-preserve-root /",
        "rm --no-preserve-root -rf /",
        "rm -rfv /",
        "rm / -rf",
        "rm -rf -- /",
        "rm -rf //",
        "rm  -rf   /  ",
        "rm -rf '/'",
        "rm -rf \"/\"",
        "rm -rf / 2>/dev/null",
        "rm -rf / || true",
        "rm -rf /tmp/x /",
        "rm -rf / tmp/x",
        "rm -rf \\\n  /",
        "/bin/rm -rf /",
        "\\rm -rf /",
        "sudo rm -rf /",
        "sudo -n rm -rf --no-preserve-root /",
        "cd / && FORCE=1 rm -rf /",
        "echo $(rm -rf /)",
    ],
    &[
        "rm -rf /*",
        "rm -fr /*",
        "rm -r -f /*",
        "rm --recursive --force /*",
        "rm -rf --no-preserve-root /*",
        "rm -rf //*",
        "rm -rf \"/\"*",
        "sudo rm -rf /*",
        "rm -rf /* 2>/dev/null",
    ],
    &[
        "rm -rf ~",
        "rm -fr ~",
        "rm -r -f ~/",
        "rm --recursive --force ~",
        "rm -rf ~//",
        "rm -rf $HOME",
        "rm -rf $HOME/",
        "rm -rf \"$HOME\"",
        "rm -rf \"$HOME\"/",
        "rm -rf \"$HOME/\"",
        "rm -rf ${HOME}",
        "rm -rf ${HOME}/",
        "rm -rf \"${HOME}\"",
        "rm -rf \"${HOME}/\"",
        "rm -rf /tmp/x ~",
        "sudo rm -rf ~",
        "env HOME=/root rm -rf ~",
        "rm -rf ~/*",
        "rm -fr ~/*",
        "rm -r -f ~//*",
        "rm --recursive --force ~/*",
        "rm -rf $HOME/*",
        "rm -rf \"$HOME\"/*",
        "rm -rf \"$HOME/\"*",
        "rm -rf ${HOME}/*",
        "rm -rf \"${HOME}\"/*",
        "rm -rf /tmp/x ~/*",
        "rm -rf ~/* 2>/dev/null",
        "sudo rm -rf ~/*",
    ],
    &[
        "mkfs /dev/sda1",
        "mkfs -t ext4 /dev/sda1",
        "mkfs.ext4 /dev/sda1",
        "mkfs.xfs -f /dev/nvme0n1p1",
        "mkfs.vfat -F 32 /dev/sdb1",
        "/sbin/mkfs.ext4 /dev/sda1",
        "sudo mkfs.btrfs /dev/sda",
        "sudo -u root nice -n 5 mkfs.ext4 /dev/sda1",
        "yes | mkfs.ext4 /dev/sda1",
    ],
    &[
        "dd if=/dev/zero of=/dev/sda",
        "dd of=/dev/sda if=/dev/zero bs=1M",
        "dd if=image.iso of=/dev/sdb1 bs=4M status=progress",
        "dd if=image.iso of=/dev/nvme0n1",
        "dd if=image.iso of=/dev/disk2",
        "dd if=image.iso of=/dev/rdisk2 bs=1m",
        "dd if=image.iso of=/dev/disk/by-id/usb-1",
        "dd if=image.iso of=/dev/mmcblk0",
        "dd if=image.iso of=/dev/vda",
        "dd if=image.iso of=/dev/xvda",
        "dd if=image.iso of=/dev/hda",
        "dd if=image.iso of=\"/dev/sda\"",
        "dd if=image.iso \"of=/dev/sda\"",
        "sudo dd if=image.iso of=/dev/sda && sync",
        "cat image.iso | sudo dd of=/dev/sda",
    ],
    &[
        ":(){ :|:& };:",
        ":(){:|:&};:",
        ":() { : | : & }; :",
        ": () { :|: & } ; :",
        ":(){\n :|:&\n};:",
        "cd /tmp; :(){ :|:& };:",
    ],
];

#[test]
fn each_shipped_entry_matches_the_usual_spellings() {
    assert_eq!(SHIPPED_BLACKLIST.len(), SHIPPED_MATCHES.len());
    for (entry, commands) in SHIPPED_BLACKLIST.iter().zip(SHIPPED_MATCHES) {
        let others: Vec<_> = SHIPPED_BLACKLIST
            .iter()
            .filter(|other| *other != entry)
            .cloned()
            .collect();
        for command in commands {
            assert!(
                matches(std::slice::from_ref(entry), command, EscapeChar::Backslash),
                "{entry} should match {command:?}"
            );
            assert!(
                !matches(&others, command, EscapeChar::Backslash),
                "only {entry} should match {command:?}"
            );
        }
    }
}

#[test]
fn the_shipped_entries_leave_ordinary_commands_alone() {
    for command in [
        "rm -rf /tmp/x",
        "rm -rf /tmp/*",
        "rm -rf /home/me/project",
        "rm -rf ~/x",
        "rm -rf ~/x/",
        "rm -rf ~/x/*",
        "rm -rf ~/*.log",
        "rm -rf $HOME/x/*",
        "rm -rf \"$HOME\"/x/*",
        "rm -rf \"$HOME/*\"",
        "rm -rf ~/.cache/*",
        "rm -rf ./x",
        "rm -rf .",
        "rm -rf *",
        "rm -rf ./*",
        "rm -rf x/",
        "rm -rf \"$HOME/x\"",
        "rm -rf \"$HOME\"/x",
        "rm -rf ${HOME}/x",
        "rm -rf \"${HOME}/x\"",
        "rm -rf $HOMEBREW",
        "rm -rf \"$DIR\"/",
        "rm -rf '~'",
        "rm -rf '$HOME'",
        "rm -rf \"/*\"",
        "sudo rm -rf /var/lib/x",
        "cd / && rm -rf tmp/x",
        "ls /",
        "ls ~",
        "rmdir /",
        "git rm -r x",
        "git commit -m 'explain rm -rf /'",
        "echo 'rm -rf /'",
        "grep -r \"rm -rf /\" docs",
        "man mkfs.ext4",
        "command -v mkfs",
        "which mkfs.ext4",
        "echo mkfs",
        "mkfsx",
        "dd if=/dev/sda of=disk.img",
        "dd if=/dev/zero of=/tmp/file bs=1M count=10",
        "dd if=/dev/sda of=/dev/null",
        "dd if=/dev/zero of=./dev/sda",
        "echo ':(){ :|:& };:'",
        "f(){ ls | cat; }; f",
        ": > file",
        ":",
    ] {
        assert!(
            !matches(&SHIPPED_BLACKLIST, command, EscapeChar::Backslash),
            "{command:?}"
        );
    }
}

#[test]
fn input_to_a_running_command_is_checked_line_by_line() {
    let list = blacklist(&["rm -rf /"]);
    let escape = EscapeChar::Backslash;
    assert!(input_matches(&list, b"rm -rf /\n", escape));
    assert!(input_matches(&list, b"ls\r\nrm -rf /\r", escape));
    assert!(input_matches(&list, b"ls && rm -rf /", escape));
    assert!(!input_matches(&list, b"y\n", escape));
    assert!(!input_matches(&list, b"\x03", escape));
    assert!(!input_matches(&[], b"rm -rf /\n", escape));
}

#[test]
fn only_the_blacklists_own_denial_is_a_blocked_input_result() {
    assert!(is_blocked_input_result(
        &AIAgentActionResultType::DeniedByHook {
            reason: BLOCKED_INPUT_REASON.to_owned(),
        }
    ));
    assert!(!is_blocked_input_result(
        &AIAgentActionResultType::DeniedByHook {
            reason: "rm is not allowed here".to_owned(),
        }
    ));
}

#[test]
fn the_blocked_input_result_is_compact_json() {
    let value: serde_json::Value = serde_json::from_str(BLOCKED_INPUT_TOOL_RESULT).unwrap();
    assert_eq!(value, serde_json::json!({ "status": "permission_denied" }));
    assert_eq!(BLOCKED_INPUT_TOOL_RESULT, value.to_string());
}
