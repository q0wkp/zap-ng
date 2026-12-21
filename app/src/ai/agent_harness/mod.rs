//! Choosing and switching the agent of an agent-view conversation.
//!
//! The setting [`AgentHarnessDefault`] decides which agent a new conversation starts with. A
//! conversation records the agent it is currently on; picking another one is a pending switch
//! until the next prompt is sent (or the next queued prompt fires), so nothing starts merely
//! because the user picked it. The switch banner lives in the agent view and the same state drives
//! the selector in the input footer and `/harness`.
//!
//! The local ACP run itself is hosted by [`AgentHarnessModel::start_run`] in the conversation's
//! own pane; the conversation renderer is the existing external-harness controller.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ai_types::AIConversationId;
use settings::Setting;
use warp_cli::agent::{Harness, HarnessTransport};
use warpui::{AppContext, Entity, ModelContext, ModelHandle, SingletonEntity, ViewHandle};

use crate::ai::agent_sdk::driver::harness::{
    TransportFallbackReason, apply_transport_fallback, harness_kind,
};
use crate::ai::agent_sdk::driver::terminal::TerminalDriver;
use crate::ai::agent_sdk::driver::{AgentDriver, AgentDriverOptions, AgentRunPrompt, Task};
use crate::ai::blocklist::BlocklistAIHistoryModel;
use crate::persistence::read_harness_session;
use crate::settings::{AISettings, AgentHarnessDefault};
use crate::terminal::TerminalView;

mod handover;

pub use handover::HandoverContext;

use self::handover::conversation_handover;

/// How many tokens of conversation a newly started agent is given before the handover is
/// compacted to its newest turns. It is deliberately below the usual context windows so the
/// prompt and the agent's own reply have room.
pub const HANDOVER_TOKEN_LIMIT: usize = 100_000;

/// How long an interface-hosted external run stays alive after its turn. The run's ACP session
/// must remain open to take the conversation's next prompt, and switching away ends it explicitly
/// by closing its prompt sink; this window only reclaims a run the person left unattended.
const INTERFACE_RUN_IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// The agents a conversation can run with from the interface. Gemini and Pi stay CLI-only because
/// the interface's setting and selector offer exactly the agents the ACP transport serves here:
/// ZapNG's own agent, Claude Code, and Codex.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentHarnessChoice {
    ZapNG,
    Claude,
    Codex,
}

/// Whether the ask picker belongs to a conversation: only with the "Ask every time" setting, and
/// only when the conversation has not started and has no agent session yet.
pub fn should_ask_for_new_conversation(
    setting: AgentHarnessDefault,
    exchange_count: usize,
    has_record: bool,
) -> bool {
    setting == AgentHarnessDefault::AskEveryTime && exchange_count == 0 && !has_record
}

impl AgentHarnessChoice {
    pub const ALL: [AgentHarnessChoice; 3] = [
        AgentHarnessChoice::ZapNG,
        AgentHarnessChoice::Claude,
        AgentHarnessChoice::Codex,
    ];

    pub fn harness(self) -> Harness {
        match self {
            AgentHarnessChoice::ZapNG => Harness::Oz,
            AgentHarnessChoice::Claude => Harness::Claude,
            AgentHarnessChoice::Codex => Harness::Codex,
        }
    }

    pub fn from_harness(harness: Harness) -> Option<Self> {
        match harness {
            Harness::Oz => Some(Self::ZapNG),
            Harness::Claude => Some(Self::Claude),
            Harness::Codex => Some(Self::Codex),
            Harness::OpenCode
            | Harness::Gemini
            | Harness::Pi
            | Harness::Antigravity
            | Harness::Unknown => None,
        }
    }

    /// Parses the name accepted by `/harness <agent>`.
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "zapng" | "zap-ng" => Some(Self::ZapNG),
            "claude" | "claude-code" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            _ => None,
        }
    }

    pub fn config_name(self) -> &'static str {
        match self {
            AgentHarnessChoice::ZapNG => "zapng",
            AgentHarnessChoice::Claude => Harness::Claude.config_name(),
            AgentHarnessChoice::Codex => Harness::Codex.config_name(),
        }
    }

    /// The names `/harness` completes to.
    pub fn completion_names() -> [&'static str; 3] {
        ["zapng", "claude", "codex"]
    }

    pub fn from_setting(setting: AgentHarnessDefault) -> Option<Self> {
        match setting {
            AgentHarnessDefault::ZapNG => Some(Self::ZapNG),
            AgentHarnessDefault::Claude => Some(Self::Claude),
            AgentHarnessDefault::Codex => Some(Self::Codex),
            AgentHarnessDefault::AskEveryTime => None,
        }
    }
}

