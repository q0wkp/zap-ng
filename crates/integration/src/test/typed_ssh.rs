// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! An `ssh` typed into the terminal's local shell gets the session toolbar a profile's
//! session has: the test types one to an sshd it runs on this computer, as the user running
//! it and with keys of its own, opens the toolbar's zmx list, forwards a port over the
//! toolbar's own connection, exits the remote shell and takes a picture at each step.
//!
//! It needs a real display and an sshd at `/usr/sbin/sshd` that the user may run, and is
//! run by hand:
//!
//! ```sh
//! WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS=1 \
//! WARP_INTEGRATION_TEST_ARTIFACTS_DIR=<DIRECTORY> \
//!   cargo run -p integration --bin integration -- test_typed_ssh_toolbar
//! ```

use std::collections::HashMap;
use std::time::Duration;

use settings::Setting as _;
use warp::integration_testing::ssh_profiles::{
    PASSWORD_THEN_SHELL_PATTERN, SharedBy, can_start_local_sshd, configured_host_steps,
    kill_test_zmx_session, profile_disconnect_steps, profile_network_outage_steps,
    profile_reconnect_steps, profile_split_pane_steps, start_in_english,
    start_in_simplified_chinese, start_local_sshd, start_local_sshd_with_slow_zmx_shells,
    stop_local_sshd, sudo_needs_no_password, take_subshells_for_remote,
    test_ssh_extension_is_installed, test_zmx, typed_denylisted_host_steps, typed_disconnect_steps,
    typed_nested_ssh_steps, typed_network_outage_steps, typed_reconnect_steps, typed_ssh_steps,
    typed_ssh_that_asks_steps, typed_subshell_behind_password_steps,
    typed_subshells_extension_steps, typed_zmx_click_while_busy_steps, typed_zmx_disconnect_steps,
    typed_zmx_shared_extension_steps, typed_zmx_switch_steps, typed_zmx_switch_untracked_steps,
    typed_zmx_tab_steps, wait_for_workspace,
};
use warp::terminal::warpify::settings::{AddedSubshellCommands, SshHostsDenylist};
use warpui_core::integration::TestStep;

use crate::Builder;

