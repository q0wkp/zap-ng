// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The settings page that lists what ZapNG remembers of the user's "don't ask again", "don't
//! show again" and "always allow", each with a button that forgets it, and one that forgets
//! them all. What it lists is the table of [`super::zap_ng_remembered_choices`].

use warp_core::ui::appearance::Appearance;
use warp_core::ui::theme::color::internal_colors;
use warpui::elements::{
    Container, CrossAxisAlignment, Element, Flex, MouseStateHandle, ParentElement,
};
use warpui::modals::{AlertDialogWithCallbacks, ModalButton};
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::{AppContext, Entity, TypedActionView, View, ViewContext, ViewHandle};

use super::settings_page::{
    MatchData, PageType, SettingsPageMeta, SettingsPageViewHandle, SettingsWidget,
    render_body_item, render_page_title, render_sub_header,
};
use super::zap_ng_remembered_choices::{self as choices, Group, Kind, RememberedChoice, State};
use super::{LocalOnlyIconState, SettingsSection, ToggleState};

/// The space between a group and the next one.
const GROUP_BOTTOM_MARGIN: f32 = 16.;

#[derive(Clone, Debug, PartialEq)]
pub enum RememberedChoicesPageAction {
    /// Forget the choice at this place of the table.
    Restore(usize),
    /// Ask whether to forget every choice.
    AskToRestoreAll,
    /// Forget every choice: the answer to the question above.
    RestoreAll,
}

/// What the page shows of one entry of the table.
struct Row {
    label: String,
    state: State,
    button_state: MouseStateHandle,
}

pub struct RememberedChoicesPageView {
    page: PageType<Self>,
    /// One row for each entry of the table, in its order.
    rows: Vec<Row>,
}

impl RememberedChoicesPageView {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        for entry in choices::ALL {
            (entry.watch)(ctx);
        }
        let mut widgets: Vec<Box<dyn SettingsWidget<View = Self>>> =
            vec![Box::new(HeaderWidget::default())];
        for group in Group::ALL {
            widgets.push(Box::new(GroupWidget { group }));
        }
        let mut view = Self {
            page: PageType::new_uncategorized(widgets, None),
            rows: choices::ALL
                .iter()
                .map(|_| Row {
                    label: String::new(),
                    state: State::Absent,
                    button_state: MouseStateHandle::default(),
                })
                .collect(),
        };
        view.read_entries(ctx);
        view
    }

    fn read_entries(&mut self, app: &AppContext) {
        for (row, entry) in self.rows.iter_mut().zip(choices::ALL) {
            row.label = (entry.label)(app);
            row.state = (entry.state)(app);
        }
    }

    /// Reads every entry again and draws the page: a stored value changed.
    pub(super) fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        self.read_entries(ctx);
        ctx.notify();
    }

    fn kept_count(&self) -> usize {
        self.rows.iter().filter(|row| row.state.is_kept()).count()
    }

    /// Asks before every choice is forgotten. The question has no "Don't show again" box: it
    /// is asked every time.
    fn ask_to_restore_all(&mut self, ctx: &mut ViewContext<Self>) {
        let window_id = ctx.window_id();
        let view_id = ctx.view_id();
        let dialog = AlertDialogWithCallbacks::for_app(
            crate::t!("settings-remembered-restore-all-title"),
            crate::t!("settings-remembered-restore-all-body"),
            vec![
                ModalButton::for_app(
                    crate::t!("settings-remembered-restore-all-confirm"),
                    move |app| {
                        app.dispatch_typed_action_for_view(
                            window_id,
                            view_id,
                            &RememberedChoicesPageAction::RestoreAll,
                        );
                    },
                ),
                // The last button is the one Escape presses.
                ModalButton::for_app(crate::t!("common-cancel"), |_| {}),
            ],
            |_| {},
        );
        let workspace = ctx
            .views_of_type::<crate::workspace::Workspace>(window_id)
            .and_then(|workspaces| workspaces.first().cloned());
        match workspace {
            Some(workspace) => workspace.update(ctx, |workspace, ctx| {
                workspace.show_native_modal_without_dont_show_again(dialog, ctx)
            }),
            None => log::warn!("No workspace in window {window_id:?} to ask before restoring"),
        }
    }
}

impl Entity for RememberedChoicesPageView {
    type Event = ();
}

impl TypedActionView for RememberedChoicesPageView {
    type Action = RememberedChoicesPageAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            RememberedChoicesPageAction::Restore(index) => {
                if let Some(entry) = choices::ALL.get(*index) {
                    (entry.restore)(ctx);
                }
            }
            RememberedChoicesPageAction::AskToRestoreAll => {
                self.ask_to_restore_all(ctx);
                return;
            }
            RememberedChoicesPageAction::RestoreAll => {
                choices::restore_all(choices::ALL, ctx);
            }
        }
        self.refresh(ctx);
    }
}

impl View for RememberedChoicesPageView {
    fn ui_name() -> &'static str {
        "RememberedChoicesSettingsPage"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        self.page.render(self, app)
    }
}