/// Per-conversation selection state.
#[derive(Clone, Debug, Default)]
pub struct ConversationAgentState {
    /// The agent the conversation is on. `None` only while the ask picker waits for its answer.
    current: Option<Harness>,
    /// The agent chosen but not yet started.
    pending: Option<Harness>,
    /// The "Ask every time" picker is waiting for an answer on a new conversation.
    asking: bool,
    /// The switch banner was dismissed.
    banner_dismissed: bool,
    /// The external harness run currently hosted for this conversation.
    running: Option<Harness>,
}

impl ConversationAgentState {
    pub fn current(&self) -> Option<Harness> {
        self.current
    }

    pub fn pending(&self) -> Option<Harness> {
        self.pending
    }

    pub fn is_asking(&self) -> bool {
        self.asking
    }

    pub fn is_banner_visible(&self) -> bool {
        self.pending.is_some() && !self.banner_dismissed
    }

    pub fn running(&self) -> Option<Harness> {
        self.running
    }
}

/// Events published when a conversation's agent selection changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentHarnessEvent {
    Selection { conversation_id: AIConversationId },
    BannerVisibility { conversation_id: AIConversationId },
    RunState { conversation_id: AIConversationId },
}

/// The app-wide selection model. It is UI state and persistence glue; the ACP transport stays in
/// `agent_sdk`.
pub struct AgentHarnessModel {
    states: HashMap<AIConversationId, ConversationAgentState>,
    /// The driver of a conversation's current external run, kept alive until the next run
    /// replaces it. A finished driver stays here rather than being dropped from inside its own
    /// completion callback.
    runs: HashMap<AIConversationId, ModelHandle<AgentDriver>>,
}

impl Entity for AgentHarnessModel {
    type Event = AgentHarnessEvent;
}

impl SingletonEntity for AgentHarnessModel {}

impl Default for AgentHarnessModel {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentHarnessModel {
    pub fn new() -> Self {
        Self {
            states: HashMap::new(),
            runs: HashMap::new(),
        }
    }

    /// The state of `conversation_id`, creating it from the conversation's history and the default
    /// agent setting the first time it is asked for.
    pub fn state(
        &mut self,
        conversation_id: AIConversationId,
        app: &AppContext,
    ) -> &ConversationAgentState {
        self.ensure_state(conversation_id, app);
        self.states
            .get(&conversation_id)
            .expect("state was just initialized")
    }

    /// The state if it was already initialized for this conversation, without creating it. View
    /// rendering uses this; the views initialize the state from a model update instead.
    pub fn state_if_initialized(
        &self,
        conversation_id: AIConversationId,
    ) -> Option<&ConversationAgentState> {
        self.states.get(&conversation_id)
    }

    fn ensure_state(&mut self, conversation_id: AIConversationId, app: &AppContext) {
        if self.states.contains_key(&conversation_id) {
            return;
        }
        let exchange_count = BlocklistAIHistoryModel::as_ref(app)
            .conversation(&conversation_id)
            .map_or(0, |conversation| conversation.exchange_count());
        let recorded = read_harness_session(conversation_id);
        let setting = *AISettings::as_ref(app).agent_harness_default.value();
        let is_new_conversation = exchange_count == 0 && recorded.is_none();
        let state = if is_new_conversation {
            match AgentHarnessChoice::from_setting(setting) {
                Some(choice) => ConversationAgentState {
                    current: Some(choice.harness()),
                    ..Default::default()
                },
                None => ConversationAgentState {
                    asking: true,
                    ..Default::default()
                },
            }
        } else {
            // An existing conversation keeps the agent it was running with; the setting only
            // decides new conversations.
            ConversationAgentState {
                current: Some(recorded.map_or(Harness::Oz, |record| record.harness)),
                ..Default::default()
            }
        };
        self.states.insert(conversation_id, state);
    }

