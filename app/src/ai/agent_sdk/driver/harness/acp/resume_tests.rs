//! Tests for opening a conversation's ACP session from the locally recorded CLI session.

use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::executor::block_on;
use futures::{FutureExt, join, pin_mut, select};
use serde_json::{Value, json};
use warp_cli::agent::Harness;
use warpui::r#async::Timer;

use super::super::connection::tests::{FakeAgent, connect, rejecting_handler};
use super::super::protocol::{InitializeResponse, SessionCapabilities};
use super::*;
use crate::ai::agent::conversation::AIConversationId;
use crate::persistence::HarnessSessionRecord;

fn capabilities(resume: bool, load: bool) -> SessionCapabilities {
    let session_capabilities = match (resume, load) {
        (true, true) => json!({"resume": {}, "load": {}}),
        (true, false) => json!({"resume": {}}),
        (false, true) => json!({"load": {}}),
        (false, false) => json!({}),
    };
    let response: InitializeResponse = serde_json::from_value(json!({
        "protocolVersion": 1,
        "agentCapabilities": {
            "loadSession": load,
            "sessionCapabilities": session_capabilities,
        },
    }))
    .unwrap();
    response.agent_capabilities.session_capabilities
}

fn record(harness: Harness, working_directory: &str) -> HarnessSessionRecord {
    HarnessSessionRecord {
        conversation_id: AIConversationId::new(),
        harness,
        session_id: "prior-session".to_owned(),
        working_directory: PathBuf::from(working_directory),
    }
}

/// Answers the client's next request with `result`, or with an error when it is `None`, and
/// returns that request.
async fn answer_next(agent: &mut FakeAgent, result: Option<Value>) -> Value {
    let request = agent.next_message().await;
    let response = match result {
        Some(result) => json!({"jsonrpc": "2.0", "id": request["id"], "result": result}),
        None => json!({
            "jsonrpc": "2.0",
            "id": request["id"],
            "error": {"code": -32002, "message": "Resource not found"},
        }),
    };
    agent.send(response).await;
    request
}

#[test]
fn plan_session_resumes_a_recorded_session_the_agent_can_resume() {
    let record = record(Harness::Claude, "/workspace");
    for (resume, load) in [(true, false), (true, true)] {
        let plan = plan_session(
            Some(&record),
            true,
            Harness::Claude,
            Path::new("/workspace"),
            &capabilities(resume, load),
        );
        assert_eq!(plan, SessionPlan::Resume("prior-session".to_owned()));
    }
}

#[test]
fn plan_session_starts_new_when_the_agent_has_no_reopen_capability() {
    let record = record(Harness::Claude, "/workspace");
    let plan = plan_session(
        Some(&record),
        true,
        Harness::Claude,
        Path::new("/workspace"),
        &capabilities(false, false),
    );
    assert_eq!(plan, SessionPlan::Missed(ResumeMiss::AgentCannotResume));
}

#[test]
fn plan_session_starts_new_when_the_conversation_has_no_record() {
    for continue_requested in [false, true] {
        let plan = plan_session(
            None,
            continue_requested,
            Harness::Claude,
            Path::new("/workspace"),
            &capabilities(true, true),
        );
        if continue_requested {
            assert_eq!(plan, SessionPlan::Missed(ResumeMiss::NoRecord));
        } else {
            assert_eq!(plan, SessionPlan::New);
        }
    }
}

#[test]
fn plan_session_rejects_a_stale_record() {
    for (harness, directory) in [
        (Harness::Codex, "/workspace"),
        (Harness::Claude, "/elsewhere"),
    ] {
        let record = record(Harness::Claude, "/workspace");
        let plan = plan_session(
            Some(&record),
            true,
            harness,
            Path::new(directory),
            &capabilities(true, true),
        );
        assert_eq!(plan, SessionPlan::Missed(ResumeMiss::StaleRecord));
    }
}

#[test]
fn every_resume_miss_explains_itself_in_the_notice() {
    crate::i18n::init(Some("en"));
    for (miss, expected) in [
        (ResumeMiss::NoRecord, "no session was recorded"),
        (
            ResumeMiss::StaleRecord,
            "another harness or working directory",
        ),
        (ResumeMiss::AgentCannotReopen, "session/resume"),
        (
            ResumeMiss::Rejected {
                method: ReopenMethod::Resume,
                error: "Resource not found".to_owned(),
            },
            "Resource not found",
        ),
    ] {
        let notice = super::super::resume_missed_notice(&miss);
        assert!(notice.contains(expected), "{miss:?} notice was {notice:?}");
    }
}

