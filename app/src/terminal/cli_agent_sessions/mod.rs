// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

pub mod event;
pub mod listener;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod plugin_manager;
mod transcript;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use event::{CLIAgentEvent, CLIAgentEventSource, CLIAgentEventType};
use instant::Instant;
use warp_core::execution_mode::AppExecutionMode;
use warpui::r#async::{SpawnedFutureHandle, Timer};
use warpui::{Entity, EntityId, ModelContext, ModelHandle, SingletonEntity};

use self::listener::CLIAgentSessionListener;
pub use self::transcript::TranscriptHost;
use self::transcript::{InterruptVerdict, TranscriptProbe};
use super::CLIAgent;
use crate::ai::blocklist::InputConfig;

/// How long to wait, after observing a synthesized Ctrl-C write to a working
/// CLI agent session's PTY, for further plugin activity before checking whether
/// the interrupt silently cancelled the session. See `observe_user_pty_write`.
pub const CTRL_C_CANCEL_WINDOW: Duration = Duration::from_secs(2);

/// When an interrupt keypress is checked against the agent's transcript, each time counted from
/// the check before it, in windows of `CTRL_C_CANCEL_WINDOW`. The later checks catch an
/// interruption recorded late; after the last one nothing is read until the next keypress.
const TRANSCRIPT_CHECK_WINDOWS: [u32; 3] = [1, 2, 5];

const NEEDS_INPUT_STATUS_MESSAGE: &str = "Agent requires user input";

/// What caused a session to become [`CLIAgentSessionStatus::Blocked`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockedSource {
    PermissionRequest,
    QuestionAsked,
    NeedsInput,
}

/// Status of a tracked CLI agent session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CLIAgentSessionStatus {
    InProgress,
    Success,
    Failed {
        error_type: Option<String>,
        message: Option<String>,
    },
    Blocked {
        message: Option<String>,
        source: BlockedSource,
    },
    /// The user interrupted the session: the agent's transcript says so, or it
    /// can't be read and no further plugin activity was observed within the
    /// grace window after Ctrl-C (see `observe_user_pty_write`). Not terminal:
    /// a later `prompt_submit` returns the session to `InProgress` like any
    /// other resumed turn.
    Cancelled,
}

impl CLIAgentSessionStatus {
    pub fn to_conversation_status(&self) -> crate::ai::agent::conversation::ConversationStatus {
        use crate::ai::agent::conversation::ConversationStatus;
        match self {
            CLIAgentSessionStatus::InProgress => ConversationStatus::InProgress,
            CLIAgentSessionStatus::Success => ConversationStatus::Success,
            CLIAgentSessionStatus::Failed { .. } => ConversationStatus::Error,
            CLIAgentSessionStatus::Blocked { message, .. } => ConversationStatus::Blocked {
                blocked_action: message.clone().unwrap_or_default(),
            },
            CLIAgentSessionStatus::Cancelled => ConversationStatus::Cancelled,
        }
    }
}

/// Rich context accumulated from CLI agent session events.
#[derive(Debug, Clone, Default)]
pub struct CLIAgentSessionContext {
    pub cwd: Option<String>,
    pub project: Option<String>,
    pub session_id: Option<String>,
    pub tool_name: Option<String>,
    pub tool_input_preview: Option<String>,
    pub summary: Option<String>,
    pub query: Option<String>,
    pub response: Option<String>,
}

/// State of the rich input editor for composing a prompt to send to a CLI agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CLIAgentInputState {
    /// The rich input editor is not open.
    Closed,
    /// The rich input editor is open.
    Open {
        /// How this session was opened (for telemetry).
        entrypoint: CLIAgentInputEntrypoint,
        /// The input config that was active before opening rich input.
        previous_input_config: InputConfig,
        /// Whether the previous lock state was established while the input buffer was empty.
        previous_was_lock_set_with_empty_buffer: bool,
    },
}

/// Why the CLI agent rich input was closed (for telemetry).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum CLIAgentRichInputCloseReason {
    /// User explicitly closed (Escape, Ctrl-G, footer button).
    Manual,
    /// Auto-closed due to agent status change (e.g. Blocked).
    AutoToggle,
    /// Auto-dismissed after submitting a prompt.
    Submit,
    /// Closed for another reason (chip removed, session ended, shared session sync).
    Other,
}

/// How a [`CLIAgentInputState`] was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum CLIAgentInputEntrypoint {
    /// User pressed Ctrl-G while a CLI agent was active.
    CtrlG,
    /// User clicked the rich input button in the CLI agent footer.
    FooterButton,
    /// Automatically opened when the CLI agent resumed work (left a blocked state)
    /// and the auto-show setting is enabled.
    AutoShow,
    /// Rich input was opened to mirror a shared-session participant's state.
    SharedSessionSync,
}

impl CLIAgentSessionContext {
    pub(crate) fn display_title(&self) -> Option<String> {
        self.latest_user_prompt().or_else(|| self.title_like_text())
    }

    pub(crate) fn latest_user_prompt(&self) -> Option<String> {
        self.query
            .as_deref()
            .map(str::trim)
            .filter(|query| !query.is_empty())
            .map(str::to_owned)
    }

