// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The card on which a third-party agent (Claude Code or Codex, over ACP) asks for a permission.
//!
//! It takes the place of the tool call's own card while the question is open. The header says who
//! asks, the body what for, and below stand the agent's own choices, in its words and order. The
//! first one is highlighted, as in the agents' terminal programs, which put their default first.
//!
//! The agent input is hidden meanwhile, and with it the switches for auto-approve, so the header
//! has one of its own.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ai::diff_validation::{DiffDelta, DiffType};
use ai_types::{AIAgentActionId, AIConversationId};
use similar::{DiffOp, TextDiff};
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::color::internal_colors;
use warp_editor::content::buffer::InitialBufferState;
use warp_editor::render::element::VerticalExpansionBehavior;
use warp_util::standardized_path::StandardizedPath;
use warpui::elements::new_scrollable::SingleAxisConfig;
use warpui::elements::{
    Border, ChildView, Clipped, ClippedScrollStateHandle, ConstrainedBox, Container, CornerRadius,
    CrossAxisAlignment, Fill, Flex, MouseStateHandle, NewScrollable, ParentElement, Radius,
    SavePosition, Text,
};
use warpui::keymap::FixedBinding;
use warpui::{
    AppContext, Element, Entity, FocusContext, ModelHandle, SingletonEntity, TypedActionView, View,
    ViewContext, ViewHandle,
};

use crate::ai::agent::icons::yellow_stop_icon;
use crate::ai::blocklist::BlocklistAIActionModel;
use crate::ai::blocklist::action_model::{
    ExternalAnswer, ExternalFileChange, ExternalPermissionRequest, ExternalSubject,
};
use crate::ai::blocklist::block::number_shortcut_buttons::{
    NumberShortcutButtons, NumberShortcutButtonsConfig, numbered_shortcut_button,
};
use crate::ai::blocklist::block::view_impl::{
    CONTENT_HORIZONTAL_PADDING, CONTENT_ITEM_VERTICAL_MARGIN,
};
use crate::ai::blocklist::history_model::{BlocklistAIHistoryEvent, BlocklistAIHistoryModel};
use crate::ai::blocklist::inline_action::ask_user_question_view::render_text_with_markdown_support;
use crate::ai::blocklist::inline_action::inline_action_header::{
    HeaderConfig, INLINE_ACTION_HORIZONTAL_PADDING, InteractionMode,
};
use crate::ai::blocklist::inline_action::requested_action::CTRL_C_KEYSTROKE;
use crate::code::editor::view::{CodeEditorRenderOptions, CodeEditorView};
use crate::code::inline_diff::InlineDiffView;
use crate::editor::InteractionState;
use crate::view_components::action_button::{ButtonSize, KeystrokeSource, NakedTheme};
use crate::view_components::compactible_action_button::{
    CompactibleActionButton, LARGE_SIZE_SWITCH_THRESHOLD, RenderCompactibleActionButton,
    SMALL_SIZE_SWITCH_THRESHOLD,
};

const MAX_BODY_HEIGHT: f32 = 400.;
const MAX_OPTIONS_HEIGHT: f32 = 280.;
/// The same as fractions of the window's height, for windows too low for those.
const MAX_BODY_WINDOW_FRACTION: f32 = 0.3;
const MAX_OPTIONS_WINDOW_FRACTION: f32 = 0.25;
const VERTICAL_SPACING: f32 = 12.;
/// How many unchanged lines are shown around a change.
const CONTEXT_LINES: usize = 3;

