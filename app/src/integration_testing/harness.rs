//! Integration-test helpers for the per-conversation agent choice.
//!
//! The selection model and the conversation history are internal to the app, so the integration
//! tests reach them through these small wrappers. Everything here only reads or invokes the same
//! model updates the interface uses; the tests still drive the window's input and settings.

use ai::llm_id::LLMId;
use ai_types::AIConversationId;
use cloud_object_models::ActionPermission;
use settings::Setting;
use warp_cli::agent::Harness;
use warpui::{App, EntityId, SingletonEntity};

use crate::ai::agent_harness::{AgentHarnessChoice, AgentHarnessModel};
use crate::ai::agent_providers::llm_id;
use crate::ai::blocklist::BlocklistAIHistoryModel;
use crate::ai::execution_profiles::profiles::AIExecutionProfilesModel;
use crate::ai::llms::LLMPreferences;
use crate::settings::{AISettings, AgentProvider, PromptSubmissionMode};

/// The agents the interface can run, mirrored here so the integration crate does not need the
/// private selection enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestHarness {
    ZapNG,
    Claude,
    Codex,
}

impl TestHarness {
    fn from_harness(harness: Harness) -> Self {
        match harness {
            Harness::Claude => Self::Claude,
            Harness::Codex => Self::Codex,
            Harness::Oz
            | Harness::OpenCode
            | Harness::Gemini
            | Harness::Pi
            | Harness::Antigravity
            | Harness::Unknown => Self::ZapNG,
        }
    }

    pub fn harness(self) -> Harness {
        match self {
            Self::ZapNG => Harness::Oz,
            Self::Claude => Harness::Claude,
            Self::Codex => Harness::Codex,
        }
    }

    pub fn choice(self) -> AgentHarnessChoice {
        match self {
            Self::ZapNG => AgentHarnessChoice::ZapNG,
            Self::Claude => AgentHarnessChoice::Claude,
            Self::Codex => AgentHarnessChoice::Codex,
        }
    }
}

/// A read-only snapshot of one conversation's agent selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HarnessState {
    pub current: Option<TestHarness>,
    pub pending: Option<TestHarness>,
    pub asking: bool,
    pub banner_visible: bool,
    pub running: Option<TestHarness>,
}

pub fn active_conversation_id(app: &App, terminal_view_id: EntityId) -> Option<AIConversationId> {
    app.read(|ctx| BlocklistAIHistoryModel::as_ref(ctx).active_conversation_id(terminal_view_id))
}

pub fn exchange_count(app: &App, terminal_view_id: EntityId) -> usize {
    app.read(|ctx| {
        BlocklistAIHistoryModel::as_ref(ctx)
            .active_conversation_id(terminal_view_id)
            .and_then(|id| BlocklistAIHistoryModel::as_ref(ctx).conversation(&id))
            .map_or(0, |conversation| conversation.exchange_count())
    })
}

/// The selection state of the conversation the terminal view is on, if it has one.
pub fn state(app: &mut App, terminal_view_id: EntityId) -> Option<HarnessState> {
    let conversation_id = active_conversation_id(app, terminal_view_id)?;
    let handle = AgentHarnessModel::handle(app);
    handle
        .update(app, |model, ctx| {
            let state = model.state(conversation_id, ctx);
            HarnessState {
                current: state.current().map(TestHarness::from_harness),
                pending: state.pending().map(TestHarness::from_harness),
                asking: state.is_asking(),
                banner_visible: state.is_banner_visible(),
                running: state.running().map(TestHarness::from_harness),
            }
        })
        .into()
}

/// Selects an agent through the same model update the footer selector and `/harness` use.
pub fn select(app: &mut App, terminal_view_id: EntityId, choice: AgentHarnessChoice) {
    if let Some(conversation_id) = active_conversation_id(app, terminal_view_id) {
        AgentHarnessModel::handle(app).update(app, |model, ctx| {
            model.select(conversation_id, choice, ctx);
        });
    }
}

/// Answers the "Ask every time" picker.
pub fn answer_ask(app: &mut App, terminal_view_id: EntityId, choice: AgentHarnessChoice) {
    if let Some(conversation_id) = active_conversation_id(app, terminal_view_id) {
        AgentHarnessModel::handle(app).update(app, |model, ctx| {
            model.answer_ask(conversation_id, choice, ctx);
        });
    }
}

pub fn dismiss_banner(app: &mut App, terminal_view_id: EntityId) {
    if let Some(conversation_id) = active_conversation_id(app, terminal_view_id) {
        AgentHarnessModel::handle(app).update(app, |model, ctx| {
            model.dismiss_banner(conversation_id, ctx);
        });
    }
}

/// The output of every exchange in the active conversation, formatted as the copy action would.
/// Whether a completed run of `harness` recorded a session this conversation can resume.
pub fn session_recorded(app: &App, terminal_view_id: EntityId, harness: TestHarness) -> bool {
    active_conversation_id(app, terminal_view_id).is_some_and(|conversation_id| {
        crate::persistence::read_harness_session_for(conversation_id, harness.harness()).is_some()
    })
}

