// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The row that shows which files a third-party agent (Claude Code or Codex, over ACP) changed.
//!
//! Such an agent writes the files itself, so unlike the edits of ZapNG's own agent
//! ([`super::code_diff_view`]) there is nothing here to accept, refine or undo: the row says what
//! was done to each file and shows the change, and a file's name opens the file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ai::agent::action::FileEdit;
use ai::agent::action_result::{AIAgentActionResultType, RequestFileEditsResult};
use ai::paths::host_native_absolute_path;
use ai_types::AIAgentActionId;
use pathfinder_geometry::vector::vec2f;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::color::internal_colors;
use warpui::elements::new_scrollable::SingleAxisConfig;
use warpui::elements::{
    Border, ChildAnchor, ChildView, Clipped, ClippedScrollStateHandle, ConstrainedBox, Container,
    CornerRadius, CrossAxisAlignment, Fill, Flex, Hoverable, MainAxisAlignment, MainAxisSize,
    MouseStateHandle, NewScrollable, OffsetPositioning, ParentAnchor, ParentElement,
    ParentOffsetBounds, Radius, SavePosition, Shrinkable, Stack, Text,
};
use warpui::platform::Cursor;
use warpui::ui_components::components::UiComponent;
use warpui::{
    AppContext, Element, Entity, EntityId, ModelHandle, SingletonEntity, TypedActionView, View,
    ViewContext, ViewHandle,
};

use crate::ai::agent::icons::gray_stop_icon;
use crate::ai::blocklist::BlocklistAIActionModel;
use crate::ai::blocklist::action_model::{
    AIActionStatus, BlocklistAIActionEvent, ExternalEditKind, ExternalFileEdit, external_file_edits,
};
use crate::ai::blocklist::block::view_impl::{
    CONTENT_HORIZONTAL_PADDING, CONTENT_ITEM_VERTICAL_MARGIN,
};
use crate::ai::blocklist::inline_action::external_diff::{diff_views, line_counts};
use crate::ai::blocklist::inline_action::inline_action_header::{
    ICON_MARGIN, INLINE_ACTION_HEADER_VERTICAL_PADDING, INLINE_ACTION_HORIZONTAL_PADDING,
};
use crate::ai::blocklist::inline_action::inline_action_icons::{
    cancelled_icon, green_check_icon, icon_size, red_x_icon,
};
use crate::code::diff_viewer::DiffViewer;
use crate::code::editor::view::CodeEditorEvent;
use crate::code::editor::{add_color, remove_color};
use crate::code::inline_diff::InlineDiffView;

/// The height at which the changes to one file start to scroll.
const MAX_CHANGES_HEIGHT: f32 = 320.;
const HUNK_SPACING: f32 = 8.;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ExternalEditViewAction {
    /// Shows or hides the changes to the file at this index.
    ToggleChanges(usize),
    OpenFile(usize),
}

pub(crate) enum ExternalEditViewEvent {
    OpenFile(PathBuf),
    EditorFocused,
    TextSelected,
    CopiedEmptyText,
    ChangesToggled,
}

/// How far the edit has come.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Progress {
    Running,
    Done,
    /// With what the agent says went wrong, which may be nothing.
    Failed(String),
    /// Refused, or given up before it was done.
    Cancelled,
}

struct ShownFile {
    edit: ExternalFileEdit,
    diffs: Vec<ViewHandle<InlineDiffView>>,
    added: usize,
    removed: usize,
    scroll: ClippedScrollStateHandle,
    header_mouse: MouseStateHandle,
    name_mouse: MouseStateHandle,
}

pub(crate) struct ExternalEditView {
    action_id: AIAgentActionId,
    action_model: ModelHandle<BlocklistAIActionModel>,
    /// What the agent calls the edit, shown while it has not named a file.
    title: String,
    working_directory: Option<String>,
    /// Whether the conversation was opened again from history, where nothing still runs.
    is_restored: bool,
    file_edits: Vec<FileEdit>,
    files: Vec<ShownFile>,
    /// Whether the user has the changes to a file shown, by its path.
    is_expanded: HashMap<String, bool>,
}

