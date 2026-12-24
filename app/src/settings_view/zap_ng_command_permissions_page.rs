// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The settings page of the three lists that decide which commands the agent may run: the allow
//! list, the ask list and the deny list, each the same for every profile. It shows the lists the
//! permission check uses.

use cloud_object_models::AgentModeCommandExecutionPredicate;
use regex::Regex;
use settings::{Setting as _, ToggleableSetting as _};
use warp_core::ui::appearance::Appearance;
use warp_errors::report_if_error;
use warpui::elements::{Container, Element, Flex, MouseStateHandle, ParentElement, Text};
use warpui::ui_components::components::UiComponent;
use warpui::ui_components::switch::SwitchStateHandle;
use warpui::{AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle};

use super::settings_page::{
    InputListItem, MatchData, PageType, SettingsPageMeta, SettingsPageViewHandle, SettingsWidget,
    render_body_item, render_input_list, render_page_title, render_settings_info_banner,
    render_sub_header_with_description,
};
use super::{LocalOnlyIconState, SettingsSection, ToggleState};
use crate::ai::blocklist::command_lists::{self, CommandList};
use crate::ai::blocklist::{BlocklistAIPermissions, command_blacklist};
use crate::editor::InteractionState;
use crate::settings::AISettings;
use crate::view_components::{SubmittableTextInput, SubmittableTextInputEvent};
use crate::workspaces::user_workspaces::UserWorkspaces;

/// The space between a list and what follows it.
const LIST_BOTTOM_MARGIN: f32 = 24.;

/// A list on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Allow,
    Ask,
    Deny,
}

impl List {
    /// In the order of the page.
    const ALL: [Self; 3] = [Self::Allow, Self::Ask, Self::Deny];

    fn title(self) -> String {
        match self {
            Self::Allow => crate::t!("settings-ai-command-allowlist"),
            Self::Ask => crate::t!("settings-ai-command-denylist"),
            Self::Deny => crate::t!("settings-ai-command-blacklist"),
        }
    }

    fn description(self) -> String {
        match self {
            Self::Allow => crate::t!("settings-ai-command-allowlist-description"),
            Self::Ask => crate::t!("settings-ai-command-denylist-description"),
            Self::Deny => crate::t!("settings-ai-command-blacklist-description"),
        }
    }

    /// What the permission check uses, a workspace's list included.
    fn entries(self, app: &AppContext) -> Vec<AgentModeCommandExecutionPredicate> {
        match self {
            Self::Allow => {
                BlocklistAIPermissions::as_ref(app).get_execute_commands_allowlist(app, None)
            }
            Self::Ask => {
                BlocklistAIPermissions::as_ref(app).get_execute_commands_denylist(app, None)
            }
            Self::Deny => AISettings::as_ref(app)
                .agent_command_blacklist
                .value()
                .clone(),
        }
    }

    fn is_editable(self, app: &AppContext) -> bool {
        let settings = AISettings::as_ref(app);
        match self {
            Self::Allow => settings.is_command_allowlist_editable(app),
            Self::Ask => settings.is_command_denylist_editable(app),
            Self::Deny => settings.is_any_ai_enabled(app),
        }
    }

    fn add(self, pattern: &str, ctx: &mut AppContext) {
        let list = match self {
            Self::Allow => CommandList::Allow,
            Self::Ask => CommandList::Ask,
            Self::Deny => return command_blacklist::add(pattern, ctx),
        };
        match AgentModeCommandExecutionPredicate::new_regex(pattern) {
            Ok(entry) => command_lists::add(list, entry, ctx),
            Err(error) => log::warn!("Not a regular expression for a command list: {error}"),
        }
    }

