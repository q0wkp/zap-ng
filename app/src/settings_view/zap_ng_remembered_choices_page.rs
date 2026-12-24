// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The settings page that lists what ZapNG remembers of the user's "don't ask again", "don't
//! show again" and "always allow", each with a button that forgets it, one that forgets them
//! all, and one that starts the tutorials over. What it lists is the table of
//! [`super::zap_ng_remembered_choices`].

use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::Fill as ThemeFill;
use warp_core::ui::theme::color::internal_colors;
use warpui::elements::{
    ConstrainedBox, Container, CrossAxisAlignment, Element, Flex, Hoverable, MouseStateHandle,
    ParentElement, Shrinkable, Text,
};
use warpui::modals::{AlertDialogWithCallbacks, ModalButton};
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::{AppContext, Entity, TypedActionView, View, ViewContext, ViewHandle};

use super::settings_page::{
    MatchData, PageType, SettingsPageMeta, SettingsPageViewHandle, SettingsWidget,
    build_toggle_element, render_body_item, render_body_item_label, render_page_title,
    render_sub_header,
};
use super::zap_ng_remembered_choices::{
    self as choices, Group, Kind, Line, RememberedChoice, State,
};
use super::{LocalOnlyIconState, SettingsSection, ToggleState};

/// The space between a group and the next one.
const GROUP_BOTTOM_MARGIN: f32 = 16.;
/// How far the lines of a row opened up are set in.
const LINE_INDENT: f32 = 16.;
/// The space between what stands beside a button and the button.
const BUTTON_GAP: f32 = 12.;
const ICON_SIZE: f32 = 16.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RememberedChoicesPageAction {
    /// Forget the choice at this place of the table.
    Restore(usize),
    /// Show or hide the lines of the row at this place of the table, one a host.
    ToggleLines(usize),
    /// Forget one line of a row. By their places: a host's name would end up in the log.
    RestoreLine { row: usize, line: usize },
    /// Ask whether to forget every choice.
    AskToRestoreAll,
    /// Forget every choice: the answer to the question above.
    RestoreAll,
    /// Start the tutorials over.
    ResetTutorials,
}

/// What the page shows of one entry of the table.
struct Row {
    label: String,
    state: State,
    button_state: MouseStateHandle,
    /// One for each host, in an entry that keeps a choice for each.
    lines: Vec<Line>,
    /// The state of each line's button.
    line_button_states: Vec<MouseStateHandle>,
    /// Whether the lines are shown.
    is_open: bool,
    toggle_state: MouseStateHandle,
}

impl Row {
    fn new() -> Self {
        Self {
            label: String::new(),
            state: State::Absent,
            button_state: MouseStateHandle::default(),
            lines: Vec::new(),
            line_button_states: Vec::new(),
            is_open: false,
            toggle_state: MouseStateHandle::default(),
        }
    }

