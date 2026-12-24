//! Tells from a CLI agent's own files whether its turn was interrupted.
//!
//! Only the end of a transcript is read, and only for the kinds of its records: the text of the
//! conversation is neither logged nor kept.

mod claude;
mod codex;
mod host;

use std::path::Path;
use std::time::Duration;

use claude::ClaudeTranscript;
use codex::CodexTranscript;
pub use host::TranscriptHost;
use uuid::Uuid;
use warpui::r#async::FutureExt as _;

use crate::terminal::CLIAgent;

/// How much of a transcript's end is read. The larger part is read only when the smaller one
/// doesn't hold the record that decides.
const TAIL_SIZES: [u64; 2] = [64 * 1024, 1024 * 1024];

/// How long reading an agent's files may take, all requests to a remote host included.
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Whether the agent's turn was interrupted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterruptVerdict {
    Interrupted,
    TurnGoesOn,
    /// The agent's files can't be read or don't tell.
    Unclear,
}

/// Where the last turn in a transcript stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TurnState {
    Interrupted,
    Ended,
    /// The prompt has no answer yet. An agent may take back a prompt interrupted this early
    /// without recording it.
    Unanswered,
    Running,
}

/// What an agent's process reports about itself outside the transcript.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AgentActivity {
    /// In a turn, or waiting within one for the user's answer or for a background agent.
    Working,
    /// At the prompt, with a command still running in the background.
    BackgroundCommandOnly,
    Idle,
}

fn judge(turn: Option<TurnState>, activity: Option<AgentActivity>) -> InterruptVerdict {
    match (turn, activity) {
        (Some(TurnState::Interrupted), _) | (_, Some(AgentActivity::Idle)) => {
            InterruptVerdict::Interrupted
        }
        (_, Some(AgentActivity::Working)) => InterruptVerdict::TurnGoesOn,
        (
            Some(TurnState::Unanswered | TurnState::Running),
            Some(AgentActivity::BackgroundCommandOnly),
        ) => InterruptVerdict::Interrupted,
        // The background command wakes the agent again once it ends.
        (Some(TurnState::Ended), Some(AgentActivity::BackgroundCommandOnly)) => {
            InterruptVerdict::TurnGoesOn
        }
        (Some(TurnState::Running), None) => InterruptVerdict::TurnGoesOn,
        (Some(TurnState::Unanswered | TurnState::Ended), None)
        | (None, Some(AgentActivity::BackgroundCommandOnly))
        | (None, None) => InterruptVerdict::Unclear,
    }
}

/// The end of a transcript, a file with one JSON record a line.
#[derive(Debug)]
struct TranscriptTail {
    bytes: Vec<u8>,
    /// Whether `bytes` is the whole file rather than only its end.
    is_whole_file: bool,
}

impl TranscriptTail {
    /// The lines, last one first, without one cut at the start of the tail. A line still being
    /// written at the end is included; it is not valid JSON yet.
    fn lines_from_last(&self) -> impl Iterator<Item = &[u8]> {
        let start = if self.is_whole_file {
            0
        } else {
            self.bytes
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(self.bytes.len(), |newline| newline + 1)
        };
        self.bytes[start..]
            .rsplit(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
    }
}

/// How one agent keeps its files.
trait TranscriptFormat: Send + Sync {
    /// The environment variable that overrides the directory the agent keeps its files in.
    fn home_env_var(&self) -> &'static str;

    /// The name of that directory in the user's home directory when the variable isn't set.
    fn home_dir_name(&self) -> &'static str;

    /// Where the transcript of `session_id` is under the agent's directory. A path component
    /// may hold one `*`.
    fn transcript_pattern(&self, session_id: Uuid) -> String;

    /// Where the last turn stands, or `None` if `tail` doesn't tell.
    fn turn_state(&self, tail: &TranscriptTail) -> Option<TurnState>;

    /// Where the files are, under the agent's directory, in which its processes report their
    /// activity, if they do.
    fn activity_pattern(&self) -> Option<&'static str> {
        None
    }

    /// The activity of `session_id` according to those files, given one after another.
    fn activity(&self, _files: &[u8], _session_id: Uuid) -> Option<AgentActivity> {
        None
    }
}