    fn remove(self, entry: &AgentModeCommandExecutionPredicate, ctx: &mut AppContext) {
        match self {
            Self::Allow => command_lists::remove(CommandList::Allow, entry, ctx),
            Self::Ask => command_lists::remove(CommandList::Ask, entry, ctx),
            Self::Deny => command_blacklist::remove(entry, ctx),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CommandPermissionsPageAction {
    Remove(List, AgentModeCommandExecutionPredicate),
    /// Whether auto-approve runs the commands on the ask list.
    ToggleAutoApproveBypass,
}

/// A list as the page shows it.
struct ListState {
    list: List,
    input: ViewHandle<SubmittableTextInput>,
    entries: Vec<(AgentModeCommandExecutionPredicate, MouseStateHandle)>,
}

pub struct CommandPermissionsPageView {
    page: PageType<Self>,
    lists: Vec<ListState>,
}

impl CommandPermissionsPageView {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        let lists = List::ALL
            .into_iter()
            .map(|list| {
                let input = ctx.add_typed_action_view(|ctx| {
                    let mut input = SubmittableTextInput::new(ctx)
                        .validate_on_edit(|pattern| Regex::new(pattern).is_ok());
                    input.set_placeholder_text(
                        crate::t!("settings-ai-regex-example-placeholder"),
                        ctx,
                    );
                    input
                });
                ctx.subscribe_to_view(&input, move |_, _, event, ctx| {
                    if let SubmittableTextInputEvent::Submit(pattern) = event {
                        list.add(pattern, ctx);
                    }
                });
                ListState {
                    list,
                    input,
                    entries: Vec::new(),
                }
            })
            .collect();
        ctx.subscribe_to_model(&AISettings::handle(ctx), |me, _, _, ctx| me.refresh(ctx));
        ctx.subscribe_to_model(&UserWorkspaces::handle(ctx), |me, _, _, ctx| {
            me.refresh(ctx)
        });

        let mut widgets: Vec<Box<dyn SettingsWidget<View = Self>>> = vec![Box::new(HeaderWidget)];
        for (index, list) in List::ALL.into_iter().enumerate() {
            widgets.push(Box::new(ListWidget { index }));
            if list == List::Ask {
                widgets.push(Box::new(AutoApproveWidget::default()));
            }
        }
        let mut view = Self {
            page: PageType::new_uncategorized(widgets, None),
            lists,
        };
        view.refresh(ctx);
        view
    }

    /// Reads the lists again: a setting or a workspace's policy changed.
    fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        for state in &mut self.lists {
            let entries = state.list.entries(ctx);
            if entries
                .iter()
                .ne(state.entries.iter().map(|(entry, _)| entry))
            {
                state.entries = entries
                    .into_iter()
                    .map(|entry| (entry, MouseStateHandle::default()))
                    .collect();
            }
            let interaction_state = if state.list.is_editable(ctx) {
                InteractionState::Editable
            } else {
                InteractionState::Disabled
            };
            let editor = state.input.as_ref(ctx).editor().clone();
            editor.update(ctx, |editor, ctx| {
                editor.set_interaction_state(interaction_state, ctx);
            });
        }
        ctx.notify();
    }
}

impl Entity for CommandPermissionsPageView {
    type Event = ();
}

impl TypedActionView for CommandPermissionsPageView {
    type Action = CommandPermissionsPageAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            CommandPermissionsPageAction::Remove(list, entry) => list.remove(entry, ctx),
            CommandPermissionsPageAction::ToggleAutoApproveBypass => {
                AISettings::handle(ctx).update(ctx, |settings, ctx| {
                    report_if_error!(
                        settings
                            .auto_approve_bypasses_command_denylist
                            .toggle_and_save_value(ctx)
                    );
                });
            }
        }
    }
}

impl View for CommandPermissionsPageView {
    fn ui_name() -> &'static str {
        "CommandPermissionsSettingsPage"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        self.page.render(self, app)
    }
}

impl SettingsPageMeta for CommandPermissionsPageView {
    fn section() -> SettingsSection {
        SettingsSection::AgentCommandPermissions
    }

    fn should_render(&self, _ctx: &AppContext) -> bool {
        true
    }

    fn update_filter(&mut self, query: &str, ctx: &mut ViewContext<Self>) -> MatchData {
        self.page
            .index_shown_text(self, &Self::section().to_string(), query, ctx);
        self.page.update_filter(query, ctx)
    }

    fn scroll_to_widget(&mut self, widget_id: &'static str) {
        self.page.scroll_to_widget(widget_id)
    }

    fn clear_highlighted_widget(&mut self) {
        self.page.clear_highlighted_widget();
    }
}

impl From<ViewHandle<CommandPermissionsPageView>> for SettingsPageViewHandle {
    fn from(view_handle: ViewHandle<CommandPermissionsPageView>) -> Self {
        SettingsPageViewHandle::CommandPermissions(view_handle)
    }
}

