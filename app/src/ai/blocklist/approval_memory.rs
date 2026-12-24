// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! "Don't ask again in this pane" for commands on the command ask list and for reading files.
//!
//! The ask list is Warp's command denylist: a command that matches one of its entries
//! stops and asks, also under auto-approve. The card that asks has a checkbox, and accepting
//! with it checked remembers the entries the command matched for that terminal pane: later
//! commands that match only remembered entries are no longer stopped by the list there. Other
//! entries still ask, as does every other reason to ask, and so does every other pane, a split
//! of this one included. The memory is not stored: it is gone on restart and when the pane's
//! conversations are cleared. It never reaches the deny list, the allow list or a list an
//! organization manages.
//!
//! The card that asks to read files because the profile's read permission is "Always ask" has the
//! same checkbox, and accepting with it checked remembers the pane itself: the agent then reads
//! any file there without asking. It is kept and forgotten as the entries are, and answers that
//! one question only: a read permission or a list of directories an organization manages, a hook
//! that asks, and writing files are as before.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use ai::agent::action::{AIAgentActionType, ReadFilesRequest};
use ai::paths::host_native_absolute_path;
use ai_types::{AIAgentActionId, AIConversationId};
use cloud_object_models::AgentModeCommandExecutionPredicate;
use warp_completer::parsers::simple::{command_without_leading_env_vars, decompose_command};
use warp_core::execution_mode::AppExecutionMode;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::theme::color::internal_colors;
use warp_util::path::EscapeChar;
use warpui::elements::{
    Container, CornerRadius, CrossAxisAlignment, Element, Flex, MainAxisSize, MouseStateHandle,
    ParentElement, Radius, Text,
};
use warpui::ui_components::components::UiComponent;
use warpui::{Action, AppContext, EntityId, SingletonEntity};

use super::permissions::{FileReadPermission, FileReadPermissionDeniedReason};
use super::{BlocklistAIHistoryModel, BlocklistAIPermissions};
use crate::ai::agent::AIAgentAction;
use crate::workspaces::user_workspaces::UserWorkspaces;
use crate::workspaces::workspace::AiAutonomySettings;

/// What the user chose not to be asked about again, by terminal pane.
#[derive(Default)]
pub struct ApprovalMemory {
    /// Ask-list entries.
    by_pane: HashMap<EntityId, Vec<AgentModeCommandExecutionPredicate>>,
    /// Panes where files are read without asking.
    file_reads: HashSet<EntityId>,
}

impl ApprovalMemory {
    pub fn remember(
        &mut self,
        pane: EntityId,
        entries: impl IntoIterator<Item = AgentModeCommandExecutionPredicate>,
    ) {
        let remembered = self.by_pane.entry(pane).or_default();
        for entry in entries {
            if !remembered.contains(&entry) {
                remembered.push(entry);
            }
        }
    }

    pub fn is_remembered(
        &self,
        pane: EntityId,
        entry: &AgentModeCommandExecutionPredicate,
    ) -> bool {
        self.by_pane
            .get(&pane)
            .is_some_and(|remembered| remembered.contains(entry))
    }

    pub fn remember_file_reads(&mut self, pane: EntityId) {
        self.file_reads.insert(pane);
    }

    pub fn remembers_file_reads(&self, pane: EntityId) -> bool {
        self.file_reads.contains(&pane)
    }

    pub fn forget(&mut self, pane: EntityId) {
        self.by_pane.remove(&pane);
        self.file_reads.remove(&pane);
    }
}

/// The checkbox of one command card.
#[derive(Default)]
pub struct ApprovalChoice {
    pub checked: bool,
    checkbox: MouseStateHandle,
}

/// The checkbox of a view's file cards, of which one at a time waits for the user: it is checked
/// for the action it was checked on, so the next card starts unchecked.
#[derive(Default)]
pub struct FileReadChoice {
    checked_for: Option<AIAgentActionId>,
    checkbox: MouseStateHandle,
}

impl FileReadChoice {
    pub fn toggle(&mut self, action_id: &AIAgentActionId) {
        self.checked_for = (!self.is_checked(action_id)).then(|| action_id.clone());
    }

    fn is_checked(&self, action_id: &AIAgentActionId) -> bool {
        self.checked_for.as_ref() == Some(action_id)
    }
}

/// Whether the ask list in force is the user's own: a list an organization manages, and a
/// sandbox's, always ask.
fn list_is_the_users(app: &AppContext) -> bool {
    !AppExecutionMode::as_ref(app).is_sandboxed()
        && UserWorkspaces::as_ref(app)
            .ai_autonomy_settings()
            .execute_commands_denylist
            .is_none()
}