    /// Returns summary text suitable as a fallback title when no user prompt is available.
    pub(crate) fn title_like_text(&self) -> Option<String> {
        self.summary
            .as_deref()
            .map(str::trim)
            .filter(|summary| !summary.is_empty())
            .map(str::to_owned)
    }
}

/// A tracked CLI agent session.
#[derive(Debug, Clone)]
pub struct CLIAgentSession {
    pub agent: CLIAgent,
    pub status: CLIAgentSessionStatus,
    pub session_context: CLIAgentSessionContext,
    /// Rich input editor state.
    pub input_state: CLIAgentInputState,
    /// Whether status-driven auto-toggle is enabled for this session.
    pub should_auto_toggle_input: bool,
    /// Event listener for plugin-backed sessions or Codex OSC9 fallback.
    /// `None` for non-Codex sessions created by command detection alone.
    /// Dropping this handle cleans up the listener's PTY event subscription.
    pub listener: Option<ModelHandle<CLIAgentSessionListener>>,
    /// The plugin version reported by structured plugin events.
    /// `None` if the plugin predates version reporting or Codex is using OSC9 fallback.
    pub plugin_version: Option<String>,
    /// `None` when the session is local.
    /// `Some("user@hostname")` when running over SSH (warpified or legacy).
    /// Used as a key for per-host plugin install failure tracking.
    pub remote_host: Option<String>,
    /// Draft text saved from the rich input composer when it was closed.
    /// Restored into the editor when the composer is reopened.
    pub draft_text: Option<String>,
    /// When the session was detected via a custom toolbar command pattern,
    /// the first word of the command (the binary/alias the user typed).
    /// Used to customize plugin instructions and force manual install mode.
    pub custom_command_prefix: Option<String>,
    /// Set once the session has received any structured OSC 777 (rich)
    /// notification. Codex's OSC 9 fallback never sets it, so this is the
    /// single source of truth for whether the session is plugin-backed.
    pub received_rich_notification: bool,
}

impl CLIAgentSession {
    pub fn is_remote(&self) -> bool {
        self.remote_host.is_some()
    }

    /// Whether the session surfaces trustworthy fine-grained status
    /// (in-progress / blocked / success). True only after receiving a rich OSC
    /// 777 notification. Codex's OSC 9 fallback emits only opaque `Stop`
    /// notifications and never sets `received_rich_notification`, so it does
    /// not qualify. Synthetic listener registration also does not qualify until
    /// an actual rich notification arrives.
    pub fn supports_rich_status(&self) -> bool {
        self.received_rich_notification
    }

    /// Whether the session is blocked on a `NeedsInput` notification, so nothing should be
    /// typed into its terminal.
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    pub fn is_blocked_on_needs_input(&self) -> bool {
        matches!(
            self.status,
            CLIAgentSessionStatus::Blocked {
                source: BlockedSource::NeedsInput,
                ..
            }
        )
    }

    /// Clears state populated by `PermissionRequest`. Called whenever the
    /// session leaves the permission flow (the user replied, a blocking tool
    /// completed, a new prompt is submitted, or the session ends successfully)
    /// so the permission summary doesn't leak into later UI surfaces — most
    /// visibly the tab title, which can fall back to `summary` when `query`
    /// is unset.
    fn clear_permission_scoped_state(&mut self) {
        self.session_context.summary = None;
        self.session_context.tool_name = None;
        self.session_context.tool_input_preview = None;
    }

