// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! "Don't ask again in this pane" for commands on the approval list.
//!
//! The approval list is Warp's command denylist: a command that matches one of its entries
//! stops and asks, also under auto-approve. The card that asks has a checkbox, and accepting
//! with it checked remembers the entries the command matched for that terminal pane: later
//! commands that match only remembered entries are no longer stopped by the list there. Other
//! entries still ask, as does every other reason to ask, and so does every other pane, a split
//! of this one included. The memory is not stored: it is gone on restart and when the pane's
//! conversations are cleared. It never reaches the blacklist, the allowlist or a list an
//! organization manages.

use std::collections::HashMap;

use ai_types::AIConversationId;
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

use super::{BlocklistAIHistoryModel, BlocklistAIPermissions};
use crate::workspaces::user_workspaces::UserWorkspaces;

/// The approval-list entries the user chose not to be asked about again, by terminal pane.
#[derive(Default)]
pub struct ApprovalMemory {
    by_pane: HashMap<EntityId, Vec<AgentModeCommandExecutionPredicate>>,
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

    pub fn forget(&mut self, pane: EntityId) {
        self.by_pane.remove(&pane);
    }
}

/// The checkbox of one command card.
#[derive(Default)]
pub struct ApprovalChoice {
    pub checked: bool,
    checkbox: MouseStateHandle,
}

/// Whether the approval list in force is the user's own: a list an organization manages, and a
/// sandbox's, always ask.
fn list_is_the_users(app: &AppContext) -> bool {
    !AppExecutionMode::as_ref(app).is_sandboxed()
        && UserWorkspaces::as_ref(app)
            .ai_autonomy_settings()
            .execute_commands_denylist
            .is_none()
}

/// `approval_list` without the entries remembered for `pane`.
pub fn without_remembered(
    approval_list: Vec<AgentModeCommandExecutionPredicate>,
    pane: Option<EntityId>,
    app: &AppContext,
) -> Vec<AgentModeCommandExecutionPredicate> {
    let Some(pane) = pane else {
        return approval_list;
    };
    if !list_is_the_users(app) {
        return approval_list;
    }
    let memory = BlocklistAIHistoryModel::as_ref(app).approval_memory();
    approval_list
        .into_iter()
        .filter(|entry| !memory.is_remembered(pane, entry))
        .collect()
}

/// The entries of `approval_list` that `command`, or a command it is composed of, matches.
pub fn matching_entries(
    approval_list: &[AgentModeCommandExecutionPredicate],
    command: &str,
    escape_char: EscapeChar,
) -> Vec<AgentModeCommandExecutionPredicate> {
    if approval_list.is_empty() {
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
    approval_list
        .iter()
        .filter(|entry| commands.iter().any(|command| entry.matches(command)))
        .cloned()
        .collect()
}

/// The pane of `conversation_id` and the entries of the user's approval list that still make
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
    let approval_list = without_remembered(
        BlocklistAIPermissions::as_ref(app).get_execute_commands_denylist(app, Some(pane)),
        Some(pane),
        app,
    );
    let entries = matching_entries(&approval_list, command, EscapeChar::Backslash);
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

/// The checkbox row under a command card that asks because of the approval list.
pub fn render_choice<A: Action + Clone>(
    choice: &ApprovalChoice,
    on_toggled: A,
    app: &AppContext,
) -> Box<dyn Element> {
    let appearance = Appearance::as_ref(app);
    let theme = appearance.theme();
    Container::new(
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_main_axis_size(MainAxisSize::Max)
            .with_child(
                Container::new(
                    appearance
                        .ui_builder()
                        .checkbox(choice.checkbox.clone(), None)
                        .check(choice.checked)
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
                        crate::t!("ai-requested-command-remember-approval"),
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
            .finish(),
    )
    .with_horizontal_padding(16.)
    .with_vertical_padding(4.)
    .with_background(theme.surface_1())
    .with_corner_radius(CornerRadius::with_bottom(Radius::Pixels(7.)))
    .finish()
}

#[cfg(test)]
#[path = "approval_memory_tests.rs"]
mod tests;