/// `ask_list` without the entries remembered for `pane`.
pub fn without_remembered(
    ask_list: Vec<AgentModeCommandExecutionPredicate>,
    pane: Option<EntityId>,
    app: &AppContext,
) -> Vec<AgentModeCommandExecutionPredicate> {
    let Some(pane) = pane else {
        return ask_list;
    };
    if !list_is_the_users(app) {
        return ask_list;
    }
    let memory = BlocklistAIHistoryModel::as_ref(app).approval_memory();
    ask_list
        .into_iter()
        .filter(|entry| !memory.is_remembered(pane, entry))
        .collect()
}

/// The entries of `ask_list` that `command`, or a command it is composed of, matches.
pub fn matching_entries(
    ask_list: &[AgentModeCommandExecutionPredicate],
    command: &str,
    escape_char: EscapeChar,
) -> Vec<AgentModeCommandExecutionPredicate> {
    if ask_list.is_empty() {
        return Vec::new();
    }
    let joined = match escape_char {
        EscapeChar::Backslash => command.replace("\\\n", " "),
        EscapeChar::Backtick => command.replace("`\n", " "),
    };
    let (commands, _) = decompose_command(&joined, escape_char);
    let commands = commands
        .iter()
        .map(|command| {
            command_without_leading_env_vars(command, escape_char)
                .filter(|command| !command.is_empty())
                .unwrap_or_else(|| command.clone())
        })
        .collect::<Vec<_>>();
    ask_list
        .iter()
        .filter(|entry| commands.iter().any(|command| entry.matches(command)))
        .cloned()
        .collect()
}

/// The pane of `conversation_id` and the entries of the user's ask list that still make
/// `command` ask there. Empty when the list is not the reason the command asks, or not the
/// user's own. The command is read as a POSIX shell's.
fn asking_entries(
    conversation_id: &AIConversationId,
    command: &str,
    app: &AppContext,
) -> Option<(EntityId, Vec<AgentModeCommandExecutionPredicate>)> {
    if !list_is_the_users(app) {
        return None;
    }
    let pane = BlocklistAIHistoryModel::as_ref(app)
        .terminal_surface_id_for_conversation(conversation_id)?;
    let ask_list = without_remembered(
        BlocklistAIPermissions::as_ref(app).get_execute_commands_denylist(app, Some(pane)),
        Some(pane),
        app,
    );
    let entries = matching_entries(&ask_list, command, EscapeChar::Backslash);
    (!entries.is_empty()).then_some((pane, entries))
}

/// Whether the card of `command` offers the checkbox.
pub fn offers_choice(conversation_id: &AIConversationId, command: &str, app: &AppContext) -> bool {
    asking_entries(conversation_id, command, app).is_some()
}

/// Called when the user accepts `command`: with the checkbox checked, remembers the entries it
/// matched for the conversation's pane.
pub fn on_accepted(
    choice: &ApprovalChoice,
    conversation_id: &AIConversationId,
    command: &str,
    ctx: &mut AppContext,
) {
    if !choice.checked {
        return;
    }
    let Some((pane, entries)) = asking_entries(conversation_id, command, ctx) else {
        return;
    };
    BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, _| {
        history.approval_memory_mut().remember(pane, entries);
    });
}

/// Whether the read permission in force is the user's own.
fn read_permission_is_the_users(app: &AppContext) -> bool {
    is_the_users_read_permission(
        &UserWorkspaces::as_ref(app).ai_autonomy_settings(),
        AppExecutionMode::as_ref(app).is_sandboxed(),
    )
}

/// A permission an organization manages, its list of directories included, and a sandbox's stay
/// as they are. ZapNG has no organizations, so `managed` is empty until one can be joined.
fn is_the_users_read_permission(managed: &AiAutonomySettings, is_sandboxed: bool) -> bool {
    !is_sandboxed && managed.read_files_setting.is_none() && managed.read_files_allowlist.is_none()
}

/// Whether the user chose not to be asked about reading files again in `pane`.
pub fn file_reads_are_remembered(pane: Option<EntityId>, app: &AppContext) -> bool {
    pane.is_some_and(|pane| {
        BlocklistAIHistoryModel::as_ref(app)
            .approval_memory()
            .remembers_file_reads(pane)
    }) && read_permission_is_the_users(app)
}