impl SettingsPageMeta for RememberedChoicesPageView {
    fn section() -> SettingsSection {
        SettingsSection::ConfirmationsAndTips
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

impl From<ViewHandle<RememberedChoicesPageView>> for SettingsPageViewHandle {
    fn from(view_handle: ViewHandle<RememberedChoicesPageView>) -> Self {
        SettingsPageViewHandle::ConfirmationsAndTips(view_handle)
    }
}

/// Text in the smaller, dimmer style that states use.
fn render_state_text(text: String, appearance: &Appearance) -> Box<dyn Element> {
    appearance
        .ui_builder()
        .span(text)
        .with_style(UiComponentStyles {
            font_color: Some(internal_colors::text_sub(
                appearance.theme(),
                appearance.theme().surface_1(),
            )),
            font_size: Some(12.),
            ..Default::default()
        })
        .build()
        .finish()
}

fn render_button(
    label: String,
    mouse_state: MouseStateHandle,
    action: RememberedChoicesPageAction,
    appearance: &Appearance,
) -> Box<dyn Element> {
    appearance
        .ui_builder()
        .button(ButtonVariant::Secondary, mouse_state)
        .with_text_label(label)
        .with_style(UiComponentStyles::default().set_padding(Coords::uniform(6.)))
        .build()
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
        .finish()
}

/// What a row says while nothing is remembered.
pub(super) fn open_text(kind: Kind) -> String {
    match kind {
        Kind::Question => crate::t!("settings-remembered-state-asks"),
        Kind::Notice => crate::t!("settings-remembered-state-shown"),
    }
}

/// What the button of a row whose choice is remembered says.
pub(super) fn restore_text(kind: Kind) -> String {
    match kind {
        Kind::Question => crate::t!("settings-remembered-ask-again"),
        Kind::Notice => crate::t!("settings-remembered-show-again"),
    }
}

/// The page's title, how many choices are remembered and the button that forgets them all.
#[derive(Default)]
struct HeaderWidget {
    restore_all_state: MouseStateHandle,
}

impl SettingsWidget for HeaderWidget {
    type View = RememberedChoicesPageView;

    fn search_terms(&self) -> &str {
        "confirmations tips remembered choices don't ask again don't show again always allow \
         restore reset banners"
    }

    fn render(
        &self,
        view: &Self::View,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        let kept = view.kept_count();
        let (label, control) = if kept == 0 {
            (crate::t!("settings-remembered-none"), Flex::row().finish())
        } else {
            (
                crate::t!("settings-remembered-count", count = kept),
                render_button(
                    crate::t!("settings-remembered-restore-all"),
                    self.restore_all_state.clone(),
                    RememberedChoicesPageAction::AskToRestoreAll,
                    appearance,
                ),
            )
        };
        Flex::column()
            .with_child(render_page_title(
                &crate::t!("settings-section-confirmations-and-tips"),
                appearance,
            ))
            .with_child(
                Container::new(render_body_item::<RememberedChoicesPageAction>(
                    label,
                    None,
                    LocalOnlyIconState::Hidden,
                    ToggleState::Enabled,
                    appearance,
                    control,
                    None,
                ))
                .with_margin_bottom(GROUP_BOTTOM_MARGIN)
                .finish(),
            )
            .finish()
    }
}

/// The entries of one group, each with what it holds now.
struct GroupWidget {
    group: Group,
}

impl SettingsWidget for GroupWidget {
    type View = RememberedChoicesPageView;

    fn search_terms(&self) -> &str {
        match self.group {
            Group::Confirmations => {
                "confirmations ask again quit warning close tab import zap language restart"
            }
            Group::Permissions => {
                "permissions always allow clipboard osc 52 agent read files running commands \
                 questions aws bedrock login"
            }
            Group::PerHost => "host ssh extension remembered cli agent plugin install update",
            Group::BannersAndTips => {
                "banners tips show again help block shortcut hints use agent footer suggested \
                 rules code vim emacs markdown notifications welcome voice permission setup"
            }
        }
    }

    fn render(
        &self,
        view: &Self::View,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        let rows: Vec<(usize, &RememberedChoice, &Row)> = choices::ALL
            .iter()
            .zip(&view.rows)
            .enumerate()
            .filter(|(_, (entry, row))| entry.group == self.group && row.state != State::Absent)
            .map(|(index, (entry, row))| (index, entry, row))
            .collect();
        if rows.is_empty() {
            return Flex::column().finish();
        }
        let mut column =
            Flex::column().with_child(render_sub_header(appearance, self.group.title(), None));
        for (index, entry, row) in rows {
            let control = match &row.state {
                State::Kept(detail) => {
                    let mut control =
                        Flex::row().with_cross_axis_alignment(CrossAxisAlignment::Center);
                    // Which choice, or for how many hosts or profiles.
                    if let Some(detail) = detail {
                        control.add_child(
                            Container::new(render_state_text(detail.clone(), appearance))
                                .with_margin_right(12.)
                                .finish(),
                        );
                    }
                    control.add_child(render_button(
                        restore_text(entry.kind),
                        row.button_state.clone(),
                        RememberedChoicesPageAction::Restore(index),
                        appearance,
                    ));
                    control.finish()
                }
                State::Open | State::Absent => render_state_text(open_text(entry.kind), appearance),
            };
            column.add_child(render_body_item::<RememberedChoicesPageAction>(
                row.label.clone(),
                None,
                LocalOnlyIconState::Hidden,
                ToggleState::Enabled,
                appearance,
                control,
                None,
            ));
        }
        Container::new(column.finish())
            .with_margin_bottom(GROUP_BOTTOM_MARGIN)
            .finish()
    }
}