impl ExternalEditView {
    pub(crate) fn new(
        action_id: AIAgentActionId,
        title: String,
        file_edits: Vec<FileEdit>,
        working_directory: Option<String>,
        is_restored: bool,
        action_model: ModelHandle<BlocklistAIActionModel>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        ctx.subscribe_to_model(&action_model, |me, _, event, ctx| match event {
            BlocklistAIActionEvent::ExternalEditAmended {
                action_id,
                file_edits,
            } if *action_id == me.action_id => me.set_file_edits(file_edits.clone(), ctx),
            BlocklistAIActionEvent::FinishedAction { action_id, .. }
                if *action_id == me.action_id =>
            {
                ctx.notify();
            }
            _ => {}
        });
        let mut view = Self {
            action_id,
            action_model,
            title,
            working_directory,
            is_restored,
            file_edits: Vec::new(),
            files: Vec::new(),
            is_expanded: HashMap::new(),
        };
        view.set_file_edits(file_edits, ctx);
        view
    }

    pub(crate) fn set_file_edits(
        &mut self,
        file_edits: Vec<FileEdit>,
        ctx: &mut ViewContext<Self>,
    ) {
        if self.file_edits == file_edits {
            return;
        }
        self.files = external_file_edits(&file_edits)
            .into_iter()
            .map(|edit| self.shown_file(edit, ctx))
            .collect();
        self.file_edits = file_edits;
        ctx.notify();
    }

    fn shown_file(&self, edit: ExternalFileEdit, ctx: &mut ViewContext<Self>) -> ShownFile {
        let is_new = edit.kind == ExternalEditKind::Created;
        let (mut added, mut removed) = (0, 0);
        let mut diffs = Vec::new();
        for (old_text, new_text) in &edit.changes {
            let (more_added, more_removed) = line_counts(old_text, new_text);
            added += more_added;
            removed += more_removed;
            let old_text = (!is_new).then_some(old_text.as_str());
            diffs.extend(diff_views(&edit.path, old_text, new_text, ctx));
        }
        for diff in &diffs {
            let editor = diff.as_ref(ctx).editor().clone();
            ctx.subscribe_to_view(&editor, |me, editor, event, ctx| match event {
                CodeEditorEvent::Focused => ctx.emit(ExternalEditViewEvent::EditorFocused),
                // Also sent when the selection is cleared from outside.
                CodeEditorEvent::SelectionChanged
                    if editor.as_ref(ctx).selected_text(ctx).is_some() =>
                {
                    me.clear_selections_except(Some(editor.id()), ctx);
                    ctx.emit(ExternalEditViewEvent::TextSelected);
                }
                CodeEditorEvent::CopiedEmptyText => {
                    ctx.emit(ExternalEditViewEvent::CopiedEmptyText);
                }
                _ => {}
            });
        }
        ShownFile {
            edit,
            diffs,
            added,
            removed,
            scroll: ClippedScrollStateHandle::default(),
            header_mouse: MouseStateHandle::default(),
            name_mouse: MouseStateHandle::default(),
        }
    }

    pub(crate) fn selected_text(&self, app: &AppContext) -> Option<String> {
        self.files
            .iter()
            .flat_map(|file| &file.diffs)
            .find_map(|diff| diff.as_ref(app).editor().as_ref(app).selected_text(app))
    }

    pub(crate) fn clear_all_selections(&mut self, ctx: &mut ViewContext<Self>) {
        self.clear_selections_except(None, ctx);
    }

    fn clear_selections_except(&mut self, kept: Option<EntityId>, ctx: &mut ViewContext<Self>) {
        for diff in self.files.iter().flat_map(|file| &file.diffs) {
            let editor = diff.as_ref(ctx).editor().clone();
            if kept == Some(editor.id()) {
                continue;
            }
            editor.update(ctx, |editor, ctx| editor.clear_selection(ctx));
        }
    }

    fn progress(&self, app: &AppContext) -> Progress {
        let status = self
            .action_model
            .as_ref(app)
            .get_action_status(&self.action_id);
        progress_of(status, self.is_restored)
    }

    /// A finished change is shown at once. One that did not take place stays closed, so that it
    /// is not taken for one that did.
    fn is_expanded(&self, file: &ShownFile, progress: &Progress) -> bool {
        !file.diffs.is_empty()
            && self
                .is_expanded
                .get(&file.edit.path)
                .copied()
                .unwrap_or(*progress == Progress::Done)
    }

    fn render_file(&self, index: usize, progress: &Progress, app: &AppContext) -> Box<dyn Element> {
        let file = &self.files[index];
        let is_expanded = self.is_expanded(file, progress);
        let mut column = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        column.add_child(self.render_header(index, is_expanded, progress, app));
        if is_expanded {
            column.add_child(self.render_changes(file, app));
        }
        column.finish()
    }