    /// Applies an event to this session, updating context and status.
    /// Returns the new status if it changed, or `None` if the event was irrelevant.
    fn apply_event(&mut self, event: &CLIAgentEvent) -> Option<CLIAgentSessionStatus> {
        self.session_context.cwd = event.cwd.clone().or(self.session_context.cwd.take());
        self.session_context.project = event
            .project
            .clone()
            .or(self.session_context.project.take());
        self.session_context.session_id = event
            .session_id
            .clone()
            .or(self.session_context.session_id.take());

        let new_status = match &event.event {
            CLIAgentEventType::PromptSubmit => {
                self.session_context.query = event.payload.query.clone();
                self.session_context.response = None;
                self.clear_permission_scoped_state();
                CLIAgentSessionStatus::InProgress
            }
            CLIAgentEventType::ToolComplete => {
                if !matches!(self.status, CLIAgentSessionStatus::Blocked { .. }) {
                    return None;
                }
                self.clear_permission_scoped_state();
                CLIAgentSessionStatus::InProgress
            }
            CLIAgentEventType::Stop => {
                if event.payload.query.is_some() {
                    self.session_context.query = event.payload.query.clone();
                }
                if event.payload.response.is_some() {
                    self.session_context.response = event.payload.response.clone();
                }
                self.clear_permission_scoped_state();
                // The agent will wake itself again once that work finishes, so this turn
                // boundary is a pause rather than the end of the session.
                if event.payload.has_pending_background_work() {
                    return None;
                }
                CLIAgentSessionStatus::Success
            }
            CLIAgentEventType::StopFailure => {
                self.session_context.query = event.payload.query.clone();
                self.session_context.response = event.payload.response.clone();
                self.clear_permission_scoped_state();
                CLIAgentSessionStatus::Failed {
                    error_type: event.payload.error_type.clone(),
                    message: event.payload.response.clone(),
                }
            }
            CLIAgentEventType::PermissionRequest => {
                self.session_context.summary = event.payload.summary.clone();
                self.session_context.tool_name = event.payload.tool_name.clone();
                self.session_context.tool_input_preview = event.payload.tool_input_preview.clone();
                CLIAgentSessionStatus::Blocked {
                    message: event.payload.summary.clone(),
                    source: BlockedSource::PermissionRequest,
                }
            }
            CLIAgentEventType::QuestionAsked => CLIAgentSessionStatus::Blocked {
                message: event
                    .payload
                    .summary
                    .clone()
                    .or_else(|| Some(crate::t!("terminal-cli-agent-waiting-for-answer"))),
                source: BlockedSource::QuestionAsked,
            },
            CLIAgentEventType::NeedsInput => CLIAgentSessionStatus::Blocked {
                message: event
                    .payload
                    .summary
                    .clone()
                    .or_else(|| Some(NEEDS_INPUT_STATUS_MESSAGE.to_owned())),
                source: BlockedSource::NeedsInput,
            },
            CLIAgentEventType::PermissionReplied => {
                if !matches!(self.status, CLIAgentSessionStatus::Blocked { .. }) {
                    return None;
                }
                self.clear_permission_scoped_state();
                CLIAgentSessionStatus::InProgress
            }
            // IdlePrompt means the agent is sitting at its prompt waiting for input.
            // This should not affect status — otherwise it would override Success after a Stop event.
            CLIAgentEventType::IdlePrompt => return None,
            CLIAgentEventType::SessionStart => {
                self.plugin_version = event.payload.plugin_version.clone();
                return None;
            }
            CLIAgentEventType::Unknown(_) => return None,
        };

        self.status = new_status.clone();
        Some(new_status)
    }
}

/// Events emitted by `CLIAgentSessionsModel` for subscribers (e.g., `AgentNotificationsModel`).
#[allow(dead_code)] // `agent` fields on Started/InputSessionChanged/Ended are used for logging and future subscribers.
#[derive(Debug, Clone)]
pub enum CLIAgentSessionsModelEvent {
    Started {
        terminal_view_id: EntityId,
        agent: CLIAgent,
    },
    StatusChanged {
        terminal_view_id: EntityId,
        agent: CLIAgent,
        status: CLIAgentSessionStatus,
        session_context: Box<CLIAgentSessionContext>,
    },
    InputSessionChanged {
        terminal_view_id: EntityId,
        agent: CLIAgent,
        /// The input state BEFORE this change. When transitioning from
        /// `Open` → `Closed`, contains the saved input config to restore.
        previous_input_state: CLIAgentInputState,
        /// The input state AFTER this change.
        new_input_state: CLIAgentInputState,
    },
    Ended {
        terminal_view_id: EntityId,
        agent: CLIAgent,
    },
    /// The agent session has been updated. Subscribers may use this as a trigger for best-effort
    /// saving of state derived from the agent's session.
    SessionUpdated {
        terminal_view_id: EntityId,
        agent: CLIAgent,
    },
}

impl CLIAgentSessionsModelEvent {
    pub fn terminal_view_id(&self) -> EntityId {
        match self {
            CLIAgentSessionsModelEvent::Started {
                terminal_view_id, ..
            }
            | CLIAgentSessionsModelEvent::StatusChanged {
                terminal_view_id, ..
            }
            | CLIAgentSessionsModelEvent::InputSessionChanged {
                terminal_view_id, ..
            }
            | CLIAgentSessionsModelEvent::Ended {
                terminal_view_id, ..
            }
            | CLIAgentSessionsModelEvent::SessionUpdated {
                terminal_view_id, ..
            } => *terminal_view_id,
        }
    }
}

/// The Escape key as the Kitty keyboard protocol encodes it once an application has asked for
/// escape codes to be disambiguated.
const KITTY_ESCAPE_KEYPRESS: &[u8] = b"\x1b[27u";

/// Whether `bytes`, one write of user input to the PTY, are a keypress that interrupts the turn
/// of some agent: Ctrl-C or Escape alone.
pub fn may_be_interrupt_keypress(bytes: &[u8]) -> bool {
    matches!(bytes, [0x03] | [0x1b] | KITTY_ESCAPE_KEYPRESS)
}

/// What a keypress says about the turn of the agent it was typed into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InterruptKeypress {
    /// Interrupts the turn as a rule: it is taken to have done so unless the transcript or a
    /// plugin event says otherwise.
    Expected,
    /// Often does something else, such as dismissing a menu: it is taken to have interrupted the
    /// turn only when the transcript says so.
    Possible,
}

impl InterruptKeypress {
    fn new(agent: CLIAgent, bytes: &[u8]) -> Option<Self> {
        match bytes {
            [0x03] => Some(Self::Expected),
            [0x1b] | KITTY_ESCAPE_KEYPRESS => match agent {
                CLIAgent::Codex => Some(Self::Expected),
                CLIAgent::Claude => Some(Self::Possible),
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
            },
            _ => None,
        }
    }
}

