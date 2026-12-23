// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::path::Path;
use std::time::Duration;

use super::*;

#[test]
fn a_parent_socket_keeps_its_session_and_path() {
    let path = local_path(SessionId::from(42), "/home/dev/.ssh/1234");

    assert_eq!(path, Path::new("/zap-ng-nested/42/home/dev/.ssh/1234"));
    assert_eq!(
        parse(&path),
        Some((SessionId::from(42), "/home/dev/.ssh/1234".to_owned()))
    );
    assert!(is_nested(&path));
}

#[test]
fn a_local_socket_is_not_nested() {
    for path in [
        "/home/dev/.ssh/1234",
        "/zap-ng-nested/",
        "/zap-ng-nested/42",
        "/zap-ng-nested/not-a-session/home/dev/.ssh/1",
        "relative/zap-ng-nested/42/x",
    ] {
        assert!(!is_nested(Path::new(path)), "{path}");
        assert!(route_for(Path::new(path)).is_none(), "{path}");
    }
}

#[test]
fn a_tunnel_exit_reads_as_the_exit_of_a_local_ssh() {
    assert_eq!(exit_status(TunnelExit::Exited(Some(0))).code(), Some(0));
    assert_eq!(exit_status(TunnelExit::Exited(Some(127))).code(), Some(127));
    assert_eq!(exit_status(TunnelExit::Lost).code(), Some(255));
    let killed = exit_status(TunnelExit::Exited(None));
    assert_eq!(killed.code(), None);
    assert!(killed.signal().is_some());
}

/// With the parent not connected, a command for a nested socket fails. It must never fall
/// through to a local `ssh`, which would look for the host `placeholder`.
#[tokio::test]
async fn a_route_without_its_parent_runs_nothing() {
    let path = local_path(SessionId::from(77), "/home/dev/.ssh/77");

    let result = crate::ssh::run_ssh_command(&path, "uname -sm", Duration::from_secs(5)).await;

    match result {
        Err(SshCommandError::SpawnFailed(error)) => {
            assert_eq!(error.kind(), std::io::ErrorKind::NotConnected);
        }
        other => panic!("expected the command not to start, got {other:?}"),
    }
}

#[test]
fn a_hop_is_kept_until_forgotten() {
    let (session, parent) = (SessionId::from(9001), SessionId::from(9000));
    record_hop(
        session,
        parent,
        vec!["bastion".to_owned(), "staging".to_owned()],
    );

    set_hop_blocked(session, true);
    let recorded = hop(session).unwrap();
    assert_eq!(recorded.parent, parent);
    assert_eq!(recorded.path, ["bastion", "staging"]);
    assert!(recorded.blocked);

    forget_hop(session);
    assert_eq!(hop(session), None);
    // Nothing is recorded for a session that was never a hop.
    set_hop_blocked(session, true);
    assert_eq!(hop(session), None);
}