    fn read(&mut self, entry: &RememberedChoice, app: &AppContext) {
        self.label = (entry.label)(app);
        self.state = (entry.state)(app);
        self.lines = entry
            .per_host
            .as_ref()
            .map(|per_host| (per_host.lines)(app))
            .unwrap_or_default();
        self.line_button_states
            .resize_with(self.lines.len(), Default::default);
        if self.lines.is_empty() {
            self.is_open = false;
        }
    }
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
            rows: choices::ALL.iter().map(|_| Row::new()).collect(),
        };
        view.read_entries(ctx);
        view
    }

    fn read_entries(&mut self, app: &AppContext) {
        for (row, entry) in self.rows.iter_mut().zip(choices::ALL) {
            row.read(entry, app);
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
            RememberedChoicesPageAction::ToggleLines(index) => {
                if let Some(row) = self.rows.get_mut(*index) {
                    row.is_open = !row.is_open;
                }
            }
            RememberedChoicesPageAction::RestoreLine { row, line } => {
                let per_host = choices::ALL
                    .get(*row)
                    .and_then(|entry| entry.per_host.as_ref());
                let line = self.rows.get(*row).and_then(|row| row.lines.get(*line));
                if let (Some(per_host), Some(line)) = (per_host, line) {
                    per_host.restore(line, ctx);
                }
            }
            RememberedChoicesPageAction::AskToRestoreAll => {
                self.ask_to_restore_all(ctx);
                return;
            }
            RememberedChoicesPageAction::RestoreAll => {
                choices::restore_all(choices::ALL, ctx);
            }
            RememberedChoicesPageAction::ResetTutorials => {
                choices::reset_tutorials(ctx);
                return;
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

    /// The private store tells nobody of a change: what is kept there is read when the page
    /// is opened.
    fn on_page_selected(&mut self, _allow_steal_focus: bool, ctx: &mut ViewContext<Self>) {
        self.refresh(ctx);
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
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action))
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

/// The name of a row with lines, which shows or hides them.
fn render_toggle(index: usize, row: &Row, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let color = internal_colors::text_sub(theme, theme.surface_1());
    let chevron = if row.is_open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let label = render_body_item_label::<RememberedChoicesPageAction>(
        row.label.clone(),
        None,
        None,
        LocalOnlyIconState::Hidden,
        ToggleState::Enabled,
        appearance,
    );
    Hoverable::new(row.toggle_state.clone(), move |_| {
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(label)
            .with_child(
                Container::new(render_icon(chevron, color.into()))
                    .with_margin_left(4.)
                    .finish(),
            )
            .finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| {
        ctx.dispatch_typed_action(RememberedChoicesPageAction::ToggleLines(index))
    })
    .finish()
}

fn render_icon(icon: Icon, color: ThemeFill) -> Box<dyn Element> {
    ConstrainedBox::new(icon.to_warpui_icon(color).finish())
        .with_width(ICON_SIZE)
        .with_height(ICON_SIZE)
        .finish()
}

/// One host of a row opened up: the agent it is about, if any, the host, and what was chosen
/// beside the button that forgets it.
fn render_line(
    line: &Line,
    kind: Kind,
    button_state: MouseStateHandle,
    action: RememberedChoicesPageAction,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut name = Flex::row().with_cross_axis_alignment(CrossAxisAlignment::Center);
    if let Some((icon, agent)) = &line.agent {
        if let Some(icon) = icon {
            name.add_child(
                Container::new(render_icon(*icon, theme.active_ui_text_color()))
                    .with_margin_right(6.)
                    .finish(),
            );
        }
        name.add_child(
            Container::new(
                Text::new_inline(
                    agent.clone(),
                    appearance.ui_font_family(),
                    appearance.ui_font_body(),
                )
                .with_color(theme.active_ui_text_color().into())
                .finish(),
            )
            .with_margin_right(8.)
            .finish(),
        );
    }
    let host_color = if line.agent.is_some() {
        internal_colors::text_sub(theme, theme.surface_1())
    } else {
        theme.active_ui_text_color().into()
    };
    name.add_child(
        Shrinkable::new(
            1.,
            Text::new_inline(
                line.name.clone(),
                appearance.ui_font_family(),
                appearance.ui_font_body(),
            )
            .with_color(host_color)
            .with_clip(ClipConfig::ellipsis())
            .finish(),
        )
        .finish(),
    );
    Container::new(build_toggle_element(
        name.finish(),
        render_kept(line.choice.as_ref(), kind, button_state, action, appearance),
        appearance,
        None,
    ))
    .with_margin_left(LINE_INDENT)
    .finish()
}

/// What stands at the end of a row or line whose choice is remembered: which choice, or for
/// how many, and the button that forgets it.
fn render_kept(
    detail: Option<&String>,
    kind: Kind,
    button_state: MouseStateHandle,
    action: RememberedChoicesPageAction,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let mut control = Flex::row().with_cross_axis_alignment(CrossAxisAlignment::Center);
    if let Some(detail) = detail {
        control.add_child(
            Container::new(render_state_text(detail.clone(), appearance))
                .with_margin_right(BUTTON_GAP)
                .finish(),
        );
    }
    control.add_child(render_button(
        restore_text(kind),
        button_state,
        action,
        appearance,
    ));
    control.finish()
}

/// The page's title, how many choices are remembered, and the buttons that forget them all and
/// that start the tutorials over.
#[derive(Default)]
struct HeaderWidget {
    restore_all_state: MouseStateHandle,
    reset_tutorials_state: MouseStateHandle,
}

impl SettingsWidget for HeaderWidget {
    type View = RememberedChoicesPageView;

    fn search_terms(&self) -> &str {
        "confirmations tips remembered choices don't ask again don't show again always allow \
         restore reset banners tutorials introductions walkthrough"
    }

    fn render(
        &self,
        view: &Self::View,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        let kept = view.kept_count();
        let mut control = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(render_button(
                crate::t!("settings-remembered-reset-tutorials"),
                self.reset_tutorials_state.clone(),
                RememberedChoicesPageAction::ResetTutorials,
                appearance,
            ));
        let label = if kept == 0 {
            crate::t!("settings-remembered-none")
        } else {
            control.add_child(
                Container::new(render_button(
                    crate::t!("settings-remembered-restore-all"),
                    self.restore_all_state.clone(),
                    RememberedChoicesPageAction::AskToRestoreAll,
                    appearance,
                ))
                .with_margin_left(BUTTON_GAP)
                .finish(),
            );
            crate::t!("settings-remembered-count", count = kept)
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
                    control.finish(),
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
                 rules code vim emacs markdown permission setup"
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
                State::Kept(detail) => render_kept(
                    detail.as_ref(),
                    entry.kind,
                    row.button_state.clone(),
                    RememberedChoicesPageAction::Restore(index),
                    appearance,
                ),
                State::Open | State::Absent => render_state_text(open_text(entry.kind), appearance),
            };
            if row.lines.is_empty() {
                column.add_child(render_body_item::<RememberedChoicesPageAction>(
                    row.label.clone(),
                    None,
                    LocalOnlyIconState::Hidden,
                    ToggleState::Enabled,
                    appearance,
                    control,
                    None,
                ));
                continue;
            }
            column.add_child(build_toggle_element(
                render_toggle(index, row, appearance),
                control,
                appearance,
                None,
            ));
            if row.is_open {
                for (place, (line, state)) in
                    row.lines.iter().zip(&row.line_button_states).enumerate()
                {
                    column.add_child(render_line(
                        line,
                        entry.kind,
                        state.clone(),
                        RememberedChoicesPageAction::RestoreLine {
                            row: index,
                            line: place,
                        },
                        appearance,
                    ));
                }
            }
        }
        Container::new(column.finish())
            .with_margin_bottom(GROUP_BOTTOM_MARGIN)
            .finish()
    }
}

#[cfg(test)]
#[path = "zap_ng_remembered_choices_page_tests.rs"]
mod tests;