/// Per-session state for a Ctrl-C-initiated pending cancellation. Kept
/// separate from `CLIAgentSession` because it is synthesized entirely
/// client-side (see `observe_user_pty_write`) rather than reported by the
/// plugin protocol.
#[derive(Default)]
struct CtrlCCancelState {
    /// Whether a `prompt_submit` has been seen for this session. Guards
    /// against arming on the optimistic `InProgress` status set when a
    /// session is first registered, before any turn has actually started.
    has_seen_prompt_submit: bool,
    /// The transcript's path in the last plugin event that carried one.
    reported_transcript: Option<String>,
    /// The last interrupt keypress, for a `prompt_submit` that arrives after the keypress that
    /// already interrupted its turn.
    last_keypress: Option<ObservedKeypress>,
    /// The keypress being checked, if any.
    pending_cancel: Option<PendingCancel>,
}

struct ObservedKeypress {
    at: Instant,
    transcript_host: TranscriptHost,
    window: Duration,
}

/// An interrupt keypress whose effect isn't known yet.
struct PendingCancel {
    /// Abort handle for the timer of the next check and the check itself.
    check: SpawnedFutureHandle,
    /// Identifies the keypress `check` belongs to. `SpawnedFutureHandle::abort`
    /// only takes effect the next time the future is polled, so a check that has
    /// already completed (and queued its resolve callback) can still run after
    /// `abort()` is called. The callback captures this token and only acts if it
    /// still matches when it fires, so a stale callback racing a disarming event
    /// is a no-op instead of overwriting that event's status with `Cancelled`.
    token: u64,
    keypress: InterruptKeypress,
    window: Duration,
    /// How many of the `TRANSCRIPT_CHECK_WINDOWS` have been made.
    checks_made: usize,
    /// Reads the agent's transcript, or `None` where it can't be found.
    probe: Option<TranscriptProbe>,
    /// The last `ToolComplete` that arrived before the first check, applied once that finds the
    /// turn going on.
    held_tool_complete: Option<CLIAgentEvent>,
}

/// Singleton model that tracks pane-scoped CLI agent state and plugin-enriched session context.
pub struct CLIAgentSessionsModel {
    sessions: HashMap<EntityId, CLIAgentSession>,
    /// Tracks (agent, remote_host) pairs where an auto plugin operation (install or update) has failed.
    /// Shared across all views so failure in one tab is reflected everywhere.
    plugin_auto_failures: HashSet<(CLIAgent, Option<String>)>,
    /// Ctrl-C pending-cancel state, keyed by terminal view. See `observe_user_pty_write`.
    ctrl_c_cancel_state: HashMap<EntityId, CtrlCCancelState>,
    /// Source of `PendingCancel::token` values. Monotonically increasing;
    /// never reused, so a stale callback can never alias a newer window.
    next_ctrl_c_token: u64,
}

impl Entity for CLIAgentSessionsModel {
    type Event = CLIAgentSessionsModelEvent;
}

impl SingletonEntity for CLIAgentSessionsModel {}

