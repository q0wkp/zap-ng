use serde::Deserialize;
use serde::de::IgnoredAny;
use uuid::Uuid;

use super::{AgentActivity, TranscriptFormat, TranscriptTail, TurnState};

/// How the user message starts that Claude Code records for an interrupted turn. What follows
/// varies, as in "[Request interrupted by user for tool use]".
const INTERRUPTION_PREFIX: &str = "[Request interrupted by user";

pub(super) struct ClaudeTranscript;

impl TranscriptFormat for ClaudeTranscript {
    fn home_env_var(&self) -> &'static str {
        "CLAUDE_CONFIG_DIR"
    }

    fn home_dir_name(&self) -> &'static str {
        ".claude"
    }

    fn transcript_pattern(&self, session_id: Uuid) -> String {
        // The directory is named after the one the session started in, which need not be the
        // working directory its events report.
        format!("projects/*/{session_id}.jsonl")
    }

    fn turn_state(&self, tail: &TranscriptTail) -> Option<TurnState> {
        let mut background_agents_killed = false;
        for line in tail.lines_from_last() {
            let Ok(record) = serde_json::from_slice::<Record>(line) else {
                continue;
            };
            if record.is_sidechain {
                continue;
            }
            match (record.kind.as_str(), record.subtype.as_deref()) {
                ("assistant", _) => return Some(TurnState::Running),
                ("user", _) => {
                    return Some(
                        serde_json::from_slice::<UserRecord>(line)
                            .map_or(TurnState::Unanswered, |user| user.turn_state()),
                    );
                }
                // Interrupting an agent that only waits for its background agents stops those,
                // and this is all it records.
                ("system", Some("agents_killed")) => background_agents_killed = true,
                ("system", Some("turn_duration" | "stop_hook_summary")) => {
                    return Some(if background_agents_killed {
                        TurnState::Interrupted
                    } else {
                        TurnState::Ended
                    });
                }
                _ => {}
            }
        }
        None
    }

    fn activity_pattern(&self) -> Option<&'static str> {
        Some("sessions/*.json")
    }

    fn activity(&self, files: &[u8], session_id: Uuid) -> Option<AgentActivity> {
        let session_id = session_id.to_string();
        // A process that died leaves its file behind, so a resumed session can have several.
        let newest = serde_json::Deserializer::from_slice(files)
            .into_iter::<ProcessState>()
            .map_while(Result::ok)
            .filter(|process| process.session_id == session_id)
            .max_by_key(|process| process.updated_at)?;
        match newest.status?.as_str() {
            "busy" | "waiting" => Some(AgentActivity::Working),
            "shell" => Some(AgentActivity::BackgroundCommandOnly),
            "idle" => Some(AgentActivity::Idle),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type")]
    kind: String,
    subtype: Option<String>,
    #[serde(rename = "isSidechain", default)]
    is_sidechain: bool,
}

#[derive(Deserialize)]
struct UserRecord {
    #[serde(rename = "interruptedMessageId")]
    interrupted_message_id: Option<IgnoredAny>,
    message: Message,
}

impl UserRecord {
    fn turn_state(&self) -> TurnState {
        let is_interruption_text = |text: &str| text.starts_with(INTERRUPTION_PREFIX);
        let (is_interruption, has_tool_result) = match &self.message.content {
            Content::Text(text) => (is_interruption_text(text), false),
            Content::Blocks(blocks) => (
                blocks
                    .iter()
                    .any(|block| block.text.as_deref().is_some_and(is_interruption_text)),
                blocks.iter().any(|block| block.kind == "tool_result"),
            ),
            Content::Other(_) => (false, false),
        };
        if is_interruption || self.interrupted_message_id.is_some() {
            TurnState::Interrupted
        } else if has_tool_result {
            TurnState::Running
        } else {
            TurnState::Unanswered
        }
    }
}

#[derive(Deserialize)]
struct Message {
    content: Content,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Blocks(Vec<Block>),
    Other(IgnoredAny),
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

/// The file a running Claude Code process keeps about itself.
#[derive(Deserialize)]
struct ProcessState {
    #[serde(rename = "sessionId", default)]
    session_id: String,
    status: Option<String>,
    #[serde(rename = "updatedAt", default)]
    updated_at: u64,
}

#[cfg(test)]
#[path = "claude_tests.rs"]
mod tests;
