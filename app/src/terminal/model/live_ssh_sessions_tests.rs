use warp_core::SessionId;
use warp_terminal::model::BlockId;

use super::{LiveSshSession, LiveSshSessions};

fn session(
    session_id: u64,
    block_id: &str,
    spawning_session_id: u64,
    is_agent_started: bool,
) -> LiveSshSession {
    LiveSshSession {
        session_id: SessionId::from(session_id),
        block_id: BlockId::from(block_id.to_owned()),
        spawning_session_id: Some(SessionId::from(spawning_session_id)),
        is_agent_started,
    }
}

#[test]
fn session_is_live_until_it_ends() {
    let mut sessions = LiveSshSessions::default();
    sessions.begin(session(2, "ssh", 1, true));

    assert!(sessions.is_live(SessionId::from(2)));
    assert!(sessions.is_live_block(&BlockId::from("ssh".to_owned())));
    assert_eq!(sessions.ended_agent_session_count(), 0);

    sessions.end(SessionId::from(2));

    assert!(!sessions.is_live(SessionId::from(2)));
    assert!(!sessions.is_live_block(&BlockId::from("ssh".to_owned())));
    assert_eq!(sessions.innermost_agent_started(), None);
    assert_eq!(sessions.ended_agent_session_count(), 1);
}

#[test]
fn ending_a_session_ends_the_sessions_opened_inside_it() {
    let mut sessions = LiveSshSessions::default();
    sessions.begin(session(2, "outer", 1, true));
    sessions.begin(session(3, "inner", 2, true));

    sessions.end(SessionId::from(2));

    assert!(!sessions.is_live(SessionId::from(2)));
    assert!(!sessions.is_live(SessionId::from(3)));
    assert_eq!(sessions.ended_agent_session_count(), 2);
}

#[test]
fn spawning_shell_running_again_ends_its_sessions_only() {
    let mut sessions = LiveSshSessions::default();
    sessions.begin(session(2, "outer", 1, false));
    sessions.begin(session(3, "inner", 2, true));

    // A hook from a shell that spawned none of the sessions leaves them open.
    sessions.end_spawned_by(SessionId::from(3));
    assert!(sessions.is_live(SessionId::from(3)));

    sessions.end_spawned_by(SessionId::from(2));
    assert!(sessions.is_live(SessionId::from(2)));
    assert!(!sessions.is_live(SessionId::from(3)));
    assert_eq!(sessions.ended_agent_session_count(), 1);

    sessions.end_spawned_by(SessionId::from(1));
    assert!(!sessions.is_live(SessionId::from(2)));
    assert_eq!(sessions.ended_agent_session_count(), 1);
}

#[test]
fn innermost_agent_started_skips_sessions_the_user_opened() {
    let mut sessions = LiveSshSessions::default();
    sessions.begin(session(2, "agent", 1, true));
    sessions.begin(session(3, "user", 2, false));

    assert_eq!(
        sessions
            .innermost_agent_started()
            .map(|session| session.session_id),
        Some(SessionId::from(2))
    );
}