#[test]
fn a_restarted_phase_gets_the_full_budget_again() {
    let budget = Duration::from_millis(400);
    let clock = PhaseClock::start("first");
    block_on(async {
        let expire = clock.expire(budget).fuse();
        // 500ms of work in total, which outruns one budget but not two phases of it.
        let work = async {
            Timer::after(Duration::from_millis(200)).await;
            clock.restart("second");
            Timer::after(Duration::from_millis(300)).await;
        }
        .fuse();
        pin_mut!(expire, work);
        select! {
            () = expire => panic!("the deadline ignored the restart"),
            () = work => {}
        }
    });
    assert_eq!(clock.phase(), "second");
}

#[test]
fn a_phase_that_is_not_restarted_expires() {
    let clock = PhaseClock::start("only");
    block_on(async {
        let expire = clock.expire(Duration::from_millis(100)).fuse();
        let work = Timer::after(Duration::from_millis(400)).fuse();
        pin_mut!(expire, work);
        select! {
            () = expire => {}
            _ = work => panic!("the deadline never fired"),
        }
    });
    assert_eq!(clock.phase(), "only");
}

#[test]
fn a_recorded_session_is_resumed_in_place_of_a_new_one() {
    let (connection, _notifications, mut agent) = connect(rejecting_handler());
    let clock = PhaseClock::start("opening");
    block_on(async {
        let open = open_session(
            &connection,
            SessionPlan::Resume("prior-session".to_owned()),
            "/workspace".to_owned(),
            Vec::new(),
            &clock,
        );
        let agent = async {
            let request = answer_next(&mut agent, Some(json!({"configOptions": []}))).await;
            assert_eq!(request["method"], "session/resume");
            assert_eq!(
                request["params"],
                json!({"sessionId": "prior-session", "cwd": "/workspace", "mcpServers": []})
            );
        };
        let (opened, ()) = join!(open, agent);
        let (session, origin) = opened.unwrap();
        assert_eq!(session.session_id, "prior-session");
        assert_eq!(origin, SessionOrigin::Resumed);
    });
    assert_eq!(clock.phase(), "opening");
}

#[test]
fn a_refused_resume_falls_back_to_a_new_session_with_a_fresh_phase() {
    let (connection, _notifications, mut agent) = connect(rejecting_handler());
    let clock = PhaseClock::start("opening");
    block_on(async {
        let open = open_session(
            &connection,
            SessionPlan::Resume("prior-session".to_owned()),
            "/workspace".to_owned(),
            Vec::new(),
            &clock,
        );
        let agent = async {
            let resume = answer_next(&mut agent, None).await;
            assert_eq!(resume["method"], "session/resume");
            let new = answer_next(&mut agent, Some(json!({"sessionId": "fresh"}))).await;
            assert_eq!(new["method"], "session/new");
        };
        let (opened, ()) = join!(open, agent);
        let (session, origin) = opened.unwrap();
        assert_eq!(session.session_id, "fresh");
        assert!(
            matches!(&origin, SessionOrigin::ResumeMissed(ResumeMiss::Rejected(error)) if error.contains("Resource not found")),
            "unexpected origin: {origin:?}"
        );
    });
    assert_eq!(clock.phase(), FALLBACK_SESSION_PHASE);
}

#[test]
fn a_resume_the_agent_does_not_answer_fails_the_handshake() {
    let (connection, _notifications, mut agent) = connect(rejecting_handler());
    let clock = PhaseClock::start("opening");
    block_on(async {
        let open = open_session(
            &connection,
            SessionPlan::Resume("prior-session".to_owned()),
            "/workspace".to_owned(),
            Vec::new(),
            &clock,
        );
        let agent = async {
            let request = agent.next_message().await;
            assert_eq!(request["method"], "session/resume");
            agent.hang_up()
        };
        let (opened, _read_loop) = join!(open, agent);
        let error = opened.unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains("session/resume failed"), "{message}");
        assert!(message.contains("closed"), "{message}");
    });
    // No fallback was attempted.
    assert_eq!(clock.phase(), "opening");
}

#[test]
fn without_a_session_to_resume_a_new_one_is_opened() {
    for (plan, expected_origin) in [
        (SessionPlan::New, SessionOrigin::New),
        (
            SessionPlan::Missed(ResumeMiss::NoRecord),
            SessionOrigin::ResumeMissed(ResumeMiss::NoRecord),
        ),
    ] {
        let (connection, _notifications, mut agent) = connect(rejecting_handler());
        let clock = PhaseClock::start("opening");
        block_on(async {
            let open = open_session(
                &connection,
                plan,
                "/workspace".to_owned(),
                Vec::new(),
                &clock,
            );
            let agent = async {
                let request = answer_next(&mut agent, Some(json!({"sessionId": "fresh"}))).await;
                assert_eq!(request["method"], "session/new");
            };
            let (opened, ()) = join!(open, agent);
            let (session, origin) = opened.unwrap();
            assert_eq!(session.session_id, "fresh");
            assert_eq!(origin, expected_origin);
        });
    }
}