    /// Picks an agent for a conversation. Picking the current agent cancels a pending switch.
    pub fn select(
        &mut self,
        conversation_id: AIConversationId,
        choice: AgentHarnessChoice,
        ctx: &mut ModelContext<Self>,
    ) {
        self.ensure_state(conversation_id, ctx);
        let harness = choice.harness();
        let mut banner_changed = false;
        if let Some(state) = self.states.get_mut(&conversation_id) {
            if state.current.is_none() {
                state.current = Some(harness);
                state.asking = false;
            } else if state.current == Some(harness) {
                banner_changed = state.pending.take().is_some();
                state.banner_dismissed = false;
            } else {
                let was_visible = state.is_banner_visible();
                state.pending = Some(harness);
                state.banner_dismissed = false;
                banner_changed = !was_visible;
            }
        }
        ctx.emit(AgentHarnessEvent::Selection { conversation_id });
        if banner_changed {
            ctx.emit(AgentHarnessEvent::BannerVisibility { conversation_id });
        }
        ctx.notify();
    }

    /// Answers the "Ask every time" picker. It is the same choice as the selector, but the picker
    /// has no current agent yet.
    pub fn answer_ask(
        &mut self,
        conversation_id: AIConversationId,
        choice: AgentHarnessChoice,
        ctx: &mut ModelContext<Self>,
    ) {
        self.select(conversation_id, choice, ctx);
    }

    /// Whether the ask picker is waiting for this conversation. Only the "Ask every time" setting
    /// creates this state, and only for a conversation that has not started.
    pub fn should_ask(&mut self, conversation_id: AIConversationId, app: &AppContext) -> bool {
        self.state(conversation_id, app).is_asking()
    }

    pub fn banner_visible(&mut self, conversation_id: AIConversationId, app: &AppContext) -> bool {
        self.state(conversation_id, app).is_banner_visible()
    }

    pub fn pending(
        &mut self,
        conversation_id: AIConversationId,
        app: &AppContext,
    ) -> Option<Harness> {
        self.state(conversation_id, app).pending()
    }

    pub fn dismiss_banner(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        self.ensure_state(conversation_id, ctx);
        if let Some(state) = self.states.get_mut(&conversation_id) {
            state.banner_dismissed = true;
        }
        ctx.emit(AgentHarnessEvent::BannerVisibility { conversation_id });
        ctx.notify();
    }

    /// Makes the pending switch current and returns the agent the next prompt goes to. Choosing
    /// an agent does not start it; the caller starts it when it sends the prompt.
    pub fn activate_for_send(
        &mut self,
        conversation_id: AIConversationId,
        app: &AppContext,
    ) -> Harness {
        self.ensure_state(conversation_id, app);
        let Some(state) = self.states.get_mut(&conversation_id) else {
            return Harness::Oz;
        };
        if let Some(pending) = state.pending.take() {
            state.current = Some(pending);
            state.banner_dismissed = false;
        }
        if state.current.is_none() {
            state.current = Some(Harness::Oz);
            state.asking = false;
        }
        state.current.unwrap_or(Harness::Oz)
    }

    /// Records that the conversation was handed back to ZapNG's own agent.
    pub fn note_native_send(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        self.ensure_state(conversation_id, ctx);
        if let Some(state) = self.states.get_mut(&conversation_id) {
            state.current = Some(Harness::Oz);
            state.pending = None;
            state.banner_dismissed = false;
            state.running = None;
            state.asking = false;
        }
        ctx.emit(AgentHarnessEvent::Selection { conversation_id });
        ctx.emit(AgentHarnessEvent::BannerVisibility { conversation_id });
        ctx.notify();
    }

    pub fn note_run_started(
        &mut self,
        conversation_id: AIConversationId,
        harness: Harness,
        ctx: &mut ModelContext<Self>,
    ) {
        self.ensure_state(conversation_id, ctx);
        if let Some(state) = self.states.get_mut(&conversation_id) {
            state.current = Some(harness);
            state.pending = None;
            state.banner_dismissed = false;
            state.asking = false;
            state.running = Some(harness);
        }
        ctx.emit(AgentHarnessEvent::RunState { conversation_id });
        ctx.emit(AgentHarnessEvent::BannerVisibility { conversation_id });
        ctx.notify();
    }

