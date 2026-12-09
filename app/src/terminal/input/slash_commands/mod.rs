// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: removed the Windows-only WSL path tests; renamed the Warp and Zap names to ZapNG.

mod data_source;
mod mixer;
mod search_item;
mod view;

#[cfg(feature = "local_fs")]
use std::path::PathBuf;

use ai::skills::SkillReference;
pub use data_source::*;
pub use mixer::{SlashCommandMixer, build_slash_command_mixer, slash_command_query};
pub use view::{CloseReason, InlineSlashCommandView, SlashCommandsEvent};
use warp_core::features::FeatureFlag;
use warp_core::send_telemetry_from_ctx;
use warp_core::ui::appearance::Appearance;
#[cfg(feature = "local_fs")]
use warp_util::path::{CleanPathResult, LineAndColumnArg, expand_session_home};
use warpui::clipboard::ClipboardContent;
use warpui::{AppContext, SingletonEntity, ViewContext};

use crate::TelemetryEvent;
use crate::ai::agent::conversation::AIConversationId;
use crate::ai::blocklist::agent_view::{
    AgentViewEntryOrigin, DismissalStrategy, ENTER_OR_EXIT_CONFIRMATION_WINDOW, EphemeralMessage,
};
use crate::ai::blocklist::{
    BlocklistAIHistoryModel, PendingAttachment, QueuedQuery, QueuedQueryId, QueuedQueryModel,
    QueuedQueryOrigin, SlashCommandRequest, drive_object_attachment_for_reference,
};
use crate::ai::conversation_rename::rename_conversation;
use crate::cloud_object::ObjectType;
use crate::cloud_object::model::persistence::CloudModel;
use crate::code_review::telemetry_event::CodeReviewPaneEntrypoint;
use crate::search::slash_command_menu::static_commands::Availability;
use crate::search::slash_command_menu::static_commands::commands::{self, COMMAND_REGISTRY};
use crate::search::slash_command_menu::{SlashCommandId, StaticCommand};
use crate::server::ids::SyncId;
use crate::server::telemetry::SlashCommandAcceptedDetails;
use crate::settings::AISettings;
use crate::terminal::input::decorations::InputBackgroundJobOptions;
use crate::terminal::input::inline_menu::{InlineMenuAction, InlineMenuType};
use crate::terminal::input::message_bar::Message;
use crate::terminal::input::models::InlineModelSelectorTab;
use crate::terminal::input::slash_command_model::{
    SlashCommandEntryState, UpdatedSlashCommandModel,
};
use crate::terminal::input::{
    CompletionsTrigger, Event, Input, InputSuggestionsMode, UserQueryMenuAction,
};
#[cfg(feature = "local_fs")]
use crate::terminal::model::session::Session;
use crate::terminal::view::TerminalAction;
use crate::view_components::DismissibleToast;
use crate::workflows::command_parser::compute_workflow_display_data;
use crate::workspace::{ForkedConversationDestination, ToastStack, WorkspaceAction};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcceptSlashCommandOrSavedPrompt {
    SlashCommand {
        id: SlashCommandId,
    },
    SavedPrompt {
        id: SyncId,
    },
    /// A skill selected from browse or search. Contains name (for display/insertion) and path/bundled_skill_id (for execution).
    Skill {
        reference: SkillReference,
        name: String,
    },
}
impl InlineMenuAction for AcceptSlashCommandOrSavedPrompt {
    const MENU_TYPE: InlineMenuType = InlineMenuType::SlashCommands;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlashCommandSelectionBehavior {
    InsertCommandText(String),
    Execute,
}

/// Shared menu-selection policy for static slash commands.
///
/// GUI and TUI both first decide whether accepting a menu row should insert the
/// slash command text for further argument entry, or execute the command
/// immediately. Surface-specific execution remains in `Input::execute_slash_command`
/// for GUI and in `TuiTerminalSessionView::execute_tui_slash_command` for TUI.
pub fn slash_command_selection_behavior(command: &StaticCommand) -> SlashCommandSelectionBehavior {
    if command
        .argument
        .as_ref()
        .is_some_and(|argument| !argument.should_execute_on_selection)
    {
        SlashCommandSelectionBehavior::InsertCommandText(format!("{} ", command.name))
    } else {
        SlashCommandSelectionBehavior::Execute
    }
}

/// Whether an already-open slash command menu should close after the input becomes an exact
/// static-command or skill match.
///
/// This preserves the GUI's existing behavior: exact input stays visible while multiple prior
/// results remain, but a unique match or the start of argument entry closes the menu.
pub fn should_close_slash_command_menu_for_exact_match(
    result_count: usize,
    argument_started: bool,
) -> bool {
    result_count < 2 || argument_started
}

/// Static slash commands that the TUI can execute.
///
/// Converting a registry command to this enum centralizes the supported-command policy and lets
/// the TUI execution path match every supported command exhaustively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuiSlashCommand {
    Agent,
    New,
    Compact,
    Plan,
    CreateNewProject,
    ExportToClipboard,
    ExportToFile,
}

impl TuiSlashCommand {
    /// Classifies a registry command when the TUI supports it.
    pub fn from_static_command(command: &StaticCommand) -> Option<Self> {
        match command.name {
            name if name == commands::AGENT.name => Some(Self::Agent),
            name if name == commands::NEW.name => Some(Self::New),
            name if name == commands::COMPACT.name => Some(Self::Compact),
            name if name == commands::PLAN.name => Some(Self::Plan),
            name if name == commands::CREATE_NEW_PROJECT.name => Some(Self::CreateNewProject),
            name if name == commands::EXPORT_TO_CLIPBOARD.name => Some(Self::ExportToClipboard),
            name if name == commands::EXPORT_TO_FILE.name => Some(Self::ExportToFile),
            _ => None,
        }
    }
}