    fn render_header(
        &self,
        index: usize,
        is_expanded: bool,
        progress: &Progress,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let file = &self.files[index];
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let background = theme.surface_2();
        let mut left = Flex::row()
            .with_main_axis_alignment(MainAxisAlignment::Start)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(render_status(file.edit.kind, progress, app))
            .with_child(Shrinkable::new(1., self.render_name(index, progress, app)).finish());
        if *progress == Progress::Done {
            for (count, sign, color) in [
                (file.added, '+', add_color(appearance)),
                (file.removed, '-', remove_color(appearance)),
            ] {
                if count > 0 {
                    let count = Text::new_inline(
                        format!("{sign}{count}"),
                        appearance.ui_font_family(),
                        appearance.monospace_font_size() - 1.,
                    )
                    .with_color(color)
                    .with_selectable(false)
                    .finish();
                    left.add_child(Container::new(count).with_margin_left(8.).finish());
                }
            }
        }

        let mut row = Flex::row()
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(Shrinkable::new(1., Clipped::new(left.finish()).finish()).finish());
        if !file.diffs.is_empty() {
            let chevron = if is_expanded {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            row.add_child(
                ConstrainedBox::new(
                    chevron
                        .to_warpui_icon(internal_colors::text_sub(theme, background).into())
                        .finish(),
                )
                .with_width(icon_size(app))
                .with_height(icon_size(app))
                .finish(),
            );
        }
        let header = Container::new(row.finish())
            .with_horizontal_padding(INLINE_ACTION_HORIZONTAL_PADDING)
            .with_vertical_padding(INLINE_ACTION_HEADER_VERTICAL_PADDING)
            .with_background(background)
            .finish();
        let header = if file.diffs.is_empty() {
            header
        } else {
            Hoverable::new(file.header_mouse.clone(), |_| header)
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(ExternalEditViewAction::ToggleChanges(index));
                })
                .with_cursor(Cursor::PointingHand)
                .with_defer_events_to_children()
                .finish()
        };
        SavePosition::new(header, &header_position_id(&self.action_id, index)).finish()
    }

    /// The file's name, which opens the file where there is one.
    fn render_name(&self, index: usize, progress: &Progress, app: &AppContext) -> Box<dyn Element> {
        let file = &self.files[index];
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let name = match &file.edit.moved_from {
            Some(from) => format!("{} → {}", file_name(from), file_name(&file.edit.path)),
            None => file_name(&file.edit.path).to_owned(),
        };
        let tooltip = match &file.edit.moved_from {
            Some(from) => format!("{from} → {}", file.edit.path),
            None => file.edit.path.clone(),
        };
        let opens = opens_file(file.edit.kind, progress);
        let color = if opens {
            appearance.ui_builder().link_styles().base.font_color
        } else {
            None
        }
        .unwrap_or_else(|| internal_colors::text_sub(theme, theme.surface_2()));
        let name = Hoverable::new(file.name_mouse.clone(), |mouse| {
            let text = Text::new_inline(
                name,
                appearance.ui_font_family(),
                appearance.monospace_font_size(),
            )
            .with_color(color)
            .with_selectable(false)
            .finish();
            let mut underlined = Container::new(text);
            if opens && mouse.is_mouse_over_element() {
                underlined = underlined.with_border(Border::bottom(1.).with_border_color(color));
            }
            let mut stack = Stack::new().with_child(underlined.finish());
            if mouse.is_hovered() {
                stack.add_positioned_overlay_child(
                    appearance.ui_builder().tool_tip(tooltip).build().finish(),
                    OffsetPositioning::offset_from_parent(
                        vec2f(0., -4.),
                        ParentOffsetBounds::WindowByPosition,
                        ParentAnchor::TopLeft,
                        ChildAnchor::BottomLeft,
                    ),
                );
            }
            stack.finish()
        })
        .with_hover_in_delay(std::time::Duration::from_millis(300));
        let name = if opens {
            name.on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(ExternalEditViewAction::OpenFile(index));
            })
            .with_cursor(Cursor::PointingHand)
        } else {
            name
        };
        SavePosition::new(name.finish(), &name_position_id(&self.action_id, index)).finish()
    }

    fn render_changes(&self, file: &ShownFile, app: &AppContext) -> Box<dyn Element> {
        let theme = Appearance::as_ref(app).theme();
        let mut hunks = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        for (index, diff) in file.diffs.iter().enumerate() {
            let spacing = if index == 0 { 0. } else { HUNK_SPACING };
            hunks.add_child(
                Container::new(ChildView::new(diff).finish())
                    .with_margin_top(spacing)
                    .finish(),
            );
        }
        let scrollable = NewScrollable::vertical(
            SingleAxisConfig::Clipped {
                handle: file.scroll.clone(),
                child: Container::new(hunks.finish())
                    .with_horizontal_padding(INLINE_ACTION_HORIZONTAL_PADDING)
                    .with_vertical_padding(HUNK_SPACING)
                    .finish(),
            },
            theme.nonactive_ui_detail().into(),
            theme.active_ui_detail().into(),
            Fill::None,
        )
        .with_propagate_mousewheel_if_not_handled(true)
        .finish();
        ConstrainedBox::new(Clipped::new(scrollable).finish())
            .with_max_height(MAX_CHANGES_HEIGHT)
            .finish()
    }

    /// The row of an edit whose files the agent did not name.
    fn render_unnamed(&self, progress: &Progress, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let title = Text::new_inline(
            self.title.clone(),
            appearance.ui_font_family(),
            appearance.monospace_font_size(),
        )
        .with_color(internal_colors::text_sub(theme, theme.surface_2()))
        .with_selectable(false)
        .finish();
        let row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(render_status(ExternalEditKind::Edited, progress, app))
            .with_child(Shrinkable::new(1., title).finish());
        Container::new(row.finish())
            .with_horizontal_padding(INLINE_ACTION_HORIZONTAL_PADDING)
            .with_vertical_padding(INLINE_ACTION_HEADER_VERTICAL_PADDING)
            .with_background(theme.surface_2())
            .finish()
    }
}