    fn note_run_finished(
        &mut self,
        conversation_id: AIConversationId,
        harness: Harness,
        ctx: &mut ModelContext<Self>,
    ) {
        if let Some(state) = self.states.get_mut(&conversation_id)
            && state.running == Some(harness)
        {
            state.running = None;
        }
        ctx.emit(AgentHarnessEvent::RunState { conversation_id });
        ctx.notify();
    }

    /// Records that the external run the conversation was on has ended because the switch to
    /// another agent has taken effect, and tells its driver to shut down now. The CLI session
    /// stays recorded for a later resume.
    ///
    /// The driver would otherwise keep its bridge process in the pane until the interface run's
    /// idle window elapsed, and the next agent's preflight command would queue behind it.
    pub(crate) fn note_run_ended(
        &mut self,
        conversation_id: AIConversationId,
        harness: Harness,
        ctx: &mut ModelContext<Self>,
    ) {
        if let Some(run) = self.runs.get(&conversation_id).cloned() {
            run.update(ctx, |driver, _| driver.end_harness_run());
        }
        self.note_run_finished(conversation_id, harness, ctx);
    }

    /// Reverts a switch whose new agent could not start: the conversation stays on the agent it
    /// was on before the switch, and no run is recorded for it.
    pub(crate) fn note_switch_failed(
        &mut self,
        conversation_id: AIConversationId,
        previous: Option<Harness>,
        ctx: &mut ModelContext<Self>,
    ) {
        self.ensure_state(conversation_id, ctx);
        if let Some(state) = self.states.get_mut(&conversation_id) {
            state.current = Some(previous.unwrap_or(Harness::Oz));
            state.pending = None;
            state.running = None;
            state.asking = false;
            state.banner_dismissed = false;
        }
        ctx.emit(AgentHarnessEvent::Selection { conversation_id });
        ctx.emit(AgentHarnessEvent::RunState { conversation_id });
        ctx.emit(AgentHarnessEvent::BannerVisibility { conversation_id });
        ctx.notify();
    }

    /// The harness whose run currently owns the conversation's turns, if any.
    pub fn running(
        &mut self,
        conversation_id: AIConversationId,
        app: &AppContext,
    ) -> Option<Harness> {
        self.state(conversation_id, app).running()
    }

    /// Whether `driver` is still the run host of `conversation_id` and that run is the one the
    /// conversation is on. A run that was replaced by a newer one, or ended by a switch, must not
    /// report its result against the newer run.
    fn is_current_run(
        &self,
        conversation_id: AIConversationId,
        harness: Harness,
        driver: &ModelHandle<AgentDriver>,
    ) -> bool {
        self.runs.get(&conversation_id) == Some(driver)
            && self
                .states
                .get(&conversation_id)
                .is_some_and(|state| state.running() == Some(harness))
    }

    /// Builds the handover for `harness` in `conversation_id`.
    ///
    /// A harness with a recorded session here gets only the turns after the ones it saw; one with
    /// no session gets the whole conversation. The text is the projection ZapNG's own agent
    /// would see: a completed compaction contributes its summary, and a conversation longer than
    /// the target's budget is compacted to its newest turns before it is handed over.
    pub fn handover_for(
        &self,
        conversation_id: AIConversationId,
        harness: Harness,
        working_dir: &Path,
        token_limit: usize,
        app: &AppContext,
    ) -> Option<HandoverContext> {
        let conversation = BlocklistAIHistoryModel::as_ref(app).conversation(&conversation_id)?;
        let record = crate::persistence::read_harness_session_for(conversation_id, harness)
            .filter(|record| record.working_directory == working_dir);
        conversation_handover(conversation, record.as_ref(), token_limit)
    }

