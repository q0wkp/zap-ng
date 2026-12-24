// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::{CommandFailure, ZmxHostState, ZmxListing, ZmxRoute, run};
use crate::terminal::zmx::SessionInfo;

#[test]
fn a_local_command_gives_its_output() {
    assert_eq!(
        run(&ZmxRoute::Local, "printf 'a\\nb'"),
        Ok("a\nb".to_string())
    );
}

#[test]
fn a_failed_command_gives_its_last_line_of_errors() {
    assert_eq!(
        run(
            &ZmxRoute::Local,
            "echo first >&2; echo 'no such session' >&2; echo >&2; exit 1"
        ),
        Err(CommandFailure {
            status: Some(1),
            message: "no such session".to_string(),
        })
    );
}

#[test]
fn a_missing_zmx_is_said_as_such() {
    assert_eq!(
        run(&ZmxRoute::Local, "exit 127"),
        Err(CommandFailure {
            status: Some(127),
            message: crate::t!("ssh-profiles-zmx-not-installed"),
        })
    );
}

#[test]
fn only_a_listing_has_sessions() {
    let mut state = ZmxHostState::default();
    assert!(state.sessions().is_empty());
    state.listing = ZmxListing::Loaded(vec![SessionInfo {
        name: "dev".into(),
        ..Default::default()
    }]);
    assert_eq!(state.sessions().len(), 1);
    state.listing = ZmxListing::Failed("down".into());
    assert!(state.sessions().is_empty());
}

#[test]
fn a_connection_without_its_socket_is_said_closed_without_running_ssh() {
    crate::i18n::init(Some("en"));
    assert_eq!(
        run(
            &ZmxRoute::Socket("/nonexistent/zap-ng-test-socket".into()),
            "zmx list"
        ),
        Err("The connection of this tab is closed".to_string().into())
    );
}