fn transcript_format(agent: CLIAgent) -> Option<&'static dyn TranscriptFormat> {
    match agent {
        CLIAgent::Claude => Some(&ClaudeTranscript),
        CLIAgent::Codex => Some(&CodexTranscript),
        CLIAgent::Gemini
        | CLIAgent::Amp
        | CLIAgent::Droid
        | CLIAgent::OpenCode
        | CLIAgent::Copilot
        | CLIAgent::Pi
        | CLIAgent::Auggie
        | CLIAgent::CursorCli
        | CLIAgent::Goose
        | CLIAgent::DeepSeek
        | CLIAgent::Antigravity
        | CLIAgent::Omp
        | CLIAgent::Hermes
        | CLIAgent::Vibe
        | CLIAgent::Grok
        | CLIAgent::Kiro
        | CLIAgent::Muse
        | CLIAgent::Unknown => None,
    }
}

/// The directory an agent keeps its files in.
#[derive(Clone)]
enum AgentHome {
    /// As told by the path of a transcript in it.
    Known(String),
    /// Looked up in the environment on the host.
    Default {
        env_var: &'static str,
        dir_name: &'static str,
    },
}

impl AgentHome {
    /// The path comes from the terminal's output, so it only counts when it is laid out as the
    /// agent's transcripts are.
    fn new(format: &dyn TranscriptFormat, reported_transcript: Option<&str>) -> Self {
        let pattern = format.transcript_pattern(Uuid::nil());
        reported_transcript
            .and_then(|transcript| {
                let home = Path::new(transcript)
                    .ancestors()
                    .nth(pattern.split('/').count())?;
                let below_home = Path::new(transcript).strip_prefix(home).ok()?;
                let is_agent_layout = home.is_absolute()
                    && below_home.iter().next()?.to_str() == pattern.split('/').next();
                is_agent_layout.then(|| home.to_str().map(str::to_owned))?
            })
            .map_or(
                Self::Default {
                    env_var: format.home_env_var(),
                    dir_name: format.home_dir_name(),
                },
                Self::Known,
            )
    }
}

/// Reads the files of one agent session.
#[derive(Clone)]
pub struct TranscriptProbe {
    format: &'static dyn TranscriptFormat,
    session_id: Uuid,
    agent_home: AgentHome,
    host: TranscriptHost,
}

impl TranscriptProbe {
    /// `reported_transcript` is a transcript's path as an event of this terminal reported it, of
    /// this session or an earlier one. Returns `None` for an agent whose files aren't understood
    /// and for a session id that can't name a transcript.
    pub fn new(
        agent: CLIAgent,
        session_id: &str,
        reported_transcript: Option<&str>,
        host: TranscriptHost,
    ) -> Option<Self> {
        let format = transcript_format(agent)?;
        Some(Self {
            format,
            session_id: Uuid::parse_str(session_id).ok()?,
            agent_home: AgentHome::new(format, reported_transcript),
            host,
        })
    }

    pub async fn verdict(self) -> InterruptVerdict {
        async {
            let turn = self.turn_state().await;
            // An interruption on record needs no second witness.
            let activity = match turn {
                Some(TurnState::Interrupted) => None,
                Some(TurnState::Ended | TurnState::Unanswered | TurnState::Running) | None => {
                    self.activity().await
                }
            };
            judge(turn, activity)
        }
        .with_timeout(READ_TIMEOUT)
        .await
        .unwrap_or(InterruptVerdict::Unclear)
    }

    async fn turn_state(&self) -> Option<TurnState> {
        let pattern = self.format.transcript_pattern(self.session_id);
        let path = self
            .host
            .find_newest_file(self.agent_home.clone(), pattern)
            .await?;
        for size in TAIL_SIZES {
            let tail = self.host.read_tail(path.clone(), size).await?;
            let turn = self.format.turn_state(&tail);
            if turn.is_some() || tail.is_whole_file {
                return turn;
            }
        }
        None
    }

    async fn activity(&self) -> Option<AgentActivity> {
        let pattern = self.format.activity_pattern()?;
        let files = self
            .host
            .read_files_naming(self.agent_home.clone(), pattern, self.session_id)
            .await?;
        self.format.activity(&files, self.session_id)
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
