// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The profile selector: a field on top of the list of profiles to connect to. Typing filters
//! the list, and an address typed (`[user@]host[:port]`) can be connected to directly: the row
//! for it stands under the matches for whatever is typed, and says so when the text is no
//! address.

use std::time::Duration;

use instant::Instant;
use pathfinder_color::ColorU;
use pathfinder_geometry::vector::vec2f;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::theme::Fill;
use warp_editor::editor::NavigationKey;
use warpui::elements::{
    Align, Border, ChildAnchor, ChildView, Clipped, ClippedScrollStateHandle, ClippedScrollable,
    ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Dismiss, DropShadow, Element,
    Empty, Fill as ElementFill, Flex, Hoverable, MainAxisAlignment, MainAxisSize, MouseStateHandle,
    OffsetPositioning, ParentAnchor, ParentElement, ParentOffsetBounds, Radius, SavePosition,
    ScrollTarget, ScrollToPositionMode, ScrollbarWidth, Shrinkable, Stack, Text,
};
use warpui::platform::Cursor;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::UiComponent;
use warpui::units::IntoPixels;
use warpui::{
    AppContext, Entity, FocusContext, Gradient, SingletonEntity, TypedActionView, View,
    ViewContext, ViewHandle,
};
use zap_ng_ssh_manager::profiles::{
    GROUP_PATH_SEPARATOR, Profile, SelectorAction, SelectorGroup, SelectorOption, filter_options,
    group_profiles, move_selection, parse_quick_connect, selector_options,
};

use super::{SshProfiles, icons, widgets};
use crate::editor::{
    EditorView, Event as EditorEvent, PropagateAndNoOpEscapeKey, PropagateAndNoOpNavigationKeys,
    SingleLineEditorOptions, TextOptions,
};
use crate::ui_components::icons::Icon;

/// The size and place of the command palette, which this modal sits in the place of.
const WIDTH: f32 = 640.;
const MAX_HEIGHT: f32 = 464.;
const MARGIN_TOP: f32 = 117.;
const INPUT_PADDING_VERTICAL: f32 = 16.;
const PADDING_HORIZONTAL: f32 = 24.;
/// The space left and right of a row's highlight.
const ROW_GUTTER: f32 = 4.;
const ROW_PADDING_VERTICAL: f32 = 6.;
const ICON_SIZE: f32 = 16.;
/// How dark the workspace behind the modal gets, of 255.
const BACKDROP_OPACITY: u8 = 102;
/// The rows PageUp and PageDown move by.
const PAGE: isize = 10;
const SELECTED_ROW_POSITION_ID: &str = "ssh_profile_selector:selected_row";
/// The height over which the rows fade out at the lower edge of the list, where it is cut:
/// the list goes on below.
const LIST_FADE_HEIGHT: f32 = 24.;

/// What the selector asks of the workspace.
#[derive(Clone, Debug, PartialEq)]
pub enum SshProfileSelectorEvent {
    Close,
    /// Connect to each of these, noting them as used recently.
    Launch(Vec<Profile>),
    /// Show the page that lists the profiles for editing.
    ManageProfiles,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SshProfileSelectorAction {
    /// The row at this place in the list was clicked.
    Choose(usize),
    /// Open every profile of the group asked about.
    ConfirmOpenGroup,
    /// Back to the list without opening the group.
    CancelOpenGroup,
    Close,
}

/// The question asked before a whole group is opened.
#[derive(Clone, Debug, PartialEq)]
struct OpenGroupQuestion {
    group: String,
    count: usize,
}

/// Tells a backspace key that is held from one pressed again, from the times its effects
/// arrive at: backspace on the empty field puts the selected row's address into the field,
/// and the key still held must not then delete that address again.
#[derive(Default)]
struct BackspaceHold {
    /// When backspace last did something.
    last: Option<Instant>,
    /// The address put into the field while the key was repeating.
    filled: Option<String>,
}

impl BackspaceHold {
    /// Backspaces closer together than this come from one held key.
    const REPEAT: Duration = Duration::from_millis(200);

    fn is_repeating(&self, now: Instant) -> bool {
        self.last
            .is_some_and(|last| now.saturating_duration_since(last) < Self::REPEAT)
    }