/// The icon and the words that say what became of the edit.
fn render_status(
    kind: ExternalEditKind,
    progress: &Progress,
    app: &AppContext,
) -> Box<dyn Element> {
    let appearance = Appearance::as_ref(app);
    let theme = appearance.theme();
    let background = theme.surface_2();
    let (icon, color) = match progress {
        Progress::Done => (
            green_check_icon(appearance),
            internal_colors::text_main(theme, background),
        ),
        Progress::Failed(_) => (
            red_x_icon(appearance),
            internal_colors::text_main(theme, background),
        ),
        Progress::Running => (
            gray_stop_icon(appearance),
            internal_colors::text_sub(theme, background),
        ),
        Progress::Cancelled => (
            cancelled_icon(appearance),
            internal_colors::text_sub(theme, background),
        ),
    };
    let icon = ConstrainedBox::new(icon.finish())
        .with_width(icon_size(app))
        .with_height(icon_size(app))
        .finish();
    let text = Text::new_inline(
        status_text(kind, progress),
        appearance.ui_font_family(),
        appearance.monospace_font_size(),
    )
    .with_color(color)
    .with_selectable(false)
    .finish();
    Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_child(Container::new(icon).with_margin_right(ICON_MARGIN).finish())
        .with_child(Container::new(text).with_margin_right(8.).finish())
        .finish()
}

fn progress_of(status: Option<AIActionStatus>, is_restored: bool) -> Progress {
    let result = match status {
        Some(AIActionStatus::Finished(result)) => result,
        _ if is_restored => return Progress::Cancelled,
        _ => return Progress::Running,
    };
    match &result.result {
        AIAgentActionResultType::RequestFileEdits(RequestFileEditsResult::Success { .. }) => {
            Progress::Done
        }
        AIAgentActionResultType::RequestFileEdits(
            RequestFileEditsResult::DiffApplicationFailed { error },
        ) => Progress::Failed(error.trim().to_owned()),
        _ => Progress::Cancelled,
    }
}

fn status_text(kind: ExternalEditKind, progress: &Progress) -> String {
    use ExternalEditKind::{Created, Deleted, Edited, Moved};
    match (progress, kind) {
        (Progress::Done, Edited) => crate::t!("ai-external-edit-edited"),
        (Progress::Done, Created) => crate::t!("ai-external-edit-created"),
        (Progress::Done, Deleted) => crate::t!("ai-external-edit-deleted"),
        (Progress::Done, Moved) => crate::t!("ai-external-edit-moved"),
        (Progress::Running, Edited) => crate::t!("ai-external-edit-editing"),
        (Progress::Running, Created) => crate::t!("ai-external-edit-creating"),
        (Progress::Running, Deleted) => crate::t!("ai-external-edit-deleting"),
        (Progress::Running, Moved) => crate::t!("ai-external-edit-moving"),
        (Progress::Failed(_), Edited) => crate::t!("ai-external-edit-edit-failed"),
        (Progress::Failed(_), Created) => crate::t!("ai-external-edit-create-failed"),
        (Progress::Failed(_), Deleted) => crate::t!("ai-external-edit-delete-failed"),
        (Progress::Failed(_), Moved) => crate::t!("ai-external-edit-move-failed"),
        (Progress::Cancelled, Edited) => crate::t!("ai-external-edit-edit-cancelled"),
        (Progress::Cancelled, Created) => crate::t!("ai-external-edit-create-cancelled"),
        (Progress::Cancelled, Deleted) => crate::t!("ai-external-edit-delete-cancelled"),
        (Progress::Cancelled, Moved) => crate::t!("ai-external-edit-move-cancelled"),
    }
}