pub fn init(app: &mut AppContext) {
    use warpui::keymap::macros::*;

    app.register_fixed_bindings([FixedBinding::new(
        "ctrl-c",
        ExternalQuestionViewAction::Reject,
        id!(ExternalQuestionView::ui_name()),
    )]);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ExternalQuestionViewAction {
    /// Answers with the agent's option at this index.
    Choose(usize),
    Reject,
    AutoApproveForSession,
}

pub(crate) enum ExternalQuestionViewEvent {
    /// Auto-approve is to be on for this conversation and the later ones of the same pane, which
    /// also answers this question, unless a rule of ZapNG's holds it back.
    AutoApproveForSession,
}

pub(crate) struct ExternalQuestionView {
    action_id: AIAgentActionId,
    conversation_id: AIConversationId,
    request: ExternalPermissionRequest,
    action_model: ModelHandle<BlocklistAIActionModel>,
    /// The changes to each file of the question, in its order.
    diffs: Vec<Vec<ViewHandle<InlineDiffView>>>,
    options: ViewHandle<NumberShortcutButtons>,
    auto_approve_button: CompactibleActionButton,
    reject_button: CompactibleActionButton,
    body_scroll: ClippedScrollStateHandle,
    options_scroll: ClippedScrollStateHandle,
}

impl ExternalQuestionView {
    pub(crate) fn new(
        action_id: AIAgentActionId,
        conversation_id: AIConversationId,
        request: ExternalPermissionRequest,
        action_model: ModelHandle<BlocklistAIActionModel>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        let diffs = match &request.subject {
            ExternalSubject::Files(changes) => changes
                .iter()
                .map(|change| diff_views(change, ctx))
                .collect(),
            ExternalSubject::Command(_) | ExternalSubject::Plan(_) | ExternalSubject::Input(_) => {
                Vec::new()
            }
        };

        let options_scroll = ClippedScrollStateHandle::default();
        let builders = request
            .options
            .iter()
            .enumerate()
            .map(|(index, option)| {
                numbered_shortcut_button(
                    index + 1,
                    option.name.clone(),
                    false,
                    false,
                    false,
                    MouseStateHandle::default(),
                    ExternalQuestionViewAction::Choose(index),
                )
            })
            .collect();
        let config = NumberShortcutButtonsConfig::new()
            .with_keyboard_navigation()
            .with_enter_to_activate(true)
            .with_scroll_state(options_scroll.clone());
        let options = ctx.add_typed_action_view(|ctx| {
            NumberShortcutButtons::new_with_config(builders, Some(0), config, ctx)
        });

        let auto_approve_button = CompactibleActionButton::new(
            crate::t!("ai-block-auto-approve-session"),
            None,
            ButtonSize::InlineActionHeader,
            ExternalQuestionViewAction::AutoApproveForSession,
            Icon::FastForward,
            Arc::new(NakedTheme),
            ctx,
        );
        let reject_button = CompactibleActionButton::new(
            crate::t!("common-reject"),
            Some(KeystrokeSource::Fixed(CTRL_C_KEYSTROKE.clone())),
            ButtonSize::InlineActionHeader,
            ExternalQuestionViewAction::Reject,
            Icon::X,
            Arc::new(NakedTheme),
            ctx,
        );

        // The button goes away once auto-approve is on, also when this question stays.
        ctx.subscribe_to_model(&BlocklistAIHistoryModel::handle(ctx), |_, _, event, ctx| {
            if let BlocklistAIHistoryEvent::UpdatedAutoexecuteOverride { .. } = event {
                ctx.notify();
            }
        });

        Self {
            action_id,
            conversation_id,
            request,
            action_model,
            diffs,
            options,
            auto_approve_button,
            reject_button,
            body_scroll: ClippedScrollStateHandle::default(),
            options_scroll,
        }
    }

    pub(crate) fn request(&self) -> &ExternalPermissionRequest {
        &self.request
    }

    fn is_auto_approving(&self, app: &AppContext) -> bool {
        BlocklistAIHistoryModel::as_ref(app)
            .conversation(&self.conversation_id)
            .is_some_and(|conversation| conversation.autoexecute_any_action())
    }

    fn answer(&self, answer: ExternalAnswer, ctx: &mut ViewContext<Self>) {
        self.action_model.update(ctx, |action_model, ctx| {
            action_model.answer_external_question(&self.action_id, answer, ctx);
        });
    }

    fn render_body(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let background = theme.background();
        let text_color = internal_colors::text_main(theme, background);
        let secondary_color = internal_colors::text_sub(theme, background);
        let font_size = appearance.monospace_font_size();
        let text = |text: &str, font_family, color| {
            Text::new(text.to_owned(), font_family, font_size)
                .soft_wrap(true)
                .with_color(color)
                .with_selectable(true)
                .finish()
        };
        let ui_font = appearance.ui_font_family();
        let monospace = appearance.monospace_font_family();

        let mut parts: Vec<Box<dyn Element>> = Vec::new();
        if shows_title(&self.request) {
            parts.push(text(&self.request.title, ui_font, text_color));
        }
        match &self.request.subject {
            ExternalSubject::Command(command) => parts.push(text(command, monospace, text_color)),
            ExternalSubject::Plan(plan) => parts.push(render_text_with_markdown_support(
                plan, font_size, text_color, appearance,
            )),
            ExternalSubject::Input(input) if input.is_empty() => {}
            ExternalSubject::Input(input) => parts.push(text(input, monospace, secondary_color)),
            ExternalSubject::Files(changes) => {
                for (change, diffs) in changes.iter().zip(&self.diffs) {
                    parts.push(text(&change.path, monospace, secondary_color));
                    parts.extend(diffs.iter().map(|diff| ChildView::new(diff).finish()));
                }
            }
        }
        if !self.request.note.is_empty() {
            parts.push(render_text_with_markdown_support(
                &self.request.note,
                font_size,
                secondary_color,
                appearance,
            ));
        }

        let mut column = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        for part in parts {
            column.add_child(
                Container::new(part)
                    .with_margin_bottom(VERTICAL_SPACING)
                    .finish(),
            );
        }
        self.scrollable(
            column.finish(),
            self.body_scroll.clone(),
            (MAX_BODY_HEIGHT, MAX_BODY_WINDOW_FRACTION),
            appearance,
        )
    }

    fn scrollable(
        &self,
        content: Box<dyn Element>,
        handle: ClippedScrollStateHandle,
        (max_height, window_fraction): (f32, f32),
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let scrollable = NewScrollable::vertical(
            SingleAxisConfig::Clipped {
                handle,
                child: content,
            },
            theme.nonactive_ui_detail().into(),
            theme.active_ui_detail().into(),
            Fill::None,
        )
        .with_propagate_mousewheel_if_not_handled(true)
        .finish();
        ConstrainedBox::new(Clipped::new(scrollable).finish())
            .with_max_height(max_height)
            .with_max_window_height_fraction(window_fraction)
            .finish()
    }
}

/// Where the parts of the card that belong to `options` are drawn.
fn options_list_position_id(options: &ViewHandle<NumberShortcutButtons>) -> String {
    format!("external_question_options_{}", options.id())
}

fn auto_approve_position_id(options: &ViewHandle<NumberShortcutButtons>) -> String {
    format!("external_question_auto_approve_{}", options.id())
}

#[cfg(feature = "integration_tests")]
impl ExternalQuestionView {
    /// Where the option at `index` was last drawn, for tests that click it.
    pub(crate) fn option_position_id(&self, index: usize, app: &AppContext) -> String {
        self.options.as_ref(app).button_position_id(index)
    }

    /// The part of the window the options are shown in; those scrolled out lie outside it.
    pub(crate) fn options_list_position_id(&self) -> String {
        options_list_position_id(&self.options)
    }

    pub(crate) fn auto_approve_position_id(&self) -> String {
        auto_approve_position_id(&self.options)
    }
}

/// The header's button that turns auto-approve on.
struct AutoApproveButton {
    button: CompactibleActionButton,
    position_id: String,
}

impl RenderCompactibleActionButton for AutoApproveButton {
    fn render_expanded_button(&self) -> Box<dyn Element> {
        SavePosition::new(self.button.render_expanded_button(), &self.position_id).finish()
    }

    fn render_compact_button(&self) -> Box<dyn Element> {
        SavePosition::new(self.button.render_compact_button(), &self.position_id).finish()
    }
}

/// Whether the agent's title says more than the command shown below it.
fn shows_title(request: &ExternalPermissionRequest) -> bool {
    let title = request.title.trim().trim_matches('`').trim();
    match &request.subject {
        ExternalSubject::Command(command) => {
            !title.is_empty() && !title.contains(command.trim()) && !command.contains(title)
        }
        ExternalSubject::Files(_) | ExternalSubject::Plan(_) | ExternalSubject::Input(_) => {
            !title.is_empty()
        }
    }
}

/// Read-only views of what `change` does to its file, one to each place it touches.
fn diff_views(
    change: &ExternalFileChange,
    ctx: &mut ViewContext<ExternalQuestionView>,
) -> Vec<ViewHandle<InlineDiffView>> {
    let Some((old_text, new_text)) = &change.texts else {
        return Vec::new();
    };
    let pieces = match old_text {
        None => vec![(String::new(), DiffType::creation(new_text.clone()))],
        Some(old_text) => hunks(old_text, new_text)
            .into_iter()
            .map(|(old, new)| {
                let deltas = line_deltas(&old, &new);
                (old, DiffType::update(deltas, None))
            })
            .collect(),
    };
    pieces
        .into_iter()
        .map(|(old_text, diff_type)| {
            let editor = ctx.add_typed_action_view(|ctx| {
                CodeEditorView::new(
                    None,
                    None,
                    CodeEditorRenderOptions::new(VerticalExpansionBehavior::InfiniteHeight),
                    ctx,
                )
                // The agent may have sent a part of the file, so its line numbers are unknown.
                .with_show_line_numbers(false)
            });
            editor.update(ctx, |editor, ctx| {
                editor.set_language_with_local_path(Path::new(&change.path), ctx);
                editor.reset(InitialBufferState::plain_text(&old_text), ctx);
                editor.set_show_nav_bar(false);
                editor.set_interaction_state(InteractionState::Selectable, ctx);
            });
            // Without a registered file, the view neither edits nor saves anything.
            let path = StandardizedPath::try_new(&change.path).ok();
            ctx.add_typed_action_view(|ctx| {
                InlineDiffView::new(editor, Some(diff_type), None, path, ctx)
            })
        })
        .collect()
}

/// The changed places of a text, each with a few unchanged lines around it.
fn hunks(old_text: &str, new_text: &str) -> Vec<(String, String)> {
    let diff = TextDiff::from_lines(old_text, new_text);
    diff.grouped_ops(CONTEXT_LINES)
        .iter()
        .filter_map(|group| {
            let (first, last) = (group.first()?, group.last()?);
            let old = first.old_range().start..last.old_range().end;
            let new = first.new_range().start..last.new_range().end;
            Some((
                diff.old_slices()[old].concat(),
                diff.new_slices()[new].concat(),
            ))
        })
        .collect()
}

/// The lines to replace, counted from 1, to turn `old_text` into `new_text`.
fn line_deltas(old_text: &str, new_text: &str) -> Vec<DiffDelta> {
    let diff = TextDiff::from_lines(old_text, new_text);
    diff.ops()
        .iter()
        .filter(|op| !matches!(op, DiffOp::Equal { .. }))
        .map(|op| {
            let old = op.old_range();
            DiffDelta {
                replacement_line_range: old.start + 1..old.end + 1,
                insertion: diff.new_slices()[op.new_range()].concat(),
            }
        })
        .collect()
}

impl Entity for ExternalQuestionView {
    type Event = ExternalQuestionViewEvent;
}

impl View for ExternalQuestionView {
    fn ui_name() -> &'static str {
        "ExternalQuestionView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let mut action_buttons: Vec<Rc<dyn RenderCompactibleActionButton>> = Vec::new();
        let mut size_switch_threshold = SMALL_SIZE_SWITCH_THRESHOLD;
        if !self.is_auto_approving(app) {
            action_buttons.push(Rc::new(AutoApproveButton {
                button: self.auto_approve_button.clone(),
                position_id: auto_approve_position_id(&self.options),
            }));
            size_switch_threshold = LARGE_SIZE_SWITCH_THRESHOLD;
        }
        action_buttons.push(Rc::new(self.reject_button.clone()));
        let header = HeaderConfig::new(
            crate::t!(
                "ai-external-question-title",
                agent = self.request.agent.display_name()
            ),
            app,
        )
        .with_icon(yellow_stop_icon(appearance))
        .with_corner_radius_override(CornerRadius::with_top(Radius::Pixels(7.)))
        .with_interaction_mode(InteractionMode::ActionButtons {
            action_buttons,
            size_switch_threshold,
        })
        .render(app);

        let body = Container::new(self.render_body(app))
            .with_padding_top(VERTICAL_SPACING)
            .with_padding_left(INLINE_ACTION_HORIZONTAL_PADDING)
            .with_padding_right(INLINE_ACTION_HORIZONTAL_PADDING)
            .finish();
        let options_list = self.scrollable(
            ChildView::new(&self.options).finish(),
            self.options_scroll.clone(),
            (MAX_OPTIONS_HEIGHT, MAX_OPTIONS_WINDOW_FRACTION),
            appearance,
        );
        let options = Container::new(
            SavePosition::new(options_list, &options_list_position_id(&self.options)).finish(),
        )
        .with_padding_left(INLINE_ACTION_HORIZONTAL_PADDING)
        .with_padding_right(INLINE_ACTION_HORIZONTAL_PADDING)
        .with_padding_bottom(VERTICAL_SPACING)
        .finish();

        Container::new(
            Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_child(header)
                .with_child(body)
                .with_child(options)
                .finish(),
        )
        .with_margin_left(CONTENT_HORIZONTAL_PADDING)
        .with_margin_right(CONTENT_HORIZONTAL_PADDING)
        .with_margin_bottom(CONTENT_ITEM_VERTICAL_MARGIN)
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
        .with_background_color(theme.background().into_solid())
        .with_border(Border::all(1.).with_border_fill(internal_colors::neutral_4(theme)))
        .finish()
    }

    fn on_focus(&mut self, focus_ctx: &FocusContext, ctx: &mut ViewContext<Self>) {
        if focus_ctx.is_self_focused() {
            ctx.focus(&self.options);
        }
    }
}

impl TypedActionView for ExternalQuestionView {
    type Action = ExternalQuestionViewAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        let answer = match action {
            ExternalQuestionViewAction::Choose(index) => {
                let Some(option) = self.request.options.get(*index) else {
                    return;
                };
                ExternalAnswer::Chosen(option.clone())
            }
            ExternalQuestionViewAction::Reject => ExternalAnswer::Refused,
            ExternalQuestionViewAction::AutoApproveForSession => {
                ctx.emit(ExternalQuestionViewEvent::AutoApproveForSession);
                return;
            }
        };
        self.answer(answer, ctx);
    }
}

#[cfg(test)]
#[path = "external_question_view_tests.rs"]
mod tests;