pub fn completed_compactions(app: &App, terminal_view_id: EntityId) -> usize {
    app.read(|ctx| {
        BlocklistAIHistoryModel::as_ref(ctx)
            .active_conversation_id(terminal_view_id)
            .and_then(|id| BlocklistAIHistoryModel::as_ref(ctx).conversation(&id))
            .map_or(0, |conversation| {
                conversation.compaction_state.completed().len()
            })
    })
}

pub fn conversation_text(app: &App, terminal_view_id: EntityId) -> String {
    app.read(|ctx| {
        BlocklistAIHistoryModel::as_ref(ctx)
            .active_conversation_id(terminal_view_id)
            .and_then(|id| BlocklistAIHistoryModel::as_ref(ctx).conversation(&id))
            .map(|conversation| {
                conversation
                    .all_exchanges()
                    .iter()
                    .map(|exchange| exchange.format_for_copy(None))
                    .collect::<Vec<_>>()
                    .join("\n\n")
            })
            .unwrap_or_default()
    })
}

/// The latest exchange only, so a test can tell the answer of the turn it just sent from the
/// earlier conversation it was handed.
pub fn last_exchange_text(app: &App, terminal_view_id: EntityId) -> String {
    app.read(|ctx| {
        BlocklistAIHistoryModel::as_ref(ctx)
            .active_conversation_id(terminal_view_id)
            .and_then(|id| BlocklistAIHistoryModel::as_ref(ctx).conversation(&id))
            .and_then(|conversation| conversation.latest_exchange())
            .map(|exchange| exchange.format_for_copy(None))
            .unwrap_or_default()
    })
}

pub fn byop_model_id(provider_id: &str, model_id: &str) -> String {
    llm_id::encode(provider_id, model_id).to_string()
}

/// Whether the model is in the list the picker would offer.
pub fn model_available(app: &App, model_id: &str) -> bool {
    app.read(|ctx| LLMPreferences::as_ref(ctx).is_available_agent_mode_llm(&LLMId::from(model_id)))
}

/// Configures the single provider the fake model server stands in for, and makes its model the
/// preferred agent model for the terminal view.
pub fn install_test_provider(
    app: &mut App,
    terminal_view_id: EntityId,
    provider: AgentProvider,
    model_id: &str,
) {
    AISettings::handle(app).update(app, |settings, ctx| {
        settings
            .agent_providers
            .set_value(vec![provider], ctx)
            .expect("the test provider should be stored");
    });
    LLMPreferences::handle(app).update(app, |preferences, ctx| {
        preferences.refresh_byop_models(ctx);
    });
    LLMPreferences::handle(app).update(app, |preferences, ctx| {
        preferences.update_preferred_agent_mode_llm(&LLMId::from(model_id), terminal_view_id, ctx);
    });
}

/// Sets the default agent for new conversations, bypassing the settings page for tests whose
/// subject is not the setting itself.
pub fn set_default_agent(app: &mut App, value: crate::settings::AgentHarnessDefault) {
    AISettings::handle(app).update(app, |settings, ctx| {
        settings
            .agent_harness_default
            .set_value(value, ctx)
            .expect("the default agent should be stored");
    });
}

/// Has the terminal's new conversations start with auto-approve on, so that a permission request
/// of an agent does not stop a test about something else.
pub fn auto_approve_new_conversations(app: &mut App, terminal_view_id: EntityId) {
    BlocklistAIHistoryModel::handle(app).update(app, |history, ctx| {
        // No conversation has this id: only the ones to come are meant.
        let conversation_id = AIConversationId::new();
        history.enable_autoexecute_override_for_terminal_surface(
            &conversation_id,
            terminal_view_id,
            ctx,
        );
    });
}

/// Sets the prompt submission behavior used when a prompt arrives while the agent is answering.
pub fn set_prompt_submission_mode(app: &mut App, mode: PromptSubmissionMode) {
    AISettings::handle(app).update(app, |settings, ctx| {
        settings
            .default_prompt_submission_mode
            .set_value(mode, ctx)
            .expect("the prompt submission mode should be stored");
    });
}

/// Gives the agent permission to read files without an approval card, so a read-files tool call
/// completes on its own.
pub fn allow_file_reads(app: &mut App) {
    AIExecutionProfilesModel::handle(app).update(app, |profiles, ctx| {
        let profile_id = profiles.default_profile_id();
        profiles.set_read_files(&profile_id, &ActionPermission::AlwaysAllow, ctx);
    });
}

/// Gives the agent permission to run the tool call the scripted provider asks for without an
/// approval card, so the turn completes on its own.
pub fn allow_tool_execution(app: &mut App) {
    AIExecutionProfilesModel::handle(app).update(app, |profiles, ctx| {
        let profile_id = profiles.default_profile_id();
        profiles.set_execute_commands(&profile_id, &ActionPermission::AlwaysAllow, ctx);
    });
}
