//! Continuing a conversation's agent session after the previous agent process ended.
//!
//! The CLI behind an ACP adapter keeps its own history on the local disk, keyed by the session
//! id the adapter announced. A run that continues a conversation asks the adapter to reopen that
//! id, so the agent keeps its memory of earlier turns the way `claude --resume` and
//! `codex resume` do on the terminal transport; nothing is downloaded or uploaded.
//!
//! ACP has two methods for reopening a session, and what the agent announces at `initialize`
//! decides which one is sent. `session/resume` is preferred: the agent restores the session and
//! answers. An agent that only takes `session/load` replays the whole history as
//! `session/update`s before it answers; ZapNG's native conversation already shows that history,
//! so the replay is discarded rather than applied a second time.
//!
//! The run opens a fresh session, as every run did before, when the conversation has no recorded
//! session, the record was written for another harness or directory, the agent takes neither
//! method, or the agent refuses the one it was sent. Every fallback carries a [`ResumeMiss`] so
//! the caller can tell the user in the conversation why the earlier turns are gone.
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use instant::Instant;
use parking_lot::Mutex;
use warp_cli::agent::Harness;
use warpui::r#async::Timer;

use super::connection::{AcpConnection, RpcError};
use super::protocol::{
    self, AgentCapabilities, LoadSessionParams, LoadSessionResponse, McpServer, NewSessionParams,
    NewSessionResponse, ResumeSessionParams, ResumeSessionResponse, SessionRequestMeta,
};
use crate::persistence::HarnessSessionRecord;

/// The ACP method that reopens a session the agent persisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReopenMethod {
    /// `session/resume`: the agent restores the session and answers.
    Resume,
    /// `session/load`: the agent replays the session's history as notifications before it
    /// answers, and the replay is discarded.
    Load,
}

impl ReopenMethod {
    /// The method an agent with these capabilities is asked to reopen a session through, or
    /// `None` when it announces neither. `session/resume` wins when both are announced, since
    /// it spares the replay.
    pub(super) fn for_agent(capabilities: &AgentCapabilities) -> Option<Self> {
        if capabilities.session_capabilities.supports_resume() {
            Some(Self::Resume)
        } else if capabilities.load_session {
            Some(Self::Load)
        } else {
            None
        }
    }

    fn wire_method(self) -> &'static str {
        match self {
            Self::Resume => protocol::METHOD_SESSION_RESUME,
            Self::Load => protocol::METHOD_SESSION_LOAD,
        }
    }
}

impl std::fmt::Display for ReopenMethod {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.wire_method())
    }
}

/// Where the run's ACP session came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SessionOrigin {
    /// The run started a new conversation.
    New,
    /// The conversation's earlier agent session was reopened through this method, so the agent
    /// remembers its earlier turns.
    Resumed(ReopenMethod),
    /// The earlier agent session could not be reopened, so a fresh one was opened.
    ResumeMissed(ResumeMiss),
}

/// Why a conversation's earlier agent session was not reopened. None of these fail the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ResumeMiss {
    /// The run continues a conversation this machine has no session record for.
    NoRecord,
    /// The record was written for another harness, or for a different working directory.
    StaleRecord,
    /// The agent announces neither `session/resume` nor `session/load`.
    AgentCannotReopen,
    /// The agent answered the reopening request with an error.
    Rejected { method: ReopenMethod, error: String },
}

impl std::fmt::Display for ResumeMiss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoRecord => write!(f, "no session was recorded for this conversation"),
            Self::StaleRecord => write!(
                f,
                "the recorded session belongs to another harness or working directory"
            ),
            Self::AgentCannotReopen => write!(
                f,
                "the agent supports neither {} nor {}",
                ReopenMethod::Resume,
                ReopenMethod::Load
            ),
            Self::Rejected { method, error } => write!(f, "the agent refused {method}: {error}"),
        }
    }
}

/// How the handshake opens the run's session.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SessionPlan {
    /// Start a new session.
    New,
    /// Reopen the conversation's session with this id through this method.
    Reopen {
        method: ReopenMethod,
        session_id: String,
    },
    /// Start a new session because the earlier one could not be reopened.
    Missed(ResumeMiss),
}