/// Whether there is a file to open at the path the row names.
fn opens_file(kind: ExternalEditKind, progress: &Progress) -> bool {
    let is_done = *progress == Progress::Done;
    match kind {
        ExternalEditKind::Edited => true,
        ExternalEditKind::Created | ExternalEditKind::Moved => is_done,
        ExternalEditKind::Deleted => false,
    }
}

fn file_name(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
}

/// Where the row of the file at `index` was last drawn.
fn header_position_id(action_id: &AIAgentActionId, index: usize) -> String {
    format!("external_edit_header_{action_id}_{index}")
}

fn name_position_id(action_id: &AIAgentActionId, index: usize) -> String {
    format!("external_edit_name_{action_id}_{index}")
}

#[cfg(feature = "integration_tests")]
impl ExternalEditView {
    /// What the row says of each file, its name, and whether its changes are shown.
    pub(crate) fn shown_rows(&self, app: &AppContext) -> Vec<(String, String, bool)> {
        let progress = self.progress(app);
        self.files
            .iter()
            .map(|file| {
                (
                    status_text(file.edit.kind, &progress),
                    file_name(&file.edit.path).to_owned(),
                    self.is_expanded(file, &progress),
                )
            })
            .collect()
    }

    pub(crate) fn name_position_id(&self, index: usize) -> String {
        name_position_id(&self.action_id, index)
    }

    pub(crate) fn header_position_id(&self, index: usize) -> String {
        header_position_id(&self.action_id, index)
    }
}

impl Entity for ExternalEditView {
    type Event = ExternalEditViewEvent;
}

impl View for ExternalEditView {
    fn ui_name() -> &'static str {
        "ExternalEditView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let progress = self.progress(app);
        let mut column = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        if self.files.is_empty() {
            column.add_child(self.render_unnamed(&progress, app));
        }
        for index in 0..self.files.len() {
            column.add_child(self.render_file(index, &progress, app));
        }
        if let Progress::Failed(error) = &progress
            && !error.is_empty()
        {
            let error = Text::new(
                error.clone(),
                appearance.ui_font_family(),
                appearance.monospace_font_size(),
            )
            .soft_wrap(true)
            .with_color(internal_colors::text_sub(theme, theme.background()))
            .with_selectable(true)
            .finish();
            column.add_child(
                Container::new(error)
                    .with_horizontal_padding(INLINE_ACTION_HORIZONTAL_PADDING)
                    .with_vertical_padding(INLINE_ACTION_HEADER_VERTICAL_PADDING)
                    .finish(),
            );
        }
        Container::new(column.finish())
            .with_margin_left(CONTENT_HORIZONTAL_PADDING)
            .with_margin_right(CONTENT_HORIZONTAL_PADDING)
            .with_margin_bottom(CONTENT_ITEM_VERTICAL_MARGIN)
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(8.)))
            .with_background_color(theme.background().into_solid())
            .with_border(Border::all(1.).with_border_fill(theme.surface_2()))
            .finish()
    }
}

impl TypedActionView for ExternalEditView {
    type Action = ExternalEditViewAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            ExternalEditViewAction::ToggleChanges(index) => {
                let Some(file) = self.files.get(*index) else {
                    return;
                };
                let is_expanded = self.is_expanded(file, &self.progress(ctx));
                self.is_expanded
                    .insert(file.edit.path.clone(), !is_expanded);
                ctx.emit(ExternalEditViewEvent::ChangesToggled);
                ctx.notify();
            }
            ExternalEditViewAction::OpenFile(index) => {
                if let Some(file) = self.files.get(*index) {
                    let path = host_native_absolute_path(&file.edit.path, &self.working_directory);
                    ctx.emit(ExternalEditViewEvent::OpenFile(PathBuf::from(path)));
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "external_edit_view_tests.rs"]
mod tests;