/// Returns whether TUI can execute or otherwise handle the static slash command today.
///
/// GUI-only actions such as opening settings panes or inline menus should stay hidden until the
/// TUI has equivalent flows.
pub fn slash_command_is_supported_in_tui(command: &StaticCommand) -> bool {
    TuiSlashCommand::from_static_command(command).is_some()
}

/// Records a static slash command accepted from either the GUI or TUI surface.
pub fn record_static_slash_command_accepted(
    command_name: &str,
    is_in_agent_view: bool,
    ctx: &mut AppContext,
) {
    send_telemetry_from_ctx!(
        TelemetryEvent::SlashCommandAccepted {
            command_details: SlashCommandAcceptedDetails::StaticCommand {
                command_name: command_name.to_owned(),
            },
            is_in_agent_view,
        },
        ctx
    );
}

/// Records a saved prompt accepted from either the GUI or TUI slash menu.
pub fn record_saved_prompt_accepted(is_in_agent_view: bool, ctx: &mut AppContext) {
    send_telemetry_from_ctx!(
        TelemetryEvent::SlashCommandAccepted {
            command_details: SlashCommandAcceptedDetails::SavedPrompt,
            is_in_agent_view,
        },
        ctx
    );
}

pub fn saved_prompt_text_for_id(id: &SyncId, ctx: &AppContext) -> Option<String> {
    let workflow = CloudModel::as_ref(ctx).get_workflow(id)?;
    workflow.model().data.is_agent_mode_workflow().then(|| {
        compute_workflow_display_data(&workflow.model().data).command_with_replaced_arguments
    })
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum SlashCommandTrigger {
    Input { cmd_or_ctrl_enter: bool },
    Keybinding,
}

impl SlashCommandTrigger {
    fn cmd_or_ctrl_enter() -> Self {
        Self::Input {
            cmd_or_ctrl_enter: true,
        }
    }

    pub fn input() -> Self {
        Self::Input {
            cmd_or_ctrl_enter: false,
        }
    }

    pub(super) fn keybinding() -> Self {
        Self::Keybinding
    }

    pub fn is_keybinding(&self) -> bool {
        matches!(self, Self::Keybinding)
    }

    fn is_cmd_or_ctrl_enter(&self) -> bool {
        matches!(
            self,
            Self::Input {
                cmd_or_ctrl_enter: true
            }
        )
    }
}

#[cfg(feature = "local_fs")]
fn open_file_command_path(
    session: &Session,
    current_dir: &str,
    raw_arg: &str,
) -> (PathBuf, Option<LineAndColumnArg>) {
    let parsed_path = CleanPathResult::with_line_and_column_number(raw_arg.trim());
    // The argument may contain shell-escaped characters (e.g. `\ ` for spaces) from auto-suggest.
    // Unescape them so the path matches the actual filesystem entry.
    let unescaped_path = session.shell_family().unescape(&parsed_path.path);
    let expanded_path = expand_session_home(
        &unescaped_path,
        session.home_dir(),
        session.path_separators().all,
    );

    let shell_path = session
        .convert_directory_to_typed_path_buf(current_dir.to_owned())
        .join(expanded_path)
        .normalize();
    let file_path = session
        .maybe_convert_to_native_path(&shell_path.to_path())
        .unwrap_or_else(|err| {
            log::warn!("unable to convert /open-file path to native path: {err:?}");
            PathBuf::from(shell_path.to_string_lossy().into_owned())
        });

    (file_path, parsed_path.line_and_column_num)
}

impl Input {
    fn is_slash_command_available(&self, command: &StaticCommand, ctx: &AppContext) -> bool {
        self.slash_command_data_source
            .as_ref(ctx)
            .command_is_active(command, ctx)
    }

    pub(super) fn select_slash_command(
        &mut self,
        command: &StaticCommand,
        trigger: SlashCommandTrigger,
        ctx: &mut ViewContext<Self>,
    ) {
        if !self.is_slash_command_available(command, ctx) {
            return;
        }
        match slash_command_selection_behavior(command) {
            SlashCommandSelectionBehavior::Execute => {
                // TODO (zachbai): this is a hack for Oz launch. Caller
                // should probably be invoking `execute_slash_command` in this case.
                let argument = if command
                    .argument
                    .as_ref()
                    .is_some_and(|arg| arg.should_execute_on_selection)
                    && !self.suggestions_mode_model.as_ref(ctx).is_slash_commands()
                {
                    let trimmed = self.buffer_text(ctx).trim().to_owned();
                    (!trimmed.is_empty()).then_some(trimmed)
                } else {
                    None
                };
                self.execute_slash_command(
                    command,
                    argument.as_ref(),
                    trigger,
                    /*is_queued_prompt*/ false,
                    None,
                    None,
                    ctx,
                );
            }
            SlashCommandSelectionBehavior::InsertCommandText(text) => {
                self.editor.update(ctx, |editor, ctx| {
                    editor.set_buffer_text(&text, ctx);
                });
            }
        }
    }

    pub(super) fn close_slash_commands_menu(&mut self, ctx: &mut ViewContext<Self>) {
        self.suggestions_mode_model.update(ctx, |model, ctx| {
            model.set_mode(InputSuggestionsMode::Closed, ctx);
        });
        ctx.notify();
    }

    pub(super) fn handle_slash_command_model_event(
        &mut self,
        event: &UpdatedSlashCommandModel,
        ctx: &mut ViewContext<Self>,
    ) {
        // Refresh decorations if the slash command detection state changed, since
        // detected commands affect syntax highlighting.
        let new_state = self.slash_command_model.as_ref(ctx).state();
        if event.old_state.is_detected_command() != new_state.is_detected_command() {
            let _ = self
                .debounce_input_background_tx
                .try_send(InputBackgroundJobOptions::default().with_command_decoration());
        }

        match self.slash_command_model.as_ref(ctx).state().clone() {
            SlashCommandEntryState::None => {
                if self.suggestions_mode_model.as_ref(ctx).is_slash_commands() {
                    self.close_slash_commands_menu(ctx);
                }
            }
            SlashCommandEntryState::Composing { .. } => {
                if self.suggestions_mode_model.as_ref(ctx).is_closed() {
                    self.open_slash_commands_menu(ctx);
                } else if !self.suggestions_mode_model.as_ref(ctx).is_slash_commands() {
                    self.slash_command_model.update(ctx, |model, ctx| {
                        model.disable(ctx);
                    });
                }
            }
            SlashCommandEntryState::SlashCommand(detected_command) => {
                // If there is only one result (or zero, but that should be impossible if there is
                // a valid command in the input) OR if the user has started typing arguments, hide
                // the menu.
                if self.suggestions_mode_model.as_ref(ctx).is_slash_commands()
                    && should_close_slash_command_menu_for_exact_match(
                        self.inline_slash_commands_view
                            .as_ref(ctx)
                            .result_count(ctx),
                        detected_command.argument.is_some(),
                    )
                {
                    self.close_slash_commands_menu(ctx);
                }

                if detected_command.command.auto_enter_ai_mode
                    || !FeatureFlag::AgentView.is_enabled()
                {
                    self.enter_ai_mode(ctx);
                }

                if detected_command.command.name == commands::EDIT.name
                    && detected_command
                        .argument
                        .as_ref()
                        .is_some_and(|argument| argument.is_empty())
                    && self.suggestions_mode_model.as_ref(ctx).is_closed()
                {
                    self.open_completion_suggestions(CompletionsTrigger::SlashCommandAutoOpen, ctx);
                }
            }
            SlashCommandEntryState::SkillCommand(detected_skill) => {
                // Hide the menu once the user has started typing the prompt
                if self.suggestions_mode_model.as_ref(ctx).is_slash_commands()
                    && should_close_slash_command_menu_for_exact_match(
                        self.inline_slash_commands_view
                            .as_ref(ctx)
                            .result_count(ctx),
                        detected_skill.argument.is_some(),
                    )
                {
                    self.close_slash_commands_menu(ctx);
                }

                // Skill commands always require AI mode
                self.enter_ai_mode(ctx);
            }
        }
    }

    pub(crate) fn handle_slash_commands_menu_event(
        &mut self,
        event: &SlashCommandsEvent,
        ctx: &mut ViewContext<Self>,
    ) {
        match event {
            SlashCommandsEvent::Close(reason) => {
                if reason.is_manual_dismissal() {
                    self.slash_command_model.update(ctx, |model, ctx| {
                        model.disable(ctx);
                    });
                }

                self.suggestions_mode_model.update(ctx, |model, ctx| {
                    model.set_mode(InputSuggestionsMode::Closed, ctx);
                });
                ctx.notify();
            }
            SlashCommandsEvent::SelectedSavedPrompt { id } => {
                let Some(workflow) = CloudModel::as_ref(ctx).get_workflow(id).cloned() else {
                    log::warn!("Tried to execute workflow for id {id:?} but it does not exist");
                    return;
                };
                let is_in_agent_view = FeatureFlag::AgentView.is_enabled()
                    && self.agent_view_controller.as_ref(ctx).is_fullscreen();
                record_saved_prompt_accepted(is_in_agent_view, ctx);

                self.close_slash_commands_menu(ctx);
                self.clear_buffer_and_reset_undo_stack(ctx);
                self.ai_context_model.update(ctx, |model, _ctx| {
                    model.clear_at_context_attachments();
                });

                let workflow_uid = workflow.id.uid();
                let reference = self.at_context_reference_for_display_name(
                    workflow.model().data.name(),
                    &workflow_uid,
                    ctx,
                );
                let attachment =
                    drive_object_attachment_for_reference(&workflow_uid, ObjectType::Workflow, ctx);

                self.enter_ai_mode_for_ai_context_menu_selection(ctx);
                self.ai_context_model.update(ctx, |model, _ctx| {
                    model.register_at_context_attachment(reference.clone(), attachment);
                });
                self.editor.update(ctx, |editor, ctx| {
                    editor.set_buffer_text(&format!("{reference} "), ctx);
                });
                self.focus_input_box(ctx);
            }
            SlashCommandsEvent::SelectedStaticCommand {
                id,
                cmd_or_ctrl_enter,
            } => {
                let Some(command) = COMMAND_REGISTRY.get_command(id) else {
                    return;
                };
                self.select_slash_command(
                    command,
                    SlashCommandTrigger::Input {
                        cmd_or_ctrl_enter: *cmd_or_ctrl_enter,
                    },
                    ctx,
                );
            }
            SlashCommandsEvent::SelectedSkill { name, reference: _ } => {
                // Insert /{skill-name} into the buffer
                self.editor.update(ctx, |editor, ctx| {
                    editor.set_buffer_text(format!("/{name} ").as_str(), ctx);
                });
                self.close_slash_commands_menu(ctx);
            }
        }
    }

    /// Executes the given `command` with `argument`, if any.
    ///
    /// When `is_queued_prompt` is true, this is the first send of a previously queued prompt:
    /// the input buffer is left alone so the user doesn't lose anything they've typed while
    /// the agent was busy.
    ///
    /// Returns `true` if execution was 'handled' (whether or not it resulted in success or failure).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute_slash_command(
        &mut self,
        command: &StaticCommand,
        argument: Option<&String>,
        trigger: SlashCommandTrigger,
        is_queued_prompt: bool,
        queued_conversation_id: Option<AIConversationId>,
        queued_query_id: Option<QueuedQueryId>,
        ctx: &mut ViewContext<Self>,
    ) -> bool {
        fn show_error_toast(message: String, ctx: &mut ViewContext<Input>) {
            let window_id = ctx.window_id();
            ToastStack::handle(ctx).update(ctx, |toast_stack, ctx| {
                toast_stack.add_ephemeral_toast(DismissibleToast::error(message), window_id, ctx);
            });
        }

        // Safety net: commands whose availability requires AI should not execute when AI is
        // globally disabled. They're normally filtered out of the slash command menu, but this
        // protects keybinding-triggered execution where a bound key may still address the command.
        if command.availability.contains(Availability::AI_ENABLED)
            && !AISettings::as_ref(ctx).is_any_ai_enabled(ctx)
        {
            show_error_toast(format!("{} requires AI to be enabled", command.name), ctx);
            return true;
        }

        // Handle the slash command action based on its kind
        match command.name {
            _ if command.name == commands::ADD_MCP.name => {
                ctx.dispatch_typed_action(&TerminalAction::OpenAddMCPPane);
            }
            _ if command.name == commands::ADD_PROMPT.name => {
                ctx.dispatch_typed_action(&TerminalAction::OpenAddPromptPane);
            }
            _ if command.name == commands::ADD_RULE.name => {
                ctx.dispatch_typed_action(&TerminalAction::OpenAddRulePane);
            }
            _ if command.name == commands::NEW.name || command.name == commands::AGENT.name => {
                if !self
                    .ai_context_model
                    .as_ref(ctx)
                    .can_start_new_conversation()
                {
                    self.ephemeral_message_model.update(ctx, |model, ctx| {
                        let appearance = Appearance::handle(ctx).as_ref(ctx);
                        let message = Message::from_text(crate::t!(
                            "terminal-slash-cannot-start-while-running"
                        ))
                        .with_text_color(appearance.theme().ansi_fg_red());
                        model.show_ephemeral_message(
                            EphemeralMessage::new(
                                message,
                                DismissalStrategy::Timer(ENTER_OR_EXIT_CONFIRMATION_WINDOW),
                            ),
                            ctx,
                        );
                    });
                    return true;
                }
                // Keybindings can be triggered reflexively while users are already in an active
                // conversation, so we gate only this path behind a second-press confirmation.
                // Typed `/agent`/`/new` and slash-menu execution stay single-step by design.
                if trigger.is_keybinding() && self.agent_view_controller.as_ref(ctx).is_active() {
                    let should_start_new_conversation =
                        self.agent_view_controller.update(ctx, |controller, ctx| {
                            controller
                                .should_start_new_conversation_for_keybinding(command.name, ctx)
                        });
                    if !should_start_new_conversation {
                        // Keep the current input/conversation untouched on first press; only the
                        // ephemeral confirmation prompt should change.
                        return true;
                    }
                }

                let prompt = argument.and_then(|argument| {
                    let trimmed = argument.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_owned())
                    }
                });

                ctx.emit(Event::EnterAgentView {
                    initial_prompt: prompt,
                    conversation_id: None,
                    origin: AgentViewEntryOrigin::SlashCommand { trigger },
                });
            }
            _ if command.name == commands::CREATE_DOCKER_SANDBOX.name => {
                ctx.emit(Event::CreateDockerSandbox);
            }
            _ if command.name == commands::CONVERSATIONS.name => {
                if FeatureFlag::AgentView.is_enabled() {
                    self.open_conversation_menu(ctx);
                } else {
                    ctx.dispatch_typed_action(&TerminalAction::OpenConversationsPalette);
                }
            }
            _ if command.name == commands::RENAME_TAB.name => {
                let Some(name) = argument
                    .map(|name| name.trim())
                    .filter(|name| !name.is_empty())
                else {
                    show_error_toast(crate::t!("terminal-slash-rename-tab-needs-name"), ctx);
                    return true;
                };

                ctx.dispatch_typed_action(&WorkspaceAction::SetActiveTabName(name.to_owned()));
            }
            _ if command.name == commands::RENAME_CONVERSATION.name => {
                let Some(conversation_id) = self
                    .ai_context_model
                    .as_ref(ctx)
                    .selected_conversation_id(ctx)
                else {
                    show_error_toast(
                        crate::t!(
                            "terminal-slash-requires-active-conversation",
                            command = "/rename-conversation"
                        ),
                        ctx,
                    );
                    return true;
                };
                rename_conversation(conversation_id, argument.cloned().unwrap_or_default(), ctx);
            }
            _ if command.name == commands::CREATE_NEW_PROJECT.name => {
                if argument.is_none_or(|args| args.is_empty()) {
                    show_error_toast(
                        crate::t!("terminal-slash-create-project-needs-description"),
                        ctx,
                    );
                    return true;
                }

                let args = argument.expect("args are Some()");
                self.initiate_create_new_project(args.to_owned(), ctx);
            }
            _ if command.name == commands::EDIT.name => {
                #[cfg(feature = "local_fs")]
                match argument {
                    Some(args) if !args.is_empty() => {
                        let Some(session_id) = self.active_block_session_id() else {
                            return false;
                        };

                        let Some(session) = self.sessions.as_ref(ctx).get(session_id) else {
                            return false;
                        };

                        if !session.is_local() {
                            let window_id = ctx.window_id();
                            ToastStack::handle(ctx).update(ctx, |toast_stack, ctx| {
                                toast_stack.add_ephemeral_toast(
                                    DismissibleToast::error(crate::t!(
                                        "terminal-slash-open-file-local-only"
                                    )),
                                    window_id,
                                    ctx,
                                );
                            });
                            return false;
                        }

                        let current_dir = self
                            .active_block_metadata
                            .as_ref()
                            .and_then(|metadata| metadata.current_working_directory())
                            .map(str::to_owned);

                        let Some(current_dir) = current_dir else {
                            return false;
                        };

                        let (file_path, line_col) =
                            open_file_command_path(&session, &current_dir, args);

                        match std::fs::metadata(&file_path) {
                            Ok(metadata) if metadata.is_file() => {
                                use crate::util::file::external_editor;

                                ctx.dispatch_typed_action(&TerminalAction::OpenCodeInWarp {
                                    path: file_path,
                                    layout: external_editor::settings::EditorLayout::SplitPane,
                                    line_col,
                                });
                            }
                            Ok(_) => {
                                show_error_toast(
                                    crate::t!("terminal-slash-open-file-not-directory"),
                                    ctx,
                                );
                                return true;
                            }
                            Err(_) => {
                                show_error_toast(
                                    crate::t!(
                                        "terminal-slash-file-not-found",
                                        path = file_path.display().to_string()
                                    ),
                                    ctx,
                                );
                                return true;
                            }
                        }
                    }
                    _ => {
                        use crate::server::telemetry::PaletteSource;

                        ctx.emit(Event::OpenFilesPalette {
                            source: PaletteSource::Keybinding,
                        });
                    }
                }
                #[cfg(not(feature = "local_fs"))]
                {
                    show_error_toast(crate::t!("terminal-slash-open-file-unsupported"), ctx);
                    return true;
                }
            }
            _ if command.name == commands::EXPORT_TO_CLIPBOARD.name => {
                let history = BlocklistAIHistoryModel::handle(ctx);
                let Some(conversation) = history
                    .as_ref(ctx)
                    .active_conversation(self.terminal_view_id)
                else {
                    show_error_toast(crate::t!("terminal-slash-no-conversation-to-export"), ctx);
                    return true;
                };

                let action_model = self.ai_action_model.as_ref(ctx);
                let conversation_text = conversation.export_to_markdown(Some(action_model));

                ctx.clipboard()
                    .write(ClipboardContent::plain_text(conversation_text));

                // Show a toast to confirm the export
                let window_id = ctx.window_id();
                ToastStack::handle(ctx).update(ctx, |toast_stack, ctx| {
                    let toast = DismissibleToast::default(crate::t!(
                        "terminal-slash-exported-to-clipboard"
                    ));
                    toast_stack.add_ephemeral_toast(toast, window_id, ctx);
                });
            }
            _ if command.name == commands::EXPORT_TO_FILE.name => {
                #[cfg(not(target_family = "wasm"))]
                {
                    self.export_conversation_to_file(
                        argument.map(|filename| filename.to_owned()),
                        ctx,
                    );
                }
                #[cfg(target_family = "wasm")]
                {
                    show_error_toast(crate::t!("terminal-slash-export-file-unsupported-web"), ctx);
                    return true;
                }
            }
            _ if command.name == commands::CHANGELOG.name => {
                if !FeatureFlag::Changelog.is_enabled() {
                    return false;
                }
                ctx.dispatch_typed_action(&WorkspaceAction::ViewLatestChangelog);
            }
            _ if command.name == commands::OPEN_CODE_REVIEW.name => {
                ctx.dispatch_typed_action(&TerminalAction::ToggleCodeReviewPane {
                    entrypoint: CodeReviewPaneEntrypoint::SlashCommand,
                });
            }
            _ if command.name == commands::OPEN_MCP_SERVERS.name => {
                ctx.dispatch_typed_action(&TerminalAction::OpenViewMCPPane);
            }
            _ if command.name == commands::OPEN_SETTINGS_FILE.name => {
                if !FeatureFlag::SettingsFile.is_enabled() || !cfg!(feature = "local_fs") {
                    return false;
                }
                ctx.dispatch_typed_action(&WorkspaceAction::OpenSettingsFile);
            }
            _ if command.name == commands::OPEN_PROJECT_RULES.name => {
                ctx.dispatch_typed_action(&TerminalAction::OpenProjectRulesPane);
            }
            _ if command.name == commands::OPEN_RULES.name => {
                ctx.dispatch_typed_action(&TerminalAction::OpenRulesPane);
            }
            _ if command.name == commands::EDIT_SKILL.name => {
                if !FeatureFlag::ListSkills.is_enabled() {
                    return false;
                }
                // Open the skill selector menu - user will select a skill from the inline menu
                self.open_skill_selector(ctx);
            }
            _ if command.name == commands::INVOKE_SKILL.name => {
                if !FeatureFlag::ListSkills.is_enabled() {
                    return false;
                }
                // Open the skill selector menu for invocation - skill command will be inserted into buffer
                self.open_invoke_skill_selector(ctx);
            }
            _ if command.name == commands::HARNESS.name => {
                let Some(conversation_id) = self
                    .ai_context_model
                    .as_ref(ctx)
                    .selected_conversation_id(ctx)
                else {
                    show_error_toast(
                        crate::t!(
                            "terminal-slash-requires-active-conversation",
                            command = "/harness"
                        ),
                        ctx,
                    );
                    return true;
                };
                let Some(argument) = argument.map(|argument| argument.trim()) else {
                    self.agent_input_footer.update(ctx, |footer, ctx| {
                        footer.open_harness_selector(ctx);
                    });
                    return true;
                };
                if argument.is_empty() {
                    self.agent_input_footer.update(ctx, |footer, ctx| {
                        footer.open_harness_selector(ctx);
                    });
                    return true;
                }
                let Some(choice) = crate::ai::agent_harness::AgentHarnessChoice::parse(argument)
                else {
                    show_error_toast(crate::t!("agent-harness-command-invalid"), ctx);
                    return true;
                };
                crate::ai::agent_harness::AgentHarnessModel::handle(ctx)
                    .update(ctx, |model, ctx| model.select(conversation_id, choice, ctx));
            }
            _ if command.name == commands::MODEL.name => {
                if trigger.is_keybinding() {
                    // A keybinding may carry a pre-existing prompt in the buffer; open
                    // like the model chip so the prompt is parked for search and
                    // restored when a model is selected (or the selector is dismissed).
                    self.open_model_selector_and_snapshot_prompt(
                        InlineModelSelectorTab::BaseAgent,
                        ctx,
                    );
                } else {
                    // Typed `/model`: the buffer holds the consumable command text.
                    // Just switch into the model selector; `set_mode` snapshots the
                    // buffer so it's restored on dismiss but cleared on selection.
                    self.suggestions_mode_model.update(ctx, |model, ctx| {
                        model.set_mode(InputSuggestionsMode::ModelSelector, ctx);
                    });
                    ctx.notify();
                }
            }
            _ if command.name == commands::PROFILE.name => {
                if !FeatureFlag::InlineProfileSelector.is_enabled() {
                    return false;
                }

                self.open_profile_selector(ctx);
            }
            _ if command.name == commands::PROMPTS.name => {
                if FeatureFlag::AgentView.is_enabled() {
                    self.open_prompts_menu(ctx);
                } else {
                    return false;
                }
            }
            _ if command.name == commands::REWIND.name => {
                self.open_rewind_menu(ctx);
            }
            _ if command.name == commands::FORK.name => {
                let Some(conversation_id) = self
                    .ai_context_model
                    .as_ref(ctx)
                    .selected_conversation_id(ctx)
                else {
                    show_error_toast(
                        crate::t!(
                            "terminal-slash-requires-active-conversation",
                            command = "/fork"
                        ),
                        ctx,
                    );
                    return true;
                };

                let destination =
                    ForkedConversationDestination::for_fork_trigger(trigger.is_cmd_or_ctrl_enter());

                // Move any pending attachments out of the source input so they travel with the
                // initial prompt into the forked pane and no longer linger on the original input.
                // Only drain them when a non-empty prompt will actually be sent; the fork drops
                // attachments when there is no initial prompt, which would silently discard them.
                let initial_attachments =
                    self.maybe_take_attachments_for_initial_prompt(argument, ctx);

                ctx.dispatch_typed_action(&WorkspaceAction::ForkAIConversation {
                    conversation_id,
                    fork_from_exchange: None,
                    summarize_after_fork: false,
                    summarization_prompt: None,
                    initial_prompt: argument.cloned(),
                    initial_attachments,
                    destination,
                });
            }
            _ if command.name == commands::FORK_FROM.name => {
                self.open_user_query_menu(UserQueryMenuAction::ForkFrom, ctx);
                return true;
            }
            _ if command.name == commands::FORK_AND_COMPACT.name => {
                let Some(conversation_id) = self
                    .ai_context_model
                    .as_ref(ctx)
                    .selected_conversation_id(ctx)
                else {
                    show_error_toast(
                        crate::t!(
                            "terminal-slash-requires-active-conversation",
                            command = "/fork-and-compact"
                        ),
                        ctx,
                    );
                    return true;
                };

                let destination =
                    ForkedConversationDestination::for_fork_trigger(trigger.is_cmd_or_ctrl_enter());

                ctx.dispatch_typed_action(&WorkspaceAction::ForkAIConversation {
                    conversation_id,
                    fork_from_exchange: None,
                    summarize_after_fork: true,
                    summarization_prompt: None,
                    initial_prompt: argument.cloned(),
                    initial_attachments: vec![],
                    destination,
                });
            }
            _ if command.name == commands::COMPACT_AND.name => {
                let conversation_id = if is_queued_prompt {
                    let Some(conversation_id) = queued_conversation_id else {
                        log::error!("Queued /compact-and missing conversation id");
                        return true;
                    };
                    conversation_id
                } else {
                    let Some(conversation_id) = self
                        .ai_context_model
                        .as_ref(ctx)
                        .selected_conversation_id(ctx)
                    else {
                        show_error_toast(
                            crate::t!(
                                "terminal-slash-requires-active-conversation",
                                command = "/compact-and"
                            ),
                            ctx,
                        );
                        return true;
                    };
                    conversation_id
                };

                if is_queued_prompt {
                    let Some(queued_query_id) = queued_query_id else {
                        log::error!("Queued /compact-and missing queued query id");
                        return true;
                    };
                    self.execute_queued_compact_and(
                        conversation_id,
                        queued_query_id,
                        argument.cloned(),
                        ctx,
                    );
                } else {
                    // menu 路径无参数时 argument 是 Some(""),规范化为 None,避免摘要后
                    // 触发一次空 user query 浪费 token。
                    let initial_prompt = argument.cloned().filter(|p: &String| !p.is_empty());
                    ctx.dispatch_typed_action(&WorkspaceAction::SummarizeAIConversation {
                        prompt: None,
                        initial_prompt,
                    });
                }
            }
            _ if command.name == commands::QUEUE.name => {
                let Some(conversation_id) = self
                    .ai_context_model
                    .as_ref(ctx)
                    .selected_conversation_id(ctx)
                else {
                    show_error_toast(
                        crate::t!(
                            "terminal-slash-requires-active-conversation",
                            command = "/queue"
                        ),
                        ctx,
                    );
                    return true;
                };

                let Some(prompt) = argument.filter(|a| !a.is_empty()).cloned() else {
                    show_error_toast(crate::t!("terminal-slash-queue-requires-prompt"), ctx);
                    return true;
                };

                let history = BlocklistAIHistoryModel::handle(ctx);
                // An empty conversation defaults to `InProgress` even though nothing is
                // running, so exclude it here to auto-send rather than queue.
                let should_queue = history
                    .as_ref(ctx)
                    .conversation(&conversation_id)
                    .is_some_and(|c| {
                        !c.is_empty() && (c.status().is_in_progress() || c.status().is_blocked())
                    });

                if should_queue {
                    let attachments = self.ai_context_model.update(ctx, |context_model, ctx| {
                        context_model.take_pending_attachments(ctx)
                    });
                    QueuedQueryModel::handle(ctx).update(ctx, |model, ctx| {
                        model.append(
                            conversation_id,
                            QueuedQuery::new_with_attachments(
                                prompt,
                                QueuedQueryOrigin::QueueSlashCommand,
                                attachments,
                            ),
                            ctx,
                        );
                    });
                } else {
                    // Not in progress: submit immediately as a regular (non-queued) user query so
                    // the live staging is sent and reset, rather than treated as a queued-row fire.
                    self.submit_user_query_now(prompt, ctx);
                }
            }
            _ if command.name == commands::OPEN_REPO.name => {
                if !FeatureFlag::InlineRepoMenu.is_enabled() {
                    return false;
                }
                self.open_repos_menu(ctx);
            }
            _ if command.name == commands::COMPACT.name => {
                // ZapNG:`/compact` 与 `/compact-and` 共用本地会话压缩链路 —
                // dispatch `WorkspaceAction::SummarizeAIConversation`,initial_prompt: None
                // 表示"压缩完不发后续 prompt",仅做摘要静默落到 conversation。
                // 自定义指令(`/compact <指令>`)进 prompt 字段,在 BYOP build_chat_request
                // 路径下会拼到 dsh compaction instruction 后面作为 plugin_context。
                //
                // 非 BYOP 路径下,`SummarizeConversation { prompt }` 仍走 server protobuf
                // (`api::request::input::SummarizeConversation`),server 端处理摘要 —
                // 之前 prefix 注入的语义被 SummarizeConversation 完整替代。
                if self
                    .ai_context_model
                    .as_ref(ctx)
                    .selected_conversation_id(ctx)
                    .is_none()
                {
                    show_error_toast(
                        crate::t!(
                            "terminal-slash-requires-active-conversation",
                            command = "/compact"
                        ),
                        ctx,
                    );
                    return true;
                };
                // menu 路径无参数时 argument 是 Some(""),规范化为 None,
                // 避免 chat_stream 拼摘要 prompt 时多走一次空 filter 分支。
                let prompt = argument.cloned().filter(|p: &String| !p.is_empty());
                ctx.dispatch_typed_action(&WorkspaceAction::SummarizeAIConversation {
                    prompt,
                    initial_prompt: None,
                });
            }
            _ if slash_command_is_submitted_as_prompt(command) => {
                // These slash commands just send AI requests with the slash command text as a
                // prefix, and special handling is done downstream as an implementation detail
                // of handling user queries with specific slash command prefixes.
                return false;
            }
            _ => {
                debug_assert!(
                    false,
                    "Attempted to execute slash command with no handler: {}",
                    command.name
                );
                return false;
            }
        }

        // Leave the buffer alone when re-sending a queued prompt (the user may have typed
        // new input while the agent was busy).
        if !is_queued_prompt {
            self.editor.update(ctx, |editor, ctx| {
                editor.clear_buffer(ctx);
            });
        }

        // If the command must be executed in AI mode, and we're not already in an agent view,
        // enter the agent view.
        if FeatureFlag::AgentView.is_enabled()
            && command.auto_enter_ai_mode
            && !self.agent_view_controller.as_ref(ctx).is_active()
        {
            self.agent_view_controller.update(ctx, |controller, ctx| {
                let _ = controller.try_enter_agent_view(
                    None,
                    AgentViewEntryOrigin::SlashCommand {
                        trigger: SlashCommandTrigger::input(),
                    },
                    ctx,
                );
            });
        }

        let is_in_agent_view = FeatureFlag::AgentView.is_enabled()
            && self.agent_view_controller.as_ref(ctx).is_active();
        record_static_slash_command_accepted(command.name, is_in_agent_view, ctx);
        true
    }

    /// Handles cmd+enter (Mac) / ctrl+enter (Linux/Windows) for slash commands.
    ///
    /// Returns `true` if the keypress was handled.
    pub(super) fn maybe_handle_cmd_or_ctrl_shift_enter_for_slash_command(
        &mut self,
        ctx: &mut ViewContext<Self>,
    ) -> bool {
        // If slash command menu is open, accept the selected item with cmd_or_ctrl_enter=true.
        if matches!(
            self.suggestions_mode_model.as_ref(ctx).mode(),
            InputSuggestionsMode::SlashCommands
        ) {
            self.inline_slash_commands_view.update(ctx, |view, ctx| {
                view.accept_selected_item(true, ctx);
            });
            return true;
        }

        // If no menu but slash command detected in buffer, execute with cmd_or_ctrl_enter=true
        match self.slash_command_model.as_ref(ctx).state() {
            SlashCommandEntryState::SlashCommand(detected_command) => {
                let command = detected_command.command.clone();
                let argument = detected_command.argument.clone();
                if !self.is_slash_command_available(&command, ctx) {
                    return false;
                }
                self.execute_slash_command(
                    &command,
                    argument.as_ref(),
                    SlashCommandTrigger::cmd_or_ctrl_enter(),
                    /*is_queued_prompt*/ false,
                    None,
                    None,
                    ctx,
                )
            }
            SlashCommandEntryState::SkillCommand(detected_skill) => {
                let reference = detected_skill.reference.clone();
                let user_query = detected_skill.argument.clone();
                self.execute_skill_command(reference, user_query, None, None, ctx)
            }
            SlashCommandEntryState::None | SlashCommandEntryState::Composing { .. } => false,
        }
    }

    /// Executes a slash command on `enter` keypress.
    ///
    /// If the slash command menu is open, then "accepts" the slash command:
    ///   * If the slash command does not take arguments, executes it
    ///   * If the slash command does take arguments, inserts it into the input.
    ///
    /// If the slash command menu is not open, then "executes" the slash command in the input, if
    /// there is one.
    ///
    /// Returns `true` if the enter keypress was 'handled', else upstream enter keypress handling
    /// logic should continue.
    pub(super) fn maybe_handle_enter_for_slash_command(
        &mut self,
        ctx: &mut ViewContext<Self>,
    ) -> bool {
        if matches!(
            self.suggestions_mode_model.as_ref(ctx).mode(),
            InputSuggestionsMode::SlashCommands
        ) {
            self.inline_slash_commands_view.update(ctx, |view, ctx| {
                view.accept_selected_item(false, ctx);
            });
            return true;
        }

        match self.slash_command_model.as_ref(ctx).state() {
            SlashCommandEntryState::SlashCommand(detected_command) => {
                let command = detected_command.command.clone();
                let argument = detected_command.argument.clone();
                if !self.is_slash_command_available(&command, ctx) {
                    return false;
                }
                self.execute_slash_command(
                    &command,
                    argument.as_ref(),
                    SlashCommandTrigger::input(),
                    /*is_queued_prompt*/ false,
                    None,
                    None,
                    ctx,
                )
            }
            SlashCommandEntryState::SkillCommand(detected_skill) => {
                let reference = detected_skill.reference.clone();
                let user_query = detected_skill.argument.clone();
                self.execute_skill_command(reference, user_query, None, None, ctx)
            }
            SlashCommandEntryState::None | SlashCommandEntryState::Composing { .. } => false,
        }
    }

    /// Drains pending attachments from the input's context model, but only when `argument`
    /// contains a non-empty prompt. Forked conversations drop attachments when there is no
    /// initial prompt to send, so draining them unconditionally would silently discard them;
    /// leaving them staged in the source input instead loses nothing.
    fn maybe_take_attachments_for_initial_prompt(
        &mut self,
        argument: Option<&String>,
        ctx: &mut ViewContext<Self>,
    ) -> Vec<PendingAttachment> {
        if argument.is_none_or(|argument| argument.trim().is_empty()) {
            return Vec::new();
        }
        self.ai_context_model.update(ctx, |context_model, ctx| {
            context_model.take_pending_attachments(ctx)
        })
    }

    /// Sends a queued `/compact-and` summary and stores its follow-up on the original conversation.
    pub(super) fn execute_queued_compact_and(
        &mut self,
        conversation_id: AIConversationId,
        queued_query_id: QueuedQueryId,
        initial_prompt: Option<String>,
        ctx: &mut ViewContext<Self>,
    ) {
        let followup_attachments = QueuedQueryModel::as_ref(ctx)
            .attachments_for(conversation_id, queued_query_id)
            .to_vec();
        self.ai_controller.update(ctx, move |controller, ctx| {
            controller.send_queued_slash_command_request(
                SlashCommandRequest::Summarize {
                    prompt: None,
                    overflow: false,
                },
                queued_query_id,
                Some(conversation_id),
                ctx,
            );
        });

        let Some(initial_prompt) = initial_prompt.filter(|prompt| !prompt.trim().is_empty()) else {
            return;
        };
        QueuedQueryModel::handle(ctx).update(ctx, |model, ctx| {
            model.append(
                conversation_id,
                QueuedQuery::new_with_attachments(
                    initial_prompt,
                    QueuedQueryOrigin::CompactAndSlashCommand,
                    followup_attachments,
                ),
                ctx,
            )
        });
    }
}

/// Whether executing the static slash `command` submits its text to the conversation as an AI
/// prompt (handled downstream like a normal user query) rather than performing an immediate
/// local action.
///
/// This is the single source of truth for the "reiterated as a prompt vs handled immediately"
/// distinction: only `/init`, `/compact`, and `/plan` are sent as prompts (mirroring the
/// `command_that_just_sends_ai_request_with_prefix` arm in [`Input::execute_slash_command`]).
/// Every other slash command emits an immediate action (forking, switching model, opening a
/// menu, etc.), so callers gating prompt queuing or shared-session forwarding should treat those
/// as "run now".
pub fn slash_command_is_submitted_as_prompt(command: &StaticCommand) -> bool {
    command.name == commands::INIT.name
        || command.name == commands::COMPACT.name
        || command.name == commands::PLAN.name
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
