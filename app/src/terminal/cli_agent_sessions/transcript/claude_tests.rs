use uuid::Uuid;

use super::super::tests::tail_of;
use super::super::{AgentActivity, TranscriptFormat as _, TurnState};
use super::ClaudeTranscript;

const PROMPT: &str = r#"{"type":"user","message":{"role":"user","content":"count"}}"#;
const ANSWER: &str = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"1"}]}}"#;
const TOOL_RESULT: &str = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","content":"ok"}]}}"#;
const INTERRUPTION: &str = r#"{"type":"user","message":{"content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#;
const TURN_END: &str = r#"{"type":"system","subtype":"turn_duration"}"#;
const AGENTS_KILLED: &str = r#"{"type":"system","subtype":"agents_killed"}"#;

fn turn_state(lines: &[&str]) -> Option<TurnState> {
    ClaudeTranscript.turn_state(&tail_of(lines))
}

#[test]
fn interruption_ends_the_turn() {
    for interruption in [
        INTERRUPTION,
        r#"{"type":"user","message":{"content":"[Request interrupted by user]"}}"#,
        r#"{"type":"user","message":{"content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]}}"#,
        r#"{"type":"user","interruptedMessageId":"m","message":{"content":"reworded"}}"#,
    ] {
        assert_eq!(
            turn_state(&[PROMPT, ANSWER, interruption]),
            Some(TurnState::Interrupted),
            "{interruption}"
        );
    }
    // Records that aren't part of the conversation may follow.
    assert_eq!(
        turn_state(&[
            ANSWER,
            INTERRUPTION,
            r#"{"type":"file-history-snapshot"}"#,
            r#"{"type":"system","subtype":"local_command"}"#,
        ]),
        Some(TurnState::Interrupted)
    );
}

#[test]
fn last_record_of_the_conversation_decides() {
    assert_eq!(turn_state(&[PROMPT]), Some(TurnState::Unanswered));
    assert_eq!(turn_state(&[PROMPT, ANSWER]), Some(TurnState::Running));
    assert_eq!(
        turn_state(&[PROMPT, ANSWER, TOOL_RESULT]),
        Some(TurnState::Running)
    );
    assert_eq!(
        turn_state(&[PROMPT, ANSWER, TURN_END]),
        Some(TurnState::Ended)
    );
    assert_eq!(turn_state(&[]), None);
    assert_eq!(turn_state(&[r#"{"type":"mode"}"#]), None);
}

#[test]
fn prompt_after_an_interruption_starts_a_turn_of_its_own() {
    // A prompt queued during the turn follows the interruption at once.
    assert_eq!(
        turn_state(&[ANSWER, INTERRUPTION, PROMPT]),
        Some(TurnState::Unanswered)
    );
    assert_eq!(
        turn_state(&[ANSWER, INTERRUPTION, PROMPT, ANSWER]),
        Some(TurnState::Running)
    );
}

#[test]
fn text_about_an_interruption_is_not_one() {
    for record in [
        r#"{"type":"user","message":{"content":"why [Request interrupted by user]?"}}"#,
        r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"[Request interrupted by user]"}]}}"#,
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#,
    ] {
        assert_ne!(
            turn_state(&[PROMPT, record]),
            Some(TurnState::Interrupted),
            "{record}"
        );
    }
}

#[test]
fn killed_background_agents_count_only_after_the_turn() {
    assert_eq!(
        turn_state(&[PROMPT, ANSWER, TURN_END, AGENTS_KILLED]),
        Some(TurnState::Interrupted)
    );
    assert_eq!(
        turn_state(&[PROMPT, ANSWER, TURN_END, AGENTS_KILLED, PROMPT, ANSWER]),
        Some(TurnState::Running)
    );
}

#[test]
fn subagent_records_do_not_count() {
    assert_eq!(
        turn_state(&[
            PROMPT,
            ANSWER,
            r#"{"type":"user","isSidechain":true,"message":{"content":"[Request interrupted by user]"}}"#,
        ]),
        Some(TurnState::Running)
    );
}

#[test]
fn line_still_being_written_is_skipped() {
    assert_eq!(
        turn_state(&[PROMPT, ANSWER, r#"{"type":"user","message":{"cont"#]),
        Some(TurnState::Running)
    );
}

#[test]
fn newest_process_of_the_session_reports_its_activity() {
    let session_id = Uuid::from_u128(1);
    let state = |id: Uuid, status: &str, updated_at: u64| {
        format!(r#"{{"pid":1,"sessionId":"{id}","status":"{status}","updatedAt":{updated_at}}}"#)
    };
    let activity = |files: &[String]| {
        // The files are read one after another, with or without a line break between them.
        assert_eq!(
            ClaudeTranscript.activity(files.concat().as_bytes(), session_id),
            ClaudeTranscript.activity(files.join("\n").as_bytes(), session_id)
        );
        ClaudeTranscript.activity(files.concat().as_bytes(), session_id)
    };

    for (status, expected) in [
        ("busy", Some(AgentActivity::Working)),
        ("waiting", Some(AgentActivity::Working)),
        ("shell", Some(AgentActivity::BackgroundCommandOnly)),
        ("idle", Some(AgentActivity::Idle)),
        ("something new", None),
    ] {
        assert_eq!(activity(&[state(session_id, status, 1)]), expected);
    }
    assert_eq!(
        activity(&[
            state(session_id, "idle", 1),
            state(session_id, "busy", 2),
            state(Uuid::nil(), "idle", 3),
        ]),
        Some(AgentActivity::Working)
    );
    assert_eq!(activity(&[state(Uuid::nil(), "idle", 1)]), None);
    assert_eq!(activity(&[]), None);
}