    /// Backspace on the empty field put `address` into it.
    fn filled(&mut self, address: &str, now: Instant) {
        self.filled = self.is_repeating(now).then(|| address.to_string());
        self.last = Some(now);
    }

    /// Backspace took text from the field. Returns the address to put back when the key that
    /// put it there is still held.
    fn shortened(&mut self, now: Instant) -> Option<String> {
        let repeating = self.is_repeating(now);
        self.last = Some(now);
        if !repeating {
            self.filled = None;
        }
        self.filled.clone()
    }

    /// The field changed in another way.
    fn reset(&mut self) {
        *self = Self::default();
    }
}

pub struct SshProfileSelector {
    editor: ViewHandle<EditorView>,
    /// The text of the field, as the list was last filtered by.
    filter: String,
    /// Every row there is, before filtering.
    options: Vec<SelectorOption>,
    /// The rows listed, in order.
    shown: Vec<SelectorOption>,
    selected: usize,
    /// One for each row listed, by its place.
    row_states: Vec<MouseStateHandle>,
    scroll_state: ClippedScrollStateHandle,
    question: Option<OpenGroupQuestion>,
    /// The text that was to be connected to and reads as no address. It stays in the field,
    /// and the notice goes with the next change to it.
    unparsed: Option<String>,
    open_button: MouseStateHandle,
    cancel_button: MouseStateHandle,
    backspace: BackspaceHold,
}

/// The name of a row the selector names itself.
fn row_label(option: &SelectorOption, filter: &str) -> String {
    match &option.action {
        SelectorAction::ClearRecent => crate::t!("ssh-profiles-selector-clear-recent"),
        SelectorAction::OpenGroup { .. } => crate::t!("ssh-profiles-selector-open-all-in-group"),
        SelectorAction::ManageProfiles => crate::t!("ssh-profiles-selector-manage-profiles"),
        SelectorAction::QuickConnect => {
            crate::t!(
                "ssh-profiles-selector-quick-connect",
                address = filter.trim()
            )
        }
        SelectorAction::Recent(_) | SelectorAction::Launch(_) => option.name.clone(),
    }
}

/// The muted text beside a row's name.
fn row_description(option: &SelectorOption) -> String {
    match &option.action {
        SelectorAction::OpenGroup { count, .. } => {
            let count = *count;
            crate::t!("ssh-profiles-selector-profile-count", count = count)
        }
        SelectorAction::QuickConnect => crate::t!("ssh-profiles-selector-quick-connect-type"),
        _ => option.description.clone(),
    }
}

fn row_icon(option: &SelectorOption) -> Icon {
    match &option.action {
        SelectorAction::Recent(_) => Icon::History,
        SelectorAction::ClearRecent => Icon::XCircle,
        // The profile's own icon; one without is a server, or a network where it is built in.
        SelectorAction::Launch(_) => icons::icon_by_name(&option.icon).unwrap_or({
            if option.group == SelectorGroup::BuiltIn {
                Icon::Dataflow
            } else {
                Icon::Server01
            }
        }),
        SelectorAction::OpenGroup { .. } => Icon::LayersThree01,
        SelectorAction::ManageProfiles => Icon::Settings,
        SelectorAction::QuickConnect => Icon::ArrowRight,
    }
}

/// The rows to list for `filter`: those it matches, best first, then the row that connects
/// to what is typed, whatever is typed.
fn rows_for(options: &[SelectorOption], filter: &str) -> Vec<SelectorOption> {
    filter_options(
        options,
        filter,
        |option| row_label(option, filter),
        |text, query| {
            fuzzy_match::match_indices_case_insensitive(text, query).map(|result| result.score)
        },
    )
}

impl SshProfileSelector {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            let mut editor = EditorView::single_line(
                SingleLineEditorOptions {
                    text: TextOptions::ui_text(Some(appearance.ui_font_subheading()), appearance),
                    propagate_and_no_op_vertical_navigation_keys:
                        PropagateAndNoOpNavigationKeys::Always,
                    propagate_and_no_op_escape_key: PropagateAndNoOpEscapeKey::PropagateFirst,
                    ..Default::default()
                },
                ctx,
            );
            editor.set_placeholder_text(crate::t!("ssh-profiles-selector-placeholder"), ctx);
            editor
        });
        ctx.subscribe_to_view(&editor, |me, _, event, ctx| {
            me.handle_editor_event(event, Instant::now(), ctx);
        });
        ctx.subscribe_to_model(&SshProfiles::handle(ctx), |me, _, _, ctx| {
            me.reload(ctx);
        });

        let mut selector = Self {
            editor,
            filter: String::new(),
            options: Vec::new(),
            shown: Vec::new(),
            selected: 0,
            row_states: Vec::new(),
            scroll_state: ClippedScrollStateHandle::default(),
            question: None,
            unparsed: None,
            open_button: MouseStateHandle::default(),
            cancel_button: MouseStateHandle::default(),
            backspace: BackspaceHold::default(),
        };
        selector.reload(ctx);
        selector
    }

    /// Starts over for a new showing: an empty field, the first row selected, the list at its
    /// top, and the keys going to the field.
    pub fn on_open(&mut self, ctx: &mut ViewContext<Self>) {
        self.editor.update(ctx, |editor, ctx| {
            editor.system_clear_buffer(true, ctx);
        });
        self.filter.clear();
        self.question = None;
        self.unparsed = None;
        self.backspace.reset();
        self.selected = 0;
        self.reload(ctx);
        self.scroll_state.scroll_to(0f32.into_pixels());
        ctx.focus(&self.editor);
    }

    /// Reads the profiles again and lists them for the text in the field.
    fn reload(&mut self, ctx: &mut ViewContext<Self>) {
        let profiles = SshProfiles::as_ref(ctx);
        self.options = selector_options(
            profiles.document(),
            profiles.builtins(),
            &profiles.state().recent,
        );
        self.refresh(ctx);
    }

    /// Lists the rows for the text in the field. The selection stays at its place in the
    /// list, or at the last row when the list got shorter.
    fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        self.shown = rows_for(&self.options, &self.filter);
        self.selected = self.selected.min(self.shown.len().saturating_sub(1));
        if self.row_states.len() < self.shown.len() {
            self.row_states
                .resize_with(self.shown.len(), MouseStateHandle::default);
        }
        self.keep_selection_in_view();
        ctx.notify();
    }

    fn keep_selection_in_view(&self) {
        self.scroll_state.scroll_to_position(ScrollTarget {
            position_id: SELECTED_ROW_POSITION_ID.to_string(),
            mode: ScrollToPositionMode::FullyIntoView,
        });
    }

    fn set_filter(&mut self, filter: String, ctx: &mut ViewContext<Self>) {
        if filter != self.filter {
            self.filter = filter;
            self.question = None;
            self.unparsed = None;
            self.refresh(ctx);
        }
    }

    fn move_by(&mut self, delta: isize, ctx: &mut ViewContext<Self>) {
        if self.question.is_some() {
            return;
        }
        self.selected = move_selection(self.selected, self.shown.len(), delta);
        self.keep_selection_in_view();
        ctx.notify();
    }

    fn handle_editor_event(
        &mut self,
        event: &EditorEvent,
        now: Instant,
        ctx: &mut ViewContext<Self>,
    ) {
        match event {
            EditorEvent::Edited(_) => {
                let text = self.editor.as_ref(ctx).buffer_text(ctx);
                self.text_changed(text, now, ctx);
            }
            EditorEvent::Navigate(NavigationKey::Up) => self.move_by(-1, ctx),
            EditorEvent::Navigate(NavigationKey::Down) => self.move_by(1, ctx),
            EditorEvent::Navigate(NavigationKey::PageUp) => self.move_by(-PAGE, ctx),
            EditorEvent::Navigate(NavigationKey::PageDown) => self.move_by(PAGE, ctx),
            EditorEvent::BackspaceOnEmptyBuffer => self.backspace_on_empty_field(now, ctx),
            EditorEvent::Enter => {
                if self.question.is_some() {
                    self.confirm_open_group(ctx);
                } else {
                    self.choose(self.selected, ctx);
                }
            }
            EditorEvent::Escape => self.escape(ctx),
            _ => {}
        }
    }

    /// The field now holds `text`.
    fn text_changed(&mut self, text: String, now: Instant, ctx: &mut ViewContext<Self>) {
        if text == self.filter {
            return;
        }
        let shortened = text.len() < self.filter.len() && self.filter.starts_with(&text);
        if shortened {
            if let Some(address) = self.backspace.shortened(now) {
                // The backspace that put the address into the field is still held: the
                // address stays whole until the key is let go.
                self.editor.update(ctx, |editor, ctx| {
                    editor.set_buffer_text(&address, ctx);
                });
                return;
            }
        } else {
            self.backspace.reset();
        }
        self.set_filter(text, ctx);
    }

    /// Backspace with nothing typed: leaves the question when one is asked; otherwise puts
    /// the address of the selected profile into the field, to be edited and connected to.
    fn backspace_on_empty_field(&mut self, now: Instant, ctx: &mut ViewContext<Self>) {
        if self.question.take().is_some() {
            ctx.notify();
            return;
        }
        let Some(address) = self
            .shown
            .get(self.selected)
            .and_then(|option| option.free_input_equivalent.clone())
            .filter(|address| !address.is_empty())
        else {
            return;
        };
        self.backspace.filled(&address, now);
        self.editor.update(ctx, |editor, ctx| {
            editor.set_buffer_text(&address, ctx);
        });
        self.set_filter(address, ctx);
    }

    fn escape(&mut self, ctx: &mut ViewContext<Self>) {
        if self.question.take().is_some() {
            ctx.notify();
        } else {
            ctx.emit(SshProfileSelectorEvent::Close);
        }
    }

    /// Does what the row at `index` is for.
    fn choose(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let Some(option) = self.shown.get(index).cloned() else {
            return;
        };
        match option.action {
            SelectorAction::Recent(profile) | SelectorAction::Launch(profile) => {
                ctx.emit(SshProfileSelectorEvent::Launch(vec![profile]));
            }
            SelectorAction::ClearRecent => {
                SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
                    profiles.update_state(ctx, |state| state.clear_recent());
                });
                ctx.emit(SshProfileSelectorEvent::Close);
            }
            SelectorAction::OpenGroup { group, count } => {
                self.selected = index;
                self.question = Some(OpenGroupQuestion { group, count });
                ctx.notify();
            }
            SelectorAction::ManageProfiles => ctx.emit(SshProfileSelectorEvent::ManageProfiles),
            SelectorAction::QuickConnect => match parse_quick_connect(&self.filter) {
                Some(profile) => ctx.emit(SshProfileSelectorEvent::Launch(vec![profile])),
                None => {
                    // The text stays in the field to be corrected.
                    self.selected = index;
                    self.unparsed = Some(self.filter.trim().to_string());
                    ctx.notify();
                }
            },
        }
    }

    /// Chooses the first listed row that opens a whole group, as a click on it does. Returns
    /// whether there was one.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn choose_first_open_group_row(&mut self, ctx: &mut ViewContext<Self>) -> bool {
        let index = self
            .shown
            .iter()
            .position(|option| matches!(option.action, SelectorAction::OpenGroup { .. }));
        match index {
            Some(index) => {
                self.choose(index, ctx);
                true
            }
            None => false,
        }
    }

    fn confirm_open_group(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(question) = self.question.take() else {
            return;
        };
        let profiles = group_profiles(SshProfiles::as_ref(ctx).document(), &question.group);
        if profiles.is_empty() {
            // The group went away while the question stood.
            ctx.notify();
        } else {
            ctx.emit(SshProfileSelectorEvent::Launch(profiles));
        }
    }

    fn render_input(&self) -> Box<dyn Element> {
        Container::new(Clipped::new(ChildView::new(&self.editor).finish()).finish())
            .with_vertical_padding(INPUT_PADDING_VERTICAL)
            .with_horizontal_padding(PADDING_HORIZONTAL)
            .finish()
    }

    /// The notice that the text typed could not be connected to, under the field.
    fn render_unparsed(&self, query: &str, appearance: &Appearance) -> Box<dyn Element> {
        let error = appearance.theme().ui_error_color();
        Container::new(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.)
                .with_child(widgets::icon(
                    Icon::AlertTriangle,
                    Fill::Solid(error),
                    ICON_SIZE,
                ))
                .with_child(
                    Shrinkable::new(
                        1.,
                        Text::new_inline(
                            crate::t!("ssh-profiles-selector-could-not-parse", query = query),
                            appearance.ui_font_family(),
                            appearance.ui_font_size(),
                        )
                        .with_color(error)
                        .finish(),
                    )
                    .finish(),
                )
                .finish(),
        )
        .with_padding_bottom(8.)
        .with_horizontal_padding(PADDING_HORIZONTAL)
        .finish()
    }

    /// The line above the first row of a group: its name, or for a group inside others the
    /// names on its path. The profiles of no group stand under "Ungrouped"; the other rows
    /// of no group (the one that manages the profiles) under a rule.
    fn render_group_header(
        &self,
        group: &SelectorGroup,
        first: &SelectorOption,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let color: ColorU = theme.sub_text_color(theme.surface_2()).into();
        let name = |text: String| {
            Text::new_inline(
                text,
                appearance.ui_font_family(),
                appearance.ui_font_footnote(),
            )
            .with_color(color)
            .finish()
        };
        let content = match group {
            SelectorGroup::None if matches!(first.action, SelectorAction::Launch(_)) => {
                name(crate::t!("ssh-profiles-selector-group-ungrouped"))
            }
            SelectorGroup::None => {
                return Container::new(
                    ConstrainedBox::new(Empty::new().finish())
                        .with_height(1.)
                        .finish(),
                )
                .with_background(theme.outline())
                .with_margin_top(6.)
                .with_margin_bottom(6.)
                .with_margin_left(PADDING_HORIZONTAL)
                .with_margin_right(PADDING_HORIZONTAL)
                .finish();
            }
            SelectorGroup::Recent => name(crate::t!("ssh-profiles-selector-group-recent")),
            SelectorGroup::BuiltIn => name(crate::t!("ssh-profiles-selector-group-built-in")),
            SelectorGroup::Path(path) => {
                let mut row = Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(4.);
                for (index, segment) in path.split(GROUP_PATH_SEPARATOR).enumerate() {
                    if index > 0 {
                        row.add_child(
                            ConstrainedBox::new(
                                Icon::ChevronRight
                                    .to_warpui_icon(Fill::Solid(color))
                                    .finish(),
                            )
                            .with_width(10.)
                            .with_height(10.)
                            .finish(),
                        );
                    }
                    row.add_child(name(segment.to_string()));
                }
                row.finish()
            }
        };
        Container::new(content)
            .with_padding_top(10.)
            .with_padding_bottom(4.)
            .with_horizontal_padding(PADDING_HORIZONTAL)
            .finish()
    }

    /// A key's name with the sign of what the key does, as shown at the right of the selected
    /// row.
    fn render_key_badge(
        &self,
        key: String,
        icon: Icon,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let color: ColorU = theme.sub_text_color(theme.surface_2()).into();
        widgets::badge_box(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(4.)
                .with_child(
                    Text::new_inline(
                        key,
                        appearance.ui_font_family(),
                        appearance.ui_font_overline(),
                    )
                    .with_color(color)
                    .finish(),
                )
                .with_child(
                    ConstrainedBox::new(icon.to_warpui_icon(Fill::Solid(color)).finish())
                        .with_width(10.)
                        .with_height(10.)
                        .finish(),
                )
                .finish(),
            theme,
        )
    }

    fn render_row(
        &self,
        index: usize,
        option: &SelectorOption,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let selected = index == self.selected;
        let main_color: ColorU = theme.main_text_color(theme.surface_2()).into();
        let sub_color: ColorU = theme.sub_text_color(theme.surface_2()).into();

        let is_profile = matches!(
            option.action,
            SelectorAction::Recent(_) | SelectorAction::Launch(_)
        );
        let icon_color = icons::tint(
            &option.color,
            Fill::Solid(if is_profile { main_color } else { sub_color }),
        );
        let icon = widgets::icon(row_icon(option), icon_color, ICON_SIZE);

        let title = row_label(option, &self.filter);
        let description = row_description(option);
        let mut texts = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.);
        if !description.is_empty() && description != title {
            texts.add_child(widgets::name_text(title, main_color, appearance).finish());
            texts.add_child(
                Shrinkable::new(
                    1.,
                    widgets::description_text(description, sub_color, appearance).finish(),
                )
                .finish(),
            );
        } else {
            texts.add_child(
                Shrinkable::new(
                    1.,
                    widgets::name_text(title, main_color, appearance).finish(),
                )
                .finish(),
            );
        }

        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(12.)
            .with_child(icon)
            .with_child(Shrinkable::new(1., Clipped::new(texts.finish()).finish()).finish());
        if selected {
            if option.free_input_equivalent.is_some() {
                row.add_child(self.render_key_badge(
                    crate::t!("ssh-profiles-selector-key-backspace"),
                    Icon::Pencil,
                    appearance,
                ));
            }
            row.add_child(self.render_key_badge(
                crate::t!("ssh-profiles-selector-key-enter"),
                Icon::ArrowRight,
                appearance,
            ));
        }
        let row = row.finish();

        // Only the selected row is marked, as in the command palette: a second mark under
        // the pointer would read as a second selection.
        let selected_background = widgets::row_background(theme, true, false);
        let row = Hoverable::new(self.row_states[index].clone(), move |_| {
            let mut container = Container::new(row)
                .with_vertical_padding(ROW_PADDING_VERTICAL)
                .with_horizontal_padding(PADDING_HORIZONTAL - ROW_GUTTER)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)));
            let background = if selected { selected_background } else { None };
            if let Some(background) = background {
                container = container.with_background(background);
            }
            container.finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(SshProfileSelectorAction::Choose(index));
        })
        .finish();
        let row = Container::new(row)
            .with_horizontal_padding(ROW_GUTTER)
            .finish();
        if selected {
            SavePosition::new(row, SELECTED_ROW_POSITION_ID).finish()
        } else {
            row
        }
    }

    fn render_list(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        if self.shown.is_empty() {
            return Container::new(
                Text::new_inline(
                    crate::t!("common-no-results"),
                    appearance.ui_font_family(),
                    appearance.ui_font_body_large(),
                )
                .with_color(theme.sub_text_color(theme.surface_2()).into())
                .finish(),
            )
            .with_vertical_padding(ROW_PADDING_VERTICAL)
            .with_horizontal_padding(PADDING_HORIZONTAL)
            .finish();
        }

        let any_group = self
            .shown
            .iter()
            .any(|option| option.group != SelectorGroup::None);
        let mut list = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        let mut previous: Option<&SelectorGroup> = None;
        for (index, option) in self.shown.iter().enumerate() {
            let starts_group = match previous {
                Some(previous) => previous != &option.group,
                None => option.group != SelectorGroup::None,
            };
            if any_group && starts_group {
                list.add_child(self.render_group_header(&option.group, option, appearance));
            }
            previous = Some(&option.group);
            list.add_child(self.render_row(index, option, appearance));
        }

        // The room under the last row keeps it clear of the fade once the list is scrolled
        // to its end.
        let list = Container::new(list.finish())
            .with_padding_bottom(LIST_FADE_HEIGHT)
            .finish();
        let scrollable = ClippedScrollable::vertical(
            self.scroll_state.clone(),
            list,
            ScrollbarWidth::Auto,
            theme.nonactive_ui_detail().into(),
            theme.active_ui_detail().into(),
            ElementFill::None,
        )
        .with_overlayed_scrollbar()
        .finish();
        let background: ColorU = theme.surface_2().into();
        let fade = ConstrainedBox::new(
            Container::new(Empty::new().finish())
                .with_background_gradient(
                    vec2f(0., 0.),
                    vec2f(0., 1.),
                    Gradient {
                        start: ColorU::new(background.r, background.g, background.b, 0),
                        end: background,
                    },
                )
                .finish(),
        )
        .with_width(WIDTH - 2.)
        .with_height(LIST_FADE_HEIGHT)
        .finish();
        let mut stack = Stack::new().with_child(scrollable);
        // The keys bring the last row to the list's lower edge, where the fade would lie
        // over it: with that row selected the list has no more to hint at.
        if self.selected + 1 < self.shown.len() {
            stack.add_positioned_child(
                fade,
                OffsetPositioning::offset_from_parent(
                    vec2f(0., 0.),
                    ParentOffsetBounds::ParentByPosition,
                    ParentAnchor::BottomLeft,
                    ChildAnchor::BottomLeft,
                ),
            );
        }
        stack.finish()
    }

    /// The question in the place of the list, with its two answers.
    fn render_question(
        &self,
        question: &OpenGroupQuestion,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let text = Text::new(
            {
                let count = question.count;
                crate::t!(
                    "ssh-profiles-selector-open-profiles-question",
                    count = count
                )
            },
            appearance.ui_font_family(),
            appearance.ui_font_body_large(),
        )
        .with_color(theme.main_text_color(theme.surface_2()).into())
        .finish();
        let open = appearance
            .ui_builder()
            .button(ButtonVariant::Accent, self.open_button.clone())
            .with_text_label(crate::t!("ssh-profiles-selector-open"))
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(SshProfileSelectorAction::ConfirmOpenGroup);
            })
            .finish();
        let cancel = appearance
            .ui_builder()
            .button(ButtonVariant::Secondary, self.cancel_button.clone())
            .with_text_label(crate::t!("common-cancel"))
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(SshProfileSelectorAction::CancelOpenGroup);
            })
            .finish();
        Container::new(
            Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(16.)
                .with_child(text)
                .with_child(
                    Flex::row()
                        .with_main_axis_size(MainAxisSize::Max)
                        .with_main_axis_alignment(MainAxisAlignment::End)
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_spacing(8.)
                        .with_child(cancel)
                        .with_child(open)
                        .finish(),
                )
                .finish(),
        )
        .with_padding_top(8.)
        .with_padding_bottom(6.)
        .with_horizontal_padding(PADDING_HORIZONTAL)
        .finish()
    }
}