/// Decides the session plan once `initialize` has said what the agent supports.
///
/// `record` is the conversation's stored CLI session, and `continue_requested` whether the run was
/// asked to continue a conversation at all (without it, a missing record is not a miss).
pub(super) fn plan_session(
    record: Option<&HarnessSessionRecord>,
    continue_requested: bool,
    harness: Harness,
    working_directory: &Path,
    capabilities: &AgentCapabilities,
) -> SessionPlan {
    let Some(record) = record else {
        return if continue_requested {
            SessionPlan::Missed(ResumeMiss::NoRecord)
        } else {
            SessionPlan::New
        };
    };
    // A session reopened outside the directory it was started in would see a different project.
    if record.harness != harness || record.working_directory.as_path() != working_directory {
        return SessionPlan::Missed(ResumeMiss::StaleRecord);
    }
    match ReopenMethod::for_agent(capabilities) {
        Some(method) => SessionPlan::Reopen {
            method,
            session_id: record.session_id.clone(),
        },
        None => SessionPlan::Missed(ResumeMiss::AgentCannotReopen),
    }
}

/// The handshake's deadline, counted from the start of its current phase. Restarting it at a
/// phase boundary gives the next phase the full budget, so a `session/new` that follows a slow,
/// refused reopening is not cut short by the time the refusal took.
#[derive(Clone)]
pub(super) struct PhaseClock(Arc<Mutex<Phase>>);

struct Phase {
    started: Instant,
    name: &'static str,
}

impl PhaseClock {
    pub(super) fn start(name: &'static str) -> Self {
        Self(Arc::new(Mutex::new(Phase {
            started: Instant::now(),
            name,
        })))
    }

    pub(super) fn restart(&self, name: &'static str) {
        *self.0.lock() = Phase {
            started: Instant::now(),
            name,
        };
    }

    /// What the handshake is doing now, for the timeout's error.
    pub(super) fn phase(&self) -> &'static str {
        self.0.lock().name
    }

    /// Resolves once the current phase has run for `budget` without a restart.
    pub(super) async fn expire(&self, budget: Duration) {
        loop {
            let remaining = budget.saturating_sub(self.0.lock().started.elapsed());
            if remaining.is_zero() {
                return;
            }
            Timer::after(remaining).await;
        }
    }
}

/// The phase a refused reopening moves the handshake into.
pub(super) const FALLBACK_SESSION_PHASE: &str =
    "opening a new session after refusing to reopen its earlier one";

/// Opens the run's ACP session according to `plan`. A reopening the agent answers with an error
/// falls back to `session/new` with a fresh phase on `clock`; a request that fails for any other
/// reason (the agent went away, the connection broke) is the handshake's error, since the same
/// connection cannot open a session either. What a `session/load` replays is discarded whether
/// the agent then answers with the session or with an error. Every request that opens the
/// session, the fallback included, carries `meta`.
pub(super) async fn open_session(
    connection: &AcpConnection,
    plan: SessionPlan,
    cwd: String,
    mcp_servers: Vec<McpServer>,
    meta: Option<SessionRequestMeta>,
    clock: &PhaseClock,
) -> Result<(NewSessionResponse, SessionOrigin)> {
    let origin = match plan {
        SessionPlan::New => SessionOrigin::New,
        SessionPlan::Missed(miss) => SessionOrigin::ResumeMissed(miss),
        SessionPlan::Reopen { method, session_id } => {
            let reopened = match method {
                ReopenMethod::Resume => {
                    connection
                        .request::<_, Option<ResumeSessionResponse>>(
                            protocol::METHOD_SESSION_RESUME,
                            ResumeSessionParams {
                                session_id: session_id.clone(),
                                cwd: cwd.clone(),
                                mcp_servers: mcp_servers.clone(),
                                meta: meta.clone(),
                            },
                        )
                        .await
                }
                ReopenMethod::Load => {
                    connection
                        .request_discarding_replay::<_, Option<LoadSessionResponse>>(
                            protocol::METHOD_SESSION_LOAD,
                            LoadSessionParams {
                                session_id: session_id.clone(),
                                cwd: cwd.clone(),
                                mcp_servers: mcp_servers.clone(),
                                meta: meta.clone(),
                            },
                        )
                        .await
                }
            };
            match reopened {
                Ok(reopened) => {
                    let session = reopened.unwrap_or_default().into_session(session_id);
                    return Ok((session, SessionOrigin::Resumed(method)));
                }
                Err(error) => match error.downcast::<RpcError>() {
                    Ok(refusal) => {
                        clock.restart(FALLBACK_SESSION_PHASE);
                        SessionOrigin::ResumeMissed(ResumeMiss::Rejected {
                            method,
                            error: refusal.to_string(),
                        })
                    }
                    Err(error) => return Err(error.context(format!("{method} failed"))),
                },
            }
        }
    };
    let session = connection
        .request(
            protocol::METHOD_SESSION_NEW,
            NewSessionParams {
                cwd,
                mcp_servers,
                meta,
            },
        )
        .await
        .context("session/new failed")?;
    Ok((session, origin))
}

#[cfg(test)]
#[path = "resume_tests.rs"]
mod tests;