    /// Hosts an external agent run in `terminal_view`, the conversation's own pane. The run uses
    /// the recorded session for this harness when there is one, and is given `handover` when it
    /// has not seen the conversation's earlier turns.
    #[allow(clippy::too_many_arguments)]
    pub fn start_run(
        &mut self,
        conversation_id: AIConversationId,
        harness: Harness,
        previous: Option<Harness>,
        prompt: String,
        handover: Option<String>,
        working_dir: PathBuf,
        terminal_view: ViewHandle<TerminalView>,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), String> {
        if !crate::auth::AuthStateProvider::as_ref(ctx)
            .get()
            .is_logged_in()
        {
            return Err(crate::ai::agent_sdk::driver::AgentDriverError::NotLoggedIn.to_string());
        }
        let mut kind =
            harness_kind(harness, HarnessTransport::Acp).map_err(|error| error.to_string())?;
        let mut transport = HarnessTransport::Acp;
        let fallback: Option<TransportFallbackReason> =
            apply_transport_fallback(&mut kind, &mut transport)
                .map_err(|error| error.to_string())?;
        if fallback.is_some() {
            log::warn!(
                "No ACP adapter for {harness}; the interface run falls back to the terminal transport"
            );
        }

        let resume_requested =
            crate::persistence::read_harness_session_for(conversation_id, harness)
                .is_some_and(|record| record.working_directory == working_dir);
        let options = AgentDriverOptions {
            working_dir: working_dir.clone(),
            task_id: None,
            parent_run_id: None,
            should_share: false,
            idle_on_complete: Some(INTERFACE_RUN_IDLE_TIMEOUT),
            secrets: Default::default(),
            selected_harness: harness,
            harness_transport: transport,
            harness_transport_fallback: fallback,
            resume_conversation_id: Some(conversation_id),
            handover_context: handover,
            resume_requested,
            third_party_harness_model_id: None,
            strict_mcp_startup: false,
            mcp_startup_timeout: None,
            hooks: Default::default(),
        };
        let failure_view = terminal_view.clone();
        let terminal_driver = TerminalDriver::create_from_existing_view(terminal_view, ctx);
        let driver_handle = ctx.add_model(|ctx| {
            AgentDriver::new_with_terminal_driver(options, terminal_driver, ctx)
                .expect("could not initialize a local agent driver")
        });
        self.runs.insert(conversation_id, driver_handle.clone());
        self.note_run_started(conversation_id, harness, ctx);

        let exchanges_before = BlocklistAIHistoryModel::as_ref(ctx)
            .conversation(&conversation_id)
            .map_or(0, |conversation| conversation.exchange_count());
        let task = Task {
            prompt: AgentRunPrompt::Local(prompt.clone()),
            model: None,
            profile: None,
            mcp_specs: Vec::new(),
            harness: kind,
        };
        let run_handle = driver_handle.clone();
        driver_handle.update(ctx, |driver, ctx| {
            let run = driver.run(task, ctx);
            ctx.spawn(run, move |_, result, ctx| {
                // A run that a switch already ended, or a newer run replaced, no longer owns the
                // conversation: its result must not clear the new run or report a failure on it.
                let is_current = AgentHarnessModel::handle(ctx).update(ctx, |model, _| {
                    model.is_current_run(conversation_id, harness, &run_handle)
                });
                if !is_current {
                    log::info!(
                        "External harness {harness} run in conversation {conversation_id} finished after it was replaced; ignoring its result"
                    );
                    return;
                }
                let Err(error) = &result else {
                    AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                        model.note_run_finished(conversation_id, harness, ctx);
                    });
                    return;
                };
                log::warn!(
                    "External harness {harness} run in conversation {conversation_id} ended with an error: {error}"
                );
                let exchanges_after = BlocklistAIHistoryModel::as_ref(ctx)
                    .conversation(&conversation_id)
                    .map_or(0, |conversation| conversation.exchange_count());
                if exchanges_after > exchanges_before {
                    // The run had already opened a turn, so this is not a failed start: do not
                    // hand the prompt back as if nothing had been sent.
                    AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                        model.note_run_finished(conversation_id, harness, ctx);
                    });
                    return;
                }
                // The adapter can fail after `start_run` returned: the bridge started and the
                // handshake then failed. Surface it the same way as a synchronous start failure,
                // so the conversation stays on its previous agent and the prompt is not lost.
                AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                    model.note_switch_failed(conversation_id, previous, ctx);
                });
                let error = error.to_string();
                let _ = failure_view.try_update(ctx, |view, ctx| {
                    view.ai_controller().update(ctx, |controller, ctx| {
                        controller.show_harness_start_failure(
                            conversation_id,
                            harness,
                            previous,
                            &prompt,
                            &error,
                            ctx,
                        );
                    });
                });
            });
        });
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