impl Entity for SshProfileSelector {
    type Event = SshProfileSelectorEvent;
}

impl TypedActionView for SshProfileSelector {
    type Action = SshProfileSelectorAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            SshProfileSelectorAction::Choose(index) => self.choose(*index, ctx),
            SshProfileSelectorAction::ConfirmOpenGroup => self.confirm_open_group(ctx),
            SshProfileSelectorAction::CancelOpenGroup => {
                self.question = None;
                ctx.focus(&self.editor);
                ctx.notify();
            }
            SshProfileSelectorAction::Close => ctx.emit(SshProfileSelectorEvent::Close),
        }
    }
}

impl View for SshProfileSelector {
    fn ui_name() -> &'static str {
        "SshProfileSelector"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();

        let body = match &self.question {
            Some(question) => self.render_question(question, appearance),
            None => self.render_list(appearance),
        };
        let mut content = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(self.render_input());
        if let Some(query) = &self.unparsed {
            content.add_child(self.render_unparsed(query, appearance));
        }
        let content = content
            .with_child(Shrinkable::new(1., body).finish())
            .finish();

        let panel = Container::new(
            ConstrainedBox::new(content)
                .with_width(WIDTH)
                .with_max_height(MAX_HEIGHT)
                .finish(),
        )
        .with_background(theme.surface_2())
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_margin_top(MARGIN_TOP)
        .with_padding_bottom(4.)
        .with_drop_shadow(DropShadow::default())
        .finish();

        Container::new(
            Align::new(
                Dismiss::new(panel)
                    .on_dismiss(|ctx, _| {
                        ctx.dispatch_typed_action(SshProfileSelectorAction::Close);
                    })
                    .prevent_interaction_with_other_elements()
                    .finish(),
            )
            .top_center()
            .finish(),
        )
        .with_background_color(ColorU::new(0, 0, 0, BACKDROP_OPACITY))
        .finish()
    }

    fn on_focus(&mut self, focus_ctx: &FocusContext, ctx: &mut ViewContext<Self>) {
        if focus_ctx.is_self_focused() {
            ctx.focus(&self.editor);
        }
    }
}

#[cfg(test)]
#[path = "selector_view_tests.rs"]
mod tests;