/// The page's title, why the lists of an earlier version are not here if they could not be
/// converted, and a note when a workspace manages a list.
struct HeaderWidget;

impl SettingsWidget for HeaderWidget {
    type View = CommandPermissionsPageView;

    fn search_terms(&self) -> &str {
        "command permissions agent run execute"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let mut column = Flex::column().with_child(render_page_title(
            &SettingsSection::AgentCommandPermissions.to_string(),
            appearance,
        ));
        if let Some(error) = crate::plugins::migration_error("command-permissions") {
            let message = crate::t!("settings-ai-command-lists-not-converted", error = error);
            column.add_child(
                Container::new(
                    Text::new(
                        message,
                        appearance.ui_font_family(),
                        appearance.ui_font_size(),
                    )
                    .with_color(appearance.theme().ui_error_color())
                    .finish(),
                )
                .with_margin_bottom(LIST_BOTTOM_MARGIN)
                .finish(),
            );
        }
        let policy = UserWorkspaces::as_ref(app).ai_autonomy_settings();
        if policy.has_override_for_execute_commands_allowlist()
            || policy.has_override_for_execute_commands_denylist()
        {
            column.add_child(
                Container::new(render_settings_info_banner(
                    &crate::t!("settings-ai-info-banner-managed-by-workspace"),
                    None,
                    appearance,
                ))
                .with_margin_bottom(LIST_BOTTOM_MARGIN)
                .finish(),
            );
        }
        column.finish()
    }
}

/// One of the lists: what it does, a field to add an entry, and the entries, the newest first.
struct ListWidget {
    index: usize,
}

impl SettingsWidget for ListWidget {
    type View = CommandPermissionsPageView;

    fn search_terms(&self) -> &str {
        match List::ALL[self.index] {
            List::Allow => "command allow list allowlist whitelist auto run without asking",
            List::Ask => "command ask list denylist approval permission confirm",
            List::Deny => "command deny list blacklist blocked forbidden never run",
        }
    }

    fn render(
        &self,
        view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let state = &view.lists[self.index];
        let items = state
            .entries
            .iter()
            .rev()
            .map(|(entry, mouse_state_handle)| InputListItem {
                item: entry.to_string(),
                mouse_state_handle: mouse_state_handle.clone(),
                on_remove_action: CommandPermissionsPageAction::Remove(state.list, entry.clone()),
            });
        let list = render_input_list(
            None,
            items,
            Some(&state.input),
            !state.list.is_editable(app),
            appearance,
        );
        Container::new(
            Flex::column()
                .with_child(render_sub_header_with_description(
                    appearance,
                    state.list.title(),
                    state.list.description(),
                ))
                .with_child(list)
                .finish(),
        )
        .with_margin_bottom(LIST_BOTTOM_MARGIN)
        .finish()
    }
}

/// The switch that lets auto-approve run the commands on the ask list, right under that list.
#[derive(Default)]
struct AutoApproveWidget {
    switch: SwitchStateHandle,
}

impl SettingsWidget for AutoApproveWidget {
    type View = CommandPermissionsPageView;

    fn search_terms(&self) -> &str {
        "auto-approve fast forward bypass command ask list denylist"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let settings = AISettings::as_ref(app);
        let is_enabled = settings.is_any_ai_enabled(app);
        let mut switch = appearance
            .ui_builder()
            .switch(self.switch.clone())
            .check(*settings.auto_approve_bypasses_command_denylist);
        if !is_enabled {
            switch = switch.disable();
        }
        let switch = switch
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(CommandPermissionsPageAction::ToggleAutoApproveBypass);
            })
            .finish();
        Container::new(render_body_item::<CommandPermissionsPageAction>(
            crate::t!("settings-ai-allow-auto-approve-bypass-command-denylist"),
            None,
            LocalOnlyIconState::Hidden,
            if is_enabled {
                ToggleState::Enabled
            } else {
                ToggleState::Disabled
            },
            appearance,
            switch,
            None,
        ))
        .with_margin_bottom(LIST_BOTTOM_MARGIN)
        .finish()
    }
}

#[cfg(test)]
#[path = "zap_ng_command_permissions_page_tests.rs"]
mod tests;
