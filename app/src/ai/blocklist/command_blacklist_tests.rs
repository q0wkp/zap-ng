// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use ai::agent::action::AIAgentPtyWriteMode;
use settings_value::SettingsValue as _;
use warp_core::execution_mode::ExecutionMode;
use warpui::App;

use super::*;
use crate::ai::agent::AIAgentAction;
use crate::ai::blocklist::hooks::test_utils::{mock_active_session, shell_action};
use crate::test_util::settings::initialize_settings_for_tests_with_mode;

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

fn entry(pattern: &str) -> AgentModeCommandExecutionPredicate {
    AgentModeCommandExecutionPredicate::new_regex(pattern).unwrap()
}

fn is_refused(app: &App, command: &str) -> bool {
    app.read(|ctx| is_blacklisted(command, EscapeChar::Backslash, ctx))
}

/// The two ways a command reaches a terminal: run by itself, and written to a running command.
fn blocked_ways(app: &App, session: &ModelHandle<ActiveSession>, command: &str) -> (bool, bool) {
    let run = shell_action("id-run", command);
    let write = AIAgentAction {
        action: AIAgentActionType::WriteToLongRunningShellCommand {
            block_id: Default::default(),
            input: format!("{command}\n").into(),
            mode: AIAgentPtyWriteMode::Raw,
        },
        ..shell_action("id-write", "unused")
    };
    app.read(|ctx| {
        (
            blocked_result(&run, session, ctx).is_some(),
            blocked_result(&write, session, ctx).is_some(),
        )
    })
}

/// The option counts in a run started with `--sandboxed` alone: not in the app, nor in an
/// unattended run without it. Off, as it is until the user sets it, it changes nothing anywhere.
#[test]
fn an_entry_allowed_in_a_sandbox_refuses_everywhere_else() {
    for (mode, is_sandboxed) in [
        (ExecutionMode::App, false),
        (ExecutionMode::Sdk, false),
        (ExecutionMode::Sdk, true),
    ] {
        App::test((), move |mut app| async move {
            initialize_settings_for_tests_with_mode(&mut app, mode, is_sandboxed);
            let session = mock_active_session(&mut app);
            app.update(|ctx| add("make wipe", ctx));
            let shipped = SHIPPED_BLACKLIST
                .iter()
                .find(|entry| entry.matches("mkfs.ext4 disk.img"))
                .unwrap()
                .clone();
            for (entry, command) in [
                (entry("make wipe"), "sudo make wipe"),
                (shipped, "ls && mkfs.ext4 disk.img"),
            ] {
                assert!(is_refused(&app, command));
                assert_eq!(blocked_ways(&app, &session, command), (true, true));

                app.update(|ctx| toggle_allowed_in_sandbox(&entry, ctx));
                let refuses = !is_sandboxed;
                assert_eq!(is_refused(&app, command), refuses, "{command}");
                assert_eq!(
                    blocked_ways(&app, &session, command),
                    (refuses, refuses),
                    "{command}"
                );
                // The other entries go on refusing.
                assert!(is_refused(&app, "rm -rf /"));

                app.update(|ctx| toggle_allowed_in_sandbox(&entry, ctx));
                assert!(is_refused(&app, command));
            }
        });
    }
}

#[test]
fn a_command_two_entries_match_runs_in_a_sandbox_only_if_both_allow_it() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests_with_mode(&mut app, ExecutionMode::Sdk, true);
        app.update(|ctx| {
            add("make wipe", ctx);
            add("make .*", ctx);
            toggle_allowed_in_sandbox(&entry("make wipe"), ctx);
        });
        assert!(is_refused(&app, "make wipe"));
        app.update(|ctx| toggle_allowed_in_sandbox(&entry("make .*"), ctx));
        assert!(!is_refused(&app, "make wipe"));
        // Nor does an allowed command take another one of its command line along.
        assert!(is_refused(&app, "make wipe && rm -rf /"));
    });
}

/// The deny list itself is not written when the option changes: a version that does not know the
/// option reads the same entries, and the shipped ones are not fixed in the user's file.
#[test]
fn the_option_leaves_the_stored_deny_list_as_it_is() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests_with_mode(&mut app, ExecutionMode::App, false);
        let shipped = SHIPPED_BLACKLIST[0].clone();
        app.update(|ctx| toggle_allowed_in_sandbox(&shipped, ctx));
        app.read(|ctx| {
            let settings = AISettings::as_ref(ctx);
            assert!(!settings.agent_command_blacklist.is_value_explicitly_set());
            assert_eq!(
                *settings.agent_command_blacklist.value(),
                *SHIPPED_BLACKLIST
            );
            assert_eq!(
                settings
                    .agent_command_blacklist_allowed_in_sandbox
                    .value()
                    .as_slice(),
                std::slice::from_ref(&shipped)
            );
        });
    });
}

#[test]
fn an_entry_deleted_and_added_again_is_refused_in_a_sandbox() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests_with_mode(&mut app, ExecutionMode::Sdk, true);
        app.update(|ctx| {
            add("make wipe", ctx);
            toggle_allowed_in_sandbox(&entry("make wipe"), ctx);
        });
        assert!(!is_refused(&app, "make wipe"));
        app.update(|ctx| {
            remove(&entry("make wipe"), ctx);
            assert!(!is_allowed_in_sandbox(&entry("make wipe"), ctx));
            add("make wipe", ctx);
        });
        assert!(is_refused(&app, "make wipe"));

        // The same when the entry was deleted in the file, which leaves its option behind.
        app.update(|ctx| {
            toggle_allowed_in_sandbox(&entry("make wipe"), ctx);
            AISettings::handle(ctx).update(ctx, |settings, ctx| {
                settings
                    .agent_command_blacklist
                    .set_value(Vec::new(), ctx)
                    .unwrap();
            });
            add("make wipe", ctx);
        });
        assert!(is_refused(&app, "make wipe"));
    });
}

/// A deny list as it is written without the option holds texts only, and so it stays.
#[test]
fn a_stored_deny_list_is_a_list_of_texts() {
    let stored = serde_json::json!(["mkfs.*", "make wipe"]);
    let read = Vec::<AgentModeCommandExecutionPredicate>::from_file_value(&stored).unwrap();
    assert_eq!(read, blacklist(&["mkfs.*", "make wipe"]));
    assert_eq!(read.to_file_value(), stored);
}