impl CLIAgentSessionsModel {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            plugin_auto_failures: HashSet::new(),
            ctrl_c_cancel_state: HashMap::new(),
            next_ctrl_c_token: 0,
        }
    }

    pub fn session(&self, terminal_view_id: EntityId) -> Option<&CLIAgentSession> {
        self.sessions.get(&terminal_view_id)
    }

    /// Returns `true` if the rich input editor is currently open for this terminal.
    pub fn is_input_open(&self, terminal_view_id: EntityId) -> bool {
        self.sessions
            .get(&terminal_view_id)
            .is_some_and(|s| matches!(s.input_state, CLIAgentInputState::Open { .. }))
    }

    /// The plugin version recorded for a listener registered from `event`. Only a session start
    /// reports the version; registered from another event (the first one seen after the app
    /// restarts or reconnects to a session started before), the version is unknown, and the
    /// plugin is taken to meet `minimum_version` until its next session start says otherwise, so
    /// that a current plugin is not offered an update. Codex keeps no version there: its lack of
    /// one tells the notification fallback from the plugin.
    pub fn plugin_version_for_registration(
        event: &CLIAgentEvent,
        minimum_version: Option<&str>,
    ) -> Option<String> {
        if event.event == CLIAgentEventType::SessionStart || event.payload.plugin_version.is_some()
        {
            return event.payload.plugin_version.clone();
        }
        if matches!(event.agent, CLIAgent::Codex) {
            return None;
        }
        minimum_version.map(str::to_owned)
    }

    /// Registers a plugin-backed listener on the session for this terminal.
    ///
    /// If a session for the same agent already exists (e.g. created earlier by
    /// command detection), it is upgraded with the listener and plugin context.
    /// Otherwise a new session is created.
    ///
    /// The optional `cwd` / `project` / `session_id` fields supply initial
    /// context when available (e.g. from a `SessionStart` event). Passing
    /// `None` for all three is fine — happens when the plugin is installed
    /// mid-session and there is no start event to extract context from.
    #[allow(clippy::too_many_arguments)]
    pub fn register_listener(
        &mut self,
        terminal_view_id: EntityId,
        agent: CLIAgent,
        cwd: Option<String>,
        project: Option<String>,
        session_id: Option<String>,
        plugin_version: Option<String>,
        remote_host: Option<String>,
        should_auto_toggle_input: bool,
        listener: ModelHandle<CLIAgentSessionListener>,
        ctx: &mut ModelContext<Self>,
    ) {
        if let Some(session) = self
            .sessions
            .get_mut(&terminal_view_id)
            .filter(|s| s.agent == agent)
        {
            // Upgrade existing session with plugin context.
            session.status = CLIAgentSessionStatus::InProgress;
            session.listener = Some(listener);
            session.plugin_version = plugin_version;
            session.remote_host = remote_host;
            session.should_auto_toggle_input = should_auto_toggle_input;
            session.session_context.cwd = cwd.or(session.session_context.cwd.take());
            session.session_context.project = project.or(session.session_context.project.take());
            session.session_context.session_id =
                session_id.or(session.session_context.session_id.take());
            return;
        }

        self.set_session(
            terminal_view_id,
            CLIAgentSession {
                agent,
                status: CLIAgentSessionStatus::InProgress,
                session_context: CLIAgentSessionContext {
                    cwd,
                    project,
                    session_id,
                    ..Default::default()
                },
                input_state: CLIAgentInputState::Closed,
                should_auto_toggle_input,
                listener: Some(listener),
                plugin_version,
                remote_host,
                draft_text: None,
                custom_command_prefix: None,
                received_rich_notification: false,
            },
            ctx,
        );
    }

    pub fn remove_session(&mut self, terminal_view_id: EntityId, ctx: &mut ModelContext<Self>) {
        self.abort_pending_cancel(terminal_view_id);
        self.ctrl_c_cancel_state.remove(&terminal_view_id);
        if let Some(session) = self.sessions.remove(&terminal_view_id) {
            ctx.emit(CLIAgentSessionsModelEvent::Ended {
                terminal_view_id,
                agent: session.agent,
            });
        }
    }

    /// Updates the session's status and context from a parsed CLI agent event.
    /// Rich plugin events latch `received_rich_notification` so rich-status
    /// surfaces stay consistent even if the first event was not SessionStart.
    pub fn update_from_event(
        &mut self,
        terminal_view_id: EntityId,
        event: &CLIAgentEvent,
        ctx: &mut ModelContext<Self>,
    ) {
        if !self.sessions.contains_key(&terminal_view_id) {
            return;
        }

        // Any plugin event other than `IdlePrompt` is evidence the CLI agent
        // process is still alive — an interrupt produces silence instead.
        // Disarm a pending Ctrl-C cancellation window so this event's own
        // status transition drives the session. `IdlePrompt` is excluded:
        // it means the CLI is sitting idle at its interactive prompt, which
        // is evidence of idleness rather than aliveness, so treating it as
        // disarming would let an idle notification that arrives instead of
        // a genuine `stop`/`stop_failure` after an interrupt silently defeat
        // the grace window, leaving the session stuck exactly like the bug
        // this feature exists to fix. `apply_event` still treats `IdlePrompt`
        // as a no-op for status, independent of this.
        //
        // A `ToolComplete` inside the window is no such evidence either: a tool that was
        // already running when the user interrupted still reports its completion afterwards.
        // It is held back, so it cannot return a `Blocked` session to `InProgress` on its way to
        // `Cancelled`, and applied only once the transcript shows the turn going on.
        //
        // An event that leaves the session working can also have been on its way when the user
        // interrupted. It ends the guess, but not the reading of the transcript, without which
        // such a session would stay stuck.
        match event.event {
            CLIAgentEventType::IdlePrompt => {}
            CLIAgentEventType::ToolComplete => {
                if let Some(pending) = self
                    .pending_cancel_mut(terminal_view_id)
                    .filter(|pending| pending.checks_made == 0)
                {
                    pending.held_tool_complete = Some(event.clone());
                    return;
                }
            }
            CLIAgentEventType::Stop if event.payload.has_pending_background_work() => {
                self.require_evidence_for_pending_cancel(terminal_view_id);
            }
            CLIAgentEventType::PermissionRequest
            | CLIAgentEventType::PermissionReplied
            | CLIAgentEventType::QuestionAsked
            | CLIAgentEventType::NeedsInput
            | CLIAgentEventType::Unknown(_) => {
                self.require_evidence_for_pending_cancel(terminal_view_id);
            }
            CLIAgentEventType::SessionStart
            | CLIAgentEventType::PromptSubmit
            | CLIAgentEventType::Stop
            | CLIAgentEventType::StopFailure => self.abort_pending_cancel(terminal_view_id),
        }
        let is_prompt_submit = matches!(event.event, CLIAgentEventType::PromptSubmit);
        if is_prompt_submit || event.payload.transcript_path.is_some() {
            let state = self
                .ctrl_c_cancel_state
                .entry(terminal_view_id)
                .or_default();
            state.has_seen_prompt_submit |= is_prompt_submit;
            if let Some(transcript) = &event.payload.transcript_path {
                state.reported_transcript = Some(transcript.clone());
            }
        }

        let session = self
            .sessions
            .get_mut(&terminal_view_id)
            .expect("session presence checked above");

        if event.source == CLIAgentEventSource::RichPlugin {
            session.received_rich_notification = true;
        }

        let event_type = &event.event;
        // Interactive clients keep ignoring this event: only an unattended run has no one to
        // answer the prompt.
        let new_status = if matches!(event.event, CLIAgentEventType::NeedsInput)
            && !AppExecutionMode::as_ref(ctx).is_autonomous()
        {
            None
        } else {
            session.apply_event(event)
        };
        if let Some(new_status) = new_status {
            let agent = session.agent;
            ctx.emit(CLIAgentSessionsModelEvent::StatusChanged {
                terminal_view_id,
                agent,
                status: new_status,
                session_context: Box::new(session.session_context.clone()),
            });
        }

        if matches!(
            event_type,
            CLIAgentEventType::SessionStart
                | CLIAgentEventType::PromptSubmit
                | CLIAgentEventType::ToolComplete
        ) {
            ctx.emit(CLIAgentSessionsModelEvent::SessionUpdated {
                terminal_view_id,
                agent: session.agent,
            });
        }

        if is_prompt_submit {
            self.check_keypress_before_prompt_submit(terminal_view_id, ctx);
        }
    }

    /// Observes user input written to this session's PTY, for the keypress
    /// that interrupts the agent's turn (see `InterruptKeypress`).
    ///
    /// This is observation only: the caller is responsible for forwarding the
    /// bytes to the PTY unchanged and immediately, regardless of what this
    /// does. If the session is currently interruptible — `InProgress` or
    /// `Blocked`, rich-status-capable (excludes the Codex OSC 9 fallback),
    /// and has seen at least one `prompt_submit` (guarding against the
    /// optimistic `InProgress` set at registration, before any turn has
    /// started) — arms a grace window, after which the agent's transcript on
    /// `transcript_host` tells whether the session is `Cancelled` or its turn
    /// goes on. Where no transcript can be read, the session resolves to
    /// `Cancelled` if no disarming plugin activity arrived within the window
    /// (any event except `IdlePrompt`, which is evidence of idleness rather
    /// than aliveness, and `ToolComplete`, which a tool running at the
    /// interrupt still reports; see `update_from_event`). A second interrupt
    /// while a window is already armed reuses it rather than resetting the
    /// clock.
    pub fn observe_user_pty_write(
        &mut self,
        terminal_view_id: EntityId,
        bytes: &[u8],
        transcript_host: Option<TranscriptHost>,
        ctx: &mut ModelContext<Self>,
    ) {
        self.observe_user_pty_write_with_window(
            terminal_view_id,
            bytes,
            transcript_host,
            CTRL_C_CANCEL_WINDOW,
            ctx,
        );
    }

    fn observe_user_pty_write_with_window(
        &mut self,
        terminal_view_id: EntityId,
        bytes: &[u8],
        transcript_host: Option<TranscriptHost>,
        window: Duration,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(keypress) = self
            .sessions
            .get(&terminal_view_id)
            .and_then(|session| InterruptKeypress::new(session.agent, bytes))
        else {
            return;
        };
        self.ctrl_c_cancel_state
            .entry(terminal_view_id)
            .or_default()
            .last_keypress = transcript_host
            .clone()
            .map(|transcript_host| ObservedKeypress {
                at: Instant::now(),
                transcript_host,
                window,
            });
        self.arm_pending_cancel(terminal_view_id, keypress, transcript_host, window, ctx);
    }

    /// The hook that reports a prompt takes a moment, so its event can arrive after the keypress
    /// that interrupted the turn. The session would then start the turn that is already over and
    /// stay `InProgress`, unless the transcript is asked about that keypress.
    fn check_keypress_before_prompt_submit(
        &mut self,
        terminal_view_id: EntityId,
        ctx: &mut ModelContext<Self>,
    ) {
        let keypress = self
            .ctrl_c_cancel_state
            .get_mut(&terminal_view_id)
            .and_then(|state| state.last_keypress.take())
            .filter(|keypress| keypress.at.elapsed() < keypress.window);
        if let Some(keypress) = keypress {
            self.arm_pending_cancel(
                terminal_view_id,
                InterruptKeypress::Possible,
                Some(keypress.transcript_host),
                keypress.window,
                ctx,
            );
        }
    }

    fn arm_pending_cancel(
        &mut self,
        terminal_view_id: EntityId,
        keypress: InterruptKeypress,
        transcript_host: Option<TranscriptHost>,
        window: Duration,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(session) = self.sessions.get(&terminal_view_id) else {
            return;
        };
        let Some(state) = self.ctrl_c_cancel_state.get(&terminal_view_id) else {
            return;
        };
        let can_arm = matches!(
            session.status,
            CLIAgentSessionStatus::InProgress | CLIAgentSessionStatus::Blocked { .. }
        ) && session.supports_rich_status()
            && state.has_seen_prompt_submit;
        if !can_arm {
            return;
        }
        let reuses_window = state.pending_cancel.as_ref().is_some_and(|pending| {
            pending.checks_made == 0
                && (pending.keypress == InterruptKeypress::Expected || pending.keypress == keypress)
        });
        if reuses_window {
            return;
        }
        let probe = transcript_host.and_then(|host| {
            TranscriptProbe::new(
                session.agent,
                session.session_context.session_id.as_deref()?,
                state.reported_transcript.as_deref(),
                host,
            )
        });
        if keypress == InterruptKeypress::Possible && probe.is_none() {
            return;
        }

        let held_tool_complete = self
            .pending_cancel_mut(terminal_view_id)
            .and_then(|pending| pending.held_tool_complete.take());
        self.abort_pending_cancel(terminal_view_id);
        let token = self.next_ctrl_c_token;
        self.next_ctrl_c_token += 1;
        let pending = PendingCancel {
            check: Self::spawn_check(terminal_view_id, token, window, 0, probe.clone(), ctx),
            token,
            keypress,
            window,
            checks_made: 0,
            probe,
            held_tool_complete,
        };
        self.ctrl_c_cancel_state
            .entry(terminal_view_id)
            .or_default()
            .pending_cancel = Some(pending);
    }

    /// Waits for the check numbered `check`, then reads the transcript in the background.
    fn spawn_check(
        terminal_view_id: EntityId,
        token: u64,
        window: Duration,
        check: usize,
        probe: Option<TranscriptProbe>,
        ctx: &mut ModelContext<Self>,
    ) -> SpawnedFutureHandle {
        let delay = window * TRANSCRIPT_CHECK_WINDOWS[check];
        ctx.spawn_abortable(
            async move {
                Timer::after(delay).await;
                match probe {
                    Some(probe) => probe.verdict().await,
                    None => InterruptVerdict::Unclear,
                }
            },
            move |model, verdict, ctx| {
                model.resolve_pending_cancel(terminal_view_id, token, verdict, ctx);
            },
            |_, _| {},
        )
    }

    /// Called with what the transcript says about a pending interrupt
    /// keypress. Transitions the session to `Cancelled` if the keypress
    /// interrupted its turn, and otherwise waits for the next check — unless
    /// `token` no longer matches the pending keypress, meaning this callback
    /// was already queued when the keypress was disarmed, replaced, or
    /// removed, and `SpawnedFutureHandle::abort` did not take effect in time
    /// to stop it.
    fn resolve_pending_cancel(
        &mut self,
        terminal_view_id: EntityId,
        token: u64,
        verdict: InterruptVerdict,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(pending) = self
            .pending_cancel_mut(terminal_view_id)
            .filter(|pending| pending.token == token)
        else {
            return;
        };
        pending.checks_made += 1;
        let is_cancelled = match verdict {
            InterruptVerdict::Interrupted => true,
            InterruptVerdict::TurnGoesOn => false,
            // Once a check has found the turn going on, a later one that finds nothing to read
            // doesn't change that.
            InterruptVerdict::Unclear => {
                pending.checks_made == 1 && pending.keypress == InterruptKeypress::Expected
            }
        };
        if is_cancelled {
            self.abort_pending_cancel(terminal_view_id);
            self.force_cancel(terminal_view_id, ctx);
            return;
        }

        let held_tool_complete = pending.held_tool_complete.take();
        if pending.checks_made < TRANSCRIPT_CHECK_WINDOWS.len() {
            pending.check = Self::spawn_check(
                terminal_view_id,
                token,
                pending.window,
                pending.checks_made,
                pending.probe.clone(),
                ctx,
            );
        } else {
            self.abort_pending_cancel(terminal_view_id);
        }
        if let Some(event) = held_tool_complete {
            self.update_from_event(terminal_view_id, &event, ctx);
        }
    }

    /// Clears any pending interrupt keypress for this terminal and aborts its
    /// check. A callback already queued when the abort comes too late to
    /// matter (see `resolve_pending_cancel`) no longer finds its token.
    fn abort_pending_cancel(&mut self, terminal_view_id: EntityId) {
        if let Some(pending) = self
            .ctrl_c_cancel_state
            .get_mut(&terminal_view_id)
            .and_then(|state| state.pending_cancel.take())
        {
            pending.check.abort();
        }
    }

    /// Lets only the transcript, no longer the lack of plugin activity, turn a
    /// pending interrupt keypress into a cancellation.
    fn require_evidence_for_pending_cancel(&mut self, terminal_view_id: EntityId) {
        let Some(pending) = self.pending_cancel_mut(terminal_view_id) else {
            return;
        };
        if pending.probe.is_some() {
            pending.keypress = InterruptKeypress::Possible;
            // Applied after the event that came in since, it would undo that one's status.
            pending.held_tool_complete = None;
        } else {
            self.abort_pending_cancel(terminal_view_id);
        }
    }

    fn pending_cancel_mut(&mut self, terminal_view_id: EntityId) -> Option<&mut PendingCancel> {
        self.ctrl_c_cancel_state
            .get_mut(&terminal_view_id)?
            .pending_cancel
            .as_mut()
    }

    /// Sets `status` to `Cancelled` and emits `StatusChanged`, unless the
    /// session has already moved past `InProgress`/`Blocked` or no longer
    /// exists.
    fn force_cancel(&mut self, terminal_view_id: EntityId, ctx: &mut ModelContext<Self>) {
        let Some(session) = self.sessions.get_mut(&terminal_view_id) else {
            return;
        };
        if !matches!(
            session.status,
            CLIAgentSessionStatus::InProgress | CLIAgentSessionStatus::Blocked { .. }
        ) {
            return;
        }

        session.status = CLIAgentSessionStatus::Cancelled;
        let agent = session.agent;
        let session_context = Box::new(session.session_context.clone());
        ctx.emit(CLIAgentSessionsModelEvent::StatusChanged {
            terminal_view_id,
            agent,
            status: CLIAgentSessionStatus::Cancelled,
            session_context,
        });
    }

    /// Whether Ctrl-C cancellation has already resolved (`Cancelled`) or is
    /// still pending (the grace window is armed) for this session. Only
    /// used by tests.
    #[cfg(test)]
    pub(crate) fn has_pending_or_resolved_ctrl_c_cancel(&self, terminal_view_id: EntityId) -> bool {
        if matches!(
            self.sessions.get(&terminal_view_id).map(|s| &s.status),
            Some(CLIAgentSessionStatus::Cancelled)
        ) {
            return true;
        }
        self.ctrl_c_cancel_state
            .get(&terminal_view_id)
            .is_some_and(|state| state.pending_cancel.is_some())
    }

    pub fn open_input(
        &mut self,
        terminal_view_id: EntityId,
        entrypoint: CLIAgentInputEntrypoint,
        previous_input_config: InputConfig,
        previous_was_lock_set_with_empty_buffer: bool,
        should_auto_toggle_input: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(session) = self.sessions.get_mut(&terminal_view_id) else {
            return;
        };

        let previous_input_state = session.input_state;
        session.input_state = CLIAgentInputState::Open {
            entrypoint,
            previous_input_config,
            previous_was_lock_set_with_empty_buffer,
        };
        session.should_auto_toggle_input = should_auto_toggle_input;

        ctx.emit(CLIAgentSessionsModelEvent::InputSessionChanged {
            terminal_view_id,
            agent: session.agent,
            previous_input_state,
            new_input_state: session.input_state,
        });
    }

    pub fn close_input(
        &mut self,
        terminal_view_id: EntityId,
        should_auto_toggle_input: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(session) = self.sessions.get_mut(&terminal_view_id) else {
            return;
        };
        if session.input_state == CLIAgentInputState::Closed {
            return;
        }

        let previous_input_state = session.input_state;
        session.input_state = CLIAgentInputState::Closed;
        session.should_auto_toggle_input = should_auto_toggle_input;
        ctx.emit(CLIAgentSessionsModelEvent::InputSessionChanged {
            terminal_view_id,
            agent: session.agent,
            previous_input_state,
            new_input_state: CLIAgentInputState::Closed,
        });
    }

    pub fn set_session(
        &mut self,
        terminal_view_id: EntityId,
        session: CLIAgentSession,
        ctx: &mut ModelContext<Self>,
    ) {
        let agent = session.agent;
        // Close any open rich input before replacing, so subscribers can
        // restore input config before the session ends.
        self.close_input(terminal_view_id, false, ctx);
        // A fresh session must re-observe `prompt_submit` before Ctrl-C can
        // arm, and any pending window belonged to the session being replaced.
        self.abort_pending_cancel(terminal_view_id);
        self.ctrl_c_cancel_state.remove(&terminal_view_id);
        if let Some(old) = self.sessions.insert(terminal_view_id, session) {
            ctx.emit(CLIAgentSessionsModelEvent::Ended {
                terminal_view_id,
                agent: old.agent,
            });
        }

        ctx.emit(CLIAgentSessionsModelEvent::Started {
            terminal_view_id,
            agent,
        });
    }

    /// Records that an auto plugin operation (install or update) failed for the given agent/host.
    /// `remote_host` is `None` for local sessions, `Some("user@hostname")` for remote.
    #[cfg(not(target_family = "wasm"))]
    pub fn record_plugin_auto_failure(&mut self, agent: CLIAgent, remote_host: Option<String>) {
        self.plugin_auto_failures.insert((agent, remote_host));
    }

    /// Saves draft text from the rich input composer for the given terminal.
    /// Stores `None` for empty or whitespace-only text.
    pub fn set_draft(&mut self, terminal_view_id: EntityId, text: String) {
        if let Some(session) = self.sessions.get_mut(&terminal_view_id) {
            session.draft_text = if text.trim().is_empty() {
                None
            } else {
                Some(text)
            };
        }
    }

    /// Clears any saved draft text for the given terminal.
    pub fn clear_draft(&mut self, terminal_view_id: EntityId) {
        if let Some(session) = self.sessions.get_mut(&terminal_view_id) {
            session.draft_text = None;
        }
    }

    /// Returns and clears the draft text for the given terminal, if any.
    pub fn take_draft(&mut self, terminal_view_id: EntityId) -> Option<String> {
        self.sessions
            .get_mut(&terminal_view_id)
            .and_then(|s| s.draft_text.take())
    }

    /// Whether an auto plugin operation has previously failed for this agent on this host.
    pub fn has_plugin_auto_failed(&self, agent: CLIAgent, remote_host: &Option<String>) -> bool {
        self.plugin_auto_failures
            .contains(&(agent, remote_host.clone()))
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
