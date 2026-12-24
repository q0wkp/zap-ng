use super::super::tests::tail_of;
use super::super::{TranscriptFormat as _, TurnState};
use super::CodexTranscript;

const STARTED: &str = r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"1"}}"#;
const COMPLETE: &str = r#"{"type":"event_msg","payload":{"type":"task_complete","turn_id":"1"}}"#;
const INTERRUPTED: &str =
    r#"{"type":"event_msg","payload":{"type":"turn_aborted","reason":"interrupted"}}"#;
const MESSAGE: &str = r#"{"type":"response_item","payload":{"type":"message","content":[]}}"#;
const TOKENS: &str = r#"{"type":"event_msg","payload":{"type":"token_count","info":null}}"#;

fn turn_state(lines: &[&str]) -> Option<TurnState> {
    CodexTranscript.turn_state(&tail_of(lines))
}

#[test]
fn last_turn_boundary_decides() {
    assert_eq!(
        turn_state(&[STARTED, MESSAGE, INTERRUPTED, TOKENS]),
        Some(TurnState::Interrupted)
    );
    assert_eq!(
        turn_state(&[STARTED, MESSAGE, COMPLETE]),
        Some(TurnState::Ended)
    );
    assert_eq!(
        turn_state(&[STARTED, INTERRUPTED, STARTED, MESSAGE]),
        Some(TurnState::Running)
    );
    assert_eq!(
        turn_state(&[
            STARTED,
            r#"{"type":"event_msg","payload":{"type":"turn_aborted","reason":"budget_limited"}}"#
        ]),
        Some(TurnState::Ended)
    );
}

#[test]
fn boundary_quoted_in_a_message_does_not_count() {
    assert_eq!(
        turn_state(&[
            STARTED,
            r#"{"type":"response_item","payload":{"type":"turn_aborted","reason":"interrupted"}}"#
        ]),
        Some(TurnState::Running)
    );
}

#[test]
fn records_without_a_boundary_belong_to_a_long_turn_only_at_the_end_of_a_file() {
    let mut tail = tail_of(&["cut line", MESSAGE, TOKENS]);
    assert_eq!(CodexTranscript.turn_state(&tail), None);
    tail.is_whole_file = false;
    assert_eq!(CodexTranscript.turn_state(&tail), Some(TurnState::Running));
    tail.bytes = b"cut line\nnot json".to_vec();
    assert_eq!(CodexTranscript.turn_state(&tail), None);
}
