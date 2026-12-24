use serde::Deserialize;
use uuid::Uuid;

use super::{TranscriptFormat, TranscriptTail, TurnState};

pub(super) struct CodexTranscript;

impl TranscriptFormat for CodexTranscript {
    fn home_env_var(&self) -> &'static str {
        "CODEX_HOME"
    }

    fn home_dir_name(&self) -> &'static str {
        ".codex"
    }

    fn transcript_pattern(&self, session_id: Uuid) -> String {
        // The directories are the year, month and day the session was created on.
        format!("sessions/*/*/*/rollout-*-{session_id}.jsonl")
    }

    /// Codex records the start and the end of every turn, so the last of these records tells.
    fn turn_state(&self, tail: &TranscriptTail) -> Option<TurnState> {
        let mut has_records = false;
        for line in tail.lines_from_last() {
            let Ok(record) = serde_json::from_slice::<Record>(line) else {
                continue;
            };
            has_records = true;
            if record.kind != "event_msg" {
                continue;
            }
            let Ok(EventRecord { payload: event }) = serde_json::from_slice(line) else {
                continue;
            };
            match (event.kind.as_str(), event.reason.as_deref()) {
                ("turn_aborted", Some("interrupted") | None) => {
                    return Some(TurnState::Interrupted);
                }
                ("turn_aborted", Some(_)) | ("task_complete" | "turn_complete", _) => {
                    return Some(TurnState::Ended);
                }
                ("task_started" | "turn_started", _) => return Some(TurnState::Running),
                _ => {}
            }
        }
        // Next to nothing is recorded between turns, so this many records without either end of
        // a turn belong to one that is still running.
        (has_records && !tail.is_whole_file).then_some(TurnState::Running)
    }
}

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct EventRecord {
    payload: Event,
}

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    reason: Option<String>,
}

#[cfg(test)]
#[path = "codex_tests.rs"]
mod tests;