pub fn test_typed_ssh_toolbar() -> Builder {
    start_in_english();
    if can_start_local_sshd() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-typed-ssh-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        // The test's ssh logs in to this computer's own account: Warpify, which would offer
        // to install or replace ZapNG's SSH extension there, stays off.
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_start_local_sshd)
        .with_timeout(Duration::from_secs(5 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        .with_steps(typed_ssh_steps("en"))
}

/// The toolbar's buttons in a tab for a host of an ssh configuration, whose command names no
/// control socket: the zmx list, the ports and SFTP work, also after a lost connection.
pub fn test_configured_host_toolbar() -> Builder {
    configured_host(SharedBy::Nothing)
}

/// The same where the configuration has ssh share its connection: the toolbar goes over that
/// one, and logs in no second time.
pub fn test_configured_host_shared_connection() -> Builder {
    configured_host(SharedBy::Configuration)
}

/// The same where the tab's shell is Warpified, and has ssh share its connection.
pub fn test_configured_host_warpify_connection() -> Builder {
    configured_host(SharedBy::Warpify)
}

fn configured_host(shared_by: SharedBy) -> Builder {
    start_in_english();
    if can_start_local_sshd() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-configured-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([
            (
                "EnableSshWarpification".to_owned(),
                (shared_by == SharedBy::Warpify).to_string(),
            ),
            // Nothing is offered to be installed on this computer.
            (
                "SshExtensionInstallModeSetting".to_owned(),
                "\"never_install\"".to_owned(),
            ),
        ]))
        .set_should_run_test(can_start_local_sshd)
        .with_timeout(Duration::from_secs(5 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        .with_steps(if can_start_local_sshd() {
            configured_host_steps("en", shared_by)
        } else {
            Vec::new()
        })
}

/// An `ssh -T` and an `ssh -N` typed into the terminal that ask whether to trust the host and
/// for a key's passphrase are followed as open once both are answered, not before.
pub fn test_typed_ssh_without_terminal_asks() -> Builder {
    start_in_english();
    if can_start_local_sshd() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-typed-asks-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_start_local_sshd)
        .with_timeout(Duration::from_secs(5 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        .with_steps(if can_start_local_sshd() {
            typed_ssh_that_asks_steps("en")
        } else {
            Vec::new()
        })
}

/// An `ssh` typed into the terminal whose connection is lost, dropped by the test's sshd,
/// connects again by itself until ctrl-c stops it.
pub fn test_typed_ssh_reconnects() -> Builder {
    start_in_english();
    if can_start_local_sshd() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-typed-reconnect-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_start_local_sshd)
        .with_timeout(Duration::from_secs(5 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        .with_steps(typed_reconnect_steps("en"))
}

/// A tab opened from a profile whose connection is lost, dropped by the test's sshd,
/// connects again by itself; Esc connects at once and Stop reconnecting stops it.
pub fn test_ssh_profile_reconnects() -> Builder {
    start_in_english();
    if can_start_local_sshd() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-profile-reconnect-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_start_local_sshd)
        .with_timeout(Duration::from_secs(5 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        .with_steps(profile_reconnect_steps("en"))
}

/// A profile run in a split pane from the menu of its row in the tree connects in a pane
/// beside the terminal, its ssh's questions shown by the application.
pub fn test_ssh_profile_in_split_pane() -> Builder {
    start_in_english();
    profile_in_split_pane("en")
}

/// [`test_ssh_profile_in_split_pane`] with the Simplified Chinese texts.
pub fn test_ssh_profile_in_split_pane_zh_cn() -> Builder {
    start_in_simplified_chinese();
    profile_in_split_pane("zh")
}

fn profile_in_split_pane(tag: &str) -> Builder {
    if can_start_local_sshd() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-profile-split-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_start_local_sshd)
        .with_timeout(Duration::from_secs(5 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        .with_steps(if can_start_local_sshd() {
            profile_split_pane_steps(tag)
        } else {
            Vec::new()
        })
}

/// A tab opened from a profile whose network goes down, silently as a real one does,
/// connects again by itself once it is back; down once more, Stop reconnecting ends the
/// attempt that runs and leaves the tab at its local shell.
pub fn test_ssh_profile_network_outage() -> Builder {
    start_in_english();
    if can_start_local_sshd() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-profile-outage-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_start_local_sshd)
        .with_timeout(Duration::from_secs(4 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        .with_steps(profile_network_outage_steps("en"))
}

/// An `ssh` typed into the local shell and attached to a zmx session on the host, whose
/// network goes down silently: once it is back, it connects again into the same zmx session.
/// Down once more, Stop reconnecting ends the attempt that runs.
/// Runs where a `zmx` is on the test's PATH.
pub fn test_typed_ssh_network_outage() -> Builder {
    start_in_english();
    let can_run = || can_start_local_sshd() && test_zmx().is_some();
    if can_run() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-typed-outage-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_run)
        .with_timeout(Duration::from_secs(4 * 60))
        .with_cleanup(|_| {
            kill_test_zmx_session();
            stop_local_sshd();
        })
        .with_step(wait_for_workspace())
        .with_steps(typed_network_outage_steps("en"))
}

/// Disconnect in the More menu of a tab opened from a profile: Cancel leaves the session and
/// gives it the keys, and the other answer leaves the tab at its local shell, with the keys
/// and nothing connecting again.
pub fn test_ssh_profile_disconnect() -> Builder {
    start_in_english();
    disconnect("zap-ng-profile-disc", || profile_disconnect_steps("en"))
}

/// [`test_ssh_profile_disconnect`] with the Simplified Chinese texts.
pub fn test_ssh_profile_disconnect_zh_cn() -> Builder {
    start_in_simplified_chinese();
    disconnect("zap-ng-profile-disc-zh", || profile_disconnect_steps("zh"))
}

/// [`test_ssh_profile_disconnect`] for an `ssh` typed into the local shell.
pub fn test_typed_ssh_disconnect() -> Builder {
    start_in_english();
    disconnect("zap-ng-typed-disc", || typed_disconnect_steps("en"))
}

/// The test of Disconnect made of `steps`, with its sshd in a directory named from `name`.
fn disconnect(name: &str, steps: impl FnOnce() -> Vec<TestStep>) -> Builder {
    let can_run = can_start_local_sshd();
    if can_run {
        start_local_sshd(&std::env::temp_dir().join(format!("{name}-{}", std::process::id())));
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_start_local_sshd)
        .with_timeout(Duration::from_secs(3 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        // The steps are made also where the test does not run, and need the sshd.
        .with_steps(if can_run { steps() } else { Vec::new() })
}

/// Disconnect in a zmx session on the host, reached by a typed `ssh`, where a program records
/// every key it is given: the program and its session go on, and it was given nothing. Runs
/// where a `zmx` is on the test's PATH.
pub fn test_typed_ssh_disconnect_in_zmx() -> Builder {
    start_in_english();
    let can_run = || can_start_local_sshd() && test_zmx().is_some();
    if can_run() {
        // A short name: zmx's socket lies in this directory, and its path has a limit.
        let directory =
            std::env::temp_dir().join(format!("zap-ng-zmx-disc-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_run)
        .with_timeout(Duration::from_secs(4 * 60))
        .with_cleanup(|_| {
            kill_test_zmx_session();
            stop_local_sshd();
        })
        .with_step(wait_for_workspace())
        .with_steps(if can_run() {
            typed_zmx_disconnect_steps("en")
        } else {
            Vec::new()
        })
}

/// Tab completions in the shell of a zmx session that ZapNG warpified, reached by an `ssh`
/// typed to the test's sshd. Runs where a `zmx` is on the test's PATH.
pub fn test_typed_ssh_zmx_tab_completions() -> Builder {
    start_in_english();
    let can_run = || can_start_local_sshd() && test_zmx().is_some();
    if can_run() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-typed-zmx-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_run)
        .with_timeout(Duration::from_secs(3 * 60))
        .with_cleanup(|_| {
            kill_test_zmx_session();
            stop_local_sshd();
        })
        .with_step(wait_for_workspace())
        .with_steps(typed_zmx_tab_steps("en", false))
}

/// The same inside a remote shell that ZapNG warpified first, as it does by default: the
/// attach runs there as a command, and the shell of the zmx session is warpified inside it.
/// That shell is taken for one on another host, where completions run their commands in the
/// shell itself.
pub fn test_typed_ssh_warpified_zmx_tab_completions() -> Builder {
    start_in_english();
    take_subshells_for_remote();
    let can_run = || can_start_local_sshd() && test_zmx().is_some();
    if can_run() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-warpified-zmx-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        // The choice between installing the extension and going on without it is not what
        // is tested here: go on without it.
        .with_user_defaults(HashMap::from([(
            "SshExtensionInstallModeSetting".to_owned(),
            "\"never_install\"".to_owned(),
        )]))
        .set_should_run_test(can_run)
        .with_timeout(Duration::from_secs(4 * 60))
        .with_cleanup(|_| {
            kill_test_zmx_session();
            stop_local_sshd();
        })
        .with_step(wait_for_workspace())
        .with_steps(typed_zmx_tab_steps("en-warpified", true))
}

/// The same with the ssh extension installed in the remote shell: the shell of the zmx
/// session uses the extension through the connection of the ssh session around it. It runs
/// where the test's host has an extension built from the tree under test.
pub fn test_typed_ssh_zmx_shares_ssh_extension() -> Builder {
    start_in_english();
    take_subshells_for_remote();
    let can_run =
        || can_start_local_sshd() && test_zmx().is_some() && test_ssh_extension_is_installed();
    if can_run() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-extension-zmx-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "SshExtensionInstallModeSetting".to_owned(),
            "\"always_install\"".to_owned(),
        )]))
        .set_should_run_test(can_run)
        .with_timeout(Duration::from_secs(4 * 60))
        .with_cleanup(|_| {
            kill_test_zmx_session();
            stop_local_sshd();
        })
        .with_step(wait_for_workspace())
        // Its steps type the ssh to the test's sshd, which runs only where the test can.
        .with_steps(if can_run() {
            typed_zmx_shared_extension_steps("en-extension")
        } else {
            Vec::new()
        })
}

/// An `ssh` typed inside an ssh session that the ssh extension serves: the further host gets
/// the extension through the first one. It runs where the test's host has an extension
/// built from the tree under test.
pub fn test_typed_ssh_nested_uses_ssh_extension() -> Builder {
    start_in_english();
    let can_run = || can_start_local_sshd() && test_ssh_extension_is_installed();
    if can_run() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-nested-ssh-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "SshExtensionInstallModeSetting".to_owned(),
            "\"always_install\"".to_owned(),
        )]))
        .set_should_run_test(can_run)
        .with_timeout(Duration::from_secs(5 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        // Its steps type the ssh to the test's sshd, which runs only where the test can.
        .with_steps(if can_run() {
            typed_nested_ssh_steps("en-nested")
        } else {
            Vec::new()
        })
}

/// Subshells behind an ssh session that the ssh extension serves: a plain one, the shell of
/// `sudo -s` and a subshell of that one. It runs where the test's host has an extension
/// built from the tree under test and `sudo` asks for no password.
pub fn test_typed_ssh_subshells_use_ssh_extension() -> Builder {
    start_in_english();
    take_subshells_for_remote();
    let can_run =
        || can_start_local_sshd() && test_ssh_extension_is_installed() && sudo_needs_no_password();
    if can_run() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-extension-sub-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "SshExtensionInstallModeSetting".to_owned(),
            "\"always_install\"".to_owned(),
        )]))
        .set_should_run_test(can_run)
        .with_timeout(Duration::from_secs(5 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        // Its steps type the ssh to the test's sshd, which runs only where the test can.
        .with_steps(if can_run() {
            typed_subshells_extension_steps("en-subshells")
        } else {
            Vec::new()
        })
}

/// A host on the Warpify denylist: its typed `ssh` is left as the plain ssh it is.
pub fn test_typed_ssh_denylisted_host_is_left_alone() -> Builder {
    start_in_english();
    if can_start_local_sshd() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-denylisted-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([
            (
                "SshExtensionInstallModeSetting".to_owned(),
                "\"never_install\"".to_owned(),
            ),
            (
                SshHostsDenylist::storage_key().to_owned(),
                serde_json::to_string(&vec![r"^127\.0\.0\.1$"]).expect("a list serializes"),
            ),
        ]))
        .set_should_run_test(can_start_local_sshd)
        .with_timeout(Duration::from_secs(3 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        .with_steps(typed_denylisted_host_steps("en-denylisted"))
}

/// A known subshell command that asks for a password, behind an ssh session that the ssh
/// extension serves: nothing is typed at the password prompt, and the shell that follows is
/// warpified without asking. It runs where the test's host has an extension built from the
/// tree under test; with the login password in `ZAP_NG_TEST_SU_PASSWORD` it also runs `su`.
pub fn test_typed_ssh_subshell_behind_password() -> Builder {
    start_in_english();
    take_subshells_for_remote();
    let can_run = || can_start_local_sshd() && test_ssh_extension_is_installed();
    if can_run() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-password-sub-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([
            (
                "SshExtensionInstallModeSetting".to_owned(),
                "\"always_install\"".to_owned(),
            ),
            (
                AddedSubshellCommands::storage_key().to_owned(),
                serde_json::to_string(&vec![PASSWORD_THEN_SHELL_PATTERN])
                    .expect("a list serializes"),
            ),
        ]))
        .set_should_run_test(can_run)
        .with_timeout(Duration::from_secs(5 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        // Its steps type the ssh to the test's sshd, which runs only where the test can.
        .with_steps(if can_run() {
            typed_subshell_behind_password_steps("en-password")
        } else {
            Vec::new()
        })
}

/// Switching zmx sessions from the toolbar's menu when the toolbar has lost track of the
/// session its tab is in, in a remote shell that ZapNG warpified: the terminal moves, and no
/// attach is typed into the session it was in. Runs where a `zmx` is on the test's PATH.
pub fn test_typed_ssh_zmx_switch_untracked() -> Builder {
    start_in_english();
    take_subshells_for_remote();
    let can_run = || can_start_local_sshd() && test_zmx().is_some();
    if can_run() {
        // A short name: the sockets of the test's zmx sessions live under it.
        let directory =
            std::env::temp_dir().join(format!("zap-ng-zmx-untracked-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "SshExtensionInstallModeSetting".to_owned(),
            "\"never_install\"".to_owned(),
        )]))
        .set_should_run_test(can_run)
        .with_timeout(Duration::from_secs(4 * 60))
        .with_cleanup(|_| {
            kill_test_zmx_session();
            stop_local_sshd();
        })
        .with_step(wait_for_workspace())
        .with_steps(typed_zmx_switch_untracked_steps("en"))
}

/// A click on a session in the toolbar's zmx menu while a program runs in the remote shell of
/// a typed `ssh` that is in no zmx session: a new tab attaches, and the program is given
/// nothing. Runs where a `zmx` is on the test's PATH.
pub fn test_typed_ssh_zmx_click_while_busy() -> Builder {
    start_in_english();
    let can_run = || can_start_local_sshd() && test_zmx().is_some();
    if can_run() {
        // A short name: the sockets of the test's zmx sessions live under it.
        let directory =
            std::env::temp_dir().join(format!("zap-ng-zmx-busy-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_run)
        .with_timeout(Duration::from_secs(3 * 60))
        .with_cleanup(|_| {
            kill_test_zmx_session();
            stop_local_sshd();
        })
        .with_step(wait_for_workspace())
        .with_steps(if can_run() {
            typed_zmx_click_while_busy_steps("en")
        } else {
            Vec::new()
        })
}

/// Switching a terminal to another zmx session from its zmx menu, while a second client that
/// leads the session is attached to it, reached by an `ssh` typed to the test's sshd. Runs
/// where a `zmx` and `python3` are on the test's PATH.
pub fn test_typed_ssh_zmx_switch() -> Builder {
    start_in_english();
    let can_run = || can_start_local_sshd() && test_zmx().is_some();
    if can_run() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-typed-zmx-switch-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_run)
        .with_timeout(Duration::from_secs(3 * 60))
        .with_cleanup(|_| {
            kill_test_zmx_session();
            stop_local_sshd();
        })
        .with_step(wait_for_workspace())
        .with_steps(typed_zmx_switch_steps("en"))
}

/// [`test_typed_ssh_zmx_switch`] with shells that take four seconds to start, as one with many
/// plugins does: the shell attached to first and the one switched to are both warpified.
pub fn test_typed_ssh_zmx_slow_shell() -> Builder {
    start_in_english();
    let can_run = || can_start_local_sshd() && test_zmx().is_some();
    if can_run() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-zmx-slow-{}", std::process::id()));
        start_local_sshd_with_slow_zmx_shells(&directory, Duration::from_secs(4));
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_run)
        .with_timeout(Duration::from_secs(3 * 60))
        .with_cleanup(|_| {
            kill_test_zmx_session();
            stop_local_sshd();
        })
        .with_step(wait_for_workspace())
        .with_steps(typed_zmx_switch_steps("slow"))
}