/// The paths `action` needs the read permission for, as its executor resolves them. `None` for
/// an action that does not depend on that permission.
fn read_paths(action: &AIAgentActionType, cwd: &Option<String>) -> Option<Vec<PathBuf>> {
    let absolute = |path: &str| PathBuf::from(host_native_absolute_path(path, cwd));
    match action {
        AIAgentActionType::ReadFiles(ReadFilesRequest { locations }) => {
            Some(locations.iter().map(|file| absolute(&file.name)).collect())
        }
        AIAgentActionType::Grep { path, .. } => Some(vec![absolute(path)]),
        AIAgentActionType::FileGlob { path, .. }
        | AIAgentActionType::FileGlobV2 {
            search_dir: path, ..
        } => Some(vec![absolute(path.as_deref().unwrap_or("."))]),
        _ => None,
    }
}

/// The pane of `conversation_id` when `action` asks there because of the user's read permission.
fn pane_asking_to_read(
    conversation_id: &AIConversationId,
    action: &AIAgentActionType,
    cwd: &Option<String>,
    app: &AppContext,
) -> Option<EntityId> {
    let paths = read_paths(action, cwd)?;
    if !read_permission_is_the_users(app) {
        return None;
    }
    let pane = BlocklistAIHistoryModel::as_ref(app)
        .terminal_surface_id_for_conversation(conversation_id)?;
    let permission = BlocklistAIPermissions::as_ref(app).can_read_files_with_conversation(
        conversation_id,
        paths,
        Some(pane),
        app,
    );
    matches!(
        permission,
        FileReadPermission::Denied(FileReadPermissionDeniedReason::AlwaysAskEnabled)
    )
    .then_some(pane)
}

/// Whether the card of `action`, which waits for the user, offers the checkbox.
pub fn offers_file_read_choice(
    conversation_id: &AIConversationId,
    action: &AIAgentActionType,
    cwd: &Option<String>,
    app: &AppContext,
) -> bool {
    pane_asking_to_read(conversation_id, action, cwd, app).is_some()
}

/// Called when the user accepts `action`, before it runs: with the checkbox checked for it,
/// remembers the conversation's pane, so that the reads queued behind it do not ask either.
pub fn on_file_read_accepted(
    choice: &FileReadChoice,
    conversation_id: &AIConversationId,
    action: &AIAgentAction,
    cwd: &Option<String>,
    ctx: &mut AppContext,
) {
    if !choice.is_checked(&action.id) {
        return;
    }
    let Some(pane) = pane_asking_to_read(conversation_id, &action.action, cwd, ctx) else {
        return;
    };
    BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, _| {
        history.approval_memory_mut().remember_file_reads(pane);
    });
}

/// The checkbox row under a command card that asks because of the ask list.
pub fn render_choice<A: Action + Clone>(
    choice: &ApprovalChoice,
    on_toggled: A,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = Appearance::as_ref(app).theme();
    Container::new(render_checkbox(
        choice.checked,
        &choice.checkbox,
        on_toggled,
        app,
    ))
    .with_horizontal_padding(16.)
    .with_vertical_padding(4.)
    .with_background(theme.surface_1())
    .with_corner_radius(CornerRadius::with_bottom(Radius::Pixels(7.)))
    .finish()
}

/// The checkbox of the file card of `action_id`, for the card to frame.
pub fn render_file_read_choice<A: Action + Clone>(
    choice: &FileReadChoice,
    action_id: &AIAgentActionId,
    on_toggled: A,
    app: &AppContext,
) -> Box<dyn Element> {
    render_checkbox(
        choice.is_checked(action_id),
        &choice.checkbox,
        on_toggled,
        app,
    )
}

fn render_checkbox<A: Action + Clone>(
    checked: bool,
    checkbox: &MouseStateHandle,
    on_toggled: A,
    app: &AppContext,
) -> Box<dyn Element> {
    let appearance = Appearance::as_ref(app);
    let theme = appearance.theme();
    Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_main_axis_size(MainAxisSize::Max)
        .with_child(
            Container::new(
                appearance
                    .ui_builder()
                    .checkbox(checkbox.clone(), None)
                    .check(checked)
                    .build()
                    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(on_toggled.clone()))
                    .finish(),
            )
            .with_margin_left(-4.)
            .finish(),
        )
        .with_child(
            Container::new(
                Text::new(
                    crate::t!("ai-remember-approval-in-pane"),
                    appearance.ui_font_family(),
                    appearance.monospace_font_size() - 1.,
                )
                .with_color(internal_colors::text_sub(theme, theme.surface_1()))
                .with_selectable(false)
                .finish(),
            )
            .with_margin_left(4.)
            .finish(),
        )
        .finish()
}

#[cfg(test)]
#[path = "approval_memory_tests.rs"]
mod tests;
