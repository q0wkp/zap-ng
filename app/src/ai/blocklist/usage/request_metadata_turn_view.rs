//! A docked panel showing locally received usage and timing metadata for one agent turn.

use pathfinder_color::ColorU;
use pathfinder_geometry::vector::vec2f;
use thousands::Separable;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::color::internal_colors;
use warpui::elements::{
    Border, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, DropShadow, Flex,
    Hoverable, MainAxisAlignment, MainAxisSize, MouseStateHandle, ParentElement, Radius, Text,
};
use warpui::platform::Cursor;
use warpui::{AppContext, Element, Entity, SingletonEntity, TypedActionView, View, ViewContext};

use super::render_context_window_usage_icon;
use crate::ai::agent::request_metadata::{
    RequestMetadataRecord, TurnPanelData, TurnSummary, summarize_turn,
};

/// A single label/value pair rendered as a row in the panel's shared label/value columns.
type LabelValueRow = (Box<dyn Element>, Box<dyn Element>);
/// The panel's two shared columns as parallel element lists: labels, then values.
type LabelValueColumns = (Vec<Box<dyn Element>>, Vec<Box<dyn Element>>);

/// Typed actions dispatched by widgets inside [`RequestMetadataTurnView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestMetadataTurnViewAction {
    /// The user clicked the header's close ("X") button.
    Close,
    /// The user clicked a model row's label to expand/collapse its token breakdown. Carries
    /// the row's index into [`RequestMetadataRecord::model_charges`].
    ToggleModelExpanded(usize),
}

/// Emitted so the owning view (the terminal view) can remove this panel from the blocklist
/// when the user clicks the close button.
#[derive(Clone, Debug)]
pub enum RequestMetadataTurnViewEvent {
    CloseRequested,
}

struct ModelRowState {
    mouse: MouseStateHandle,
    expanded: bool,
}

/// The docked "Turn" panel view. See module docs for scope/behavior.
pub struct RequestMetadataTurnView {
    /// The turn's data, aggregated once at construction into `summary`.
    summary: TurnSummary,
    close_button_mouse_state: MouseStateHandle,
    /// Per-model row UI state, indexed in lockstep with `summary.model_charges`.
    model_rows: Vec<ModelRowState>,
}

impl RequestMetadataTurnView {
    pub fn new(data: TurnPanelData, _ctx: &mut ViewContext<Self>) -> Self {
        Self::build(data)
    }

    #[cfg(test)]
    pub(crate) fn new_for_test(data: impl Into<TurnPanelData>) -> Self {
        Self::build(data.into())
    }

    fn build(data: TurnPanelData) -> Self {
        let mut summary = summarize_turn(data.records());
        // Usage-ranked display order: most tokens first, then model id for stability.
        summary.model_charges.sort_by(|a, b| {
            b.tokens()
                .cmp(&a.tokens())
                .then_with(|| a.model_id.cmp(&b.model_id))
        });
        let model_rows = summary
            .model_charges
            .iter()
            .map(|_| ModelRowState {
                mouse: MouseStateHandle::default(),
                expanded: false,
            })
            .collect();
        Self {
            summary,
            close_button_mouse_state: MouseStateHandle::default(),
            model_rows,
        }
    }

    #[cfg(test)]
    pub(crate) fn records(&self) -> &[RequestMetadataRecord] {
        &self.summary.records
    }

    fn render_header(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let background = theme.surface_2();
        let font_size = appearance.ui_font_size() + 2.;

        let title = Text::new(
            crate::t!("ai-usage-turn-title"),
            appearance.ui_font_family(),
            font_size,
        )
        .with_style(warpui::fonts::Properties {
            weight: warpui::fonts::Weight::Bold,
            ..Default::default()
        })
        .with_color(internal_colors::text_main(theme, background))
        .finish();

        let close_icon_size = font_size;
        let close_button = Hoverable::new(self.close_button_mouse_state.clone(), {
            let icon_color = internal_colors::text_sub(theme, background);
            move |state| {
                let mut container = Container::new(
                    ConstrainedBox::new(Icon::X.to_warpui_icon(icon_color.into()).finish())
                        .with_width(close_icon_size)
                        .with_height(close_icon_size)
                        .finish(),
                )
                .with_uniform_padding(2.);
                if state.is_hovered() {
                    container = container
                        .with_background(internal_colors::neutral_4(appearance.theme()))
                        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)));
                }
                container.finish()
            }
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(|ctx, _, _| {
            ctx.dispatch_typed_action(RequestMetadataTurnViewAction::Close);
        })
        .finish();

        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_child(title)
            .with_child(close_button)
            .finish()
    }

    /// A section's small-caps label. Purely decorative: sections are always expanded.
    fn render_section_header(label: &str, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let header_font_size = appearance.overline_font_size() + 3.;
        Text::new(
            label.to_string(),
            appearance.overline_font_family(),
            header_font_size,
        )
        .with_color(internal_colors::text_disabled(theme, theme.surface_2()))
        .soft_wrap(false)
        .finish()
    }

    fn model_row(&self, index: usize, appearance: &Appearance) -> Vec<LabelValueRow> {
        let charge = &self.summary.model_charges[index];
        let font_size = appearance.ui_font_size() + 1.;
        let theme = appearance.theme();
        let text_color = internal_colors::text_main(theme, theme.surface_2());
        let row_state = &self.model_rows[index];
        let expanded = row_state.expanded;

        let value = Text::new(
            format_tokens(charge.tokens()),
            appearance.ui_font_family(),
            font_size,
        )
        .with_color(text_color)
        .finish();

        let font_family = appearance.ui_font_family();
        let model_id = charge.model_id.clone();
        let chevron_icon = if expanded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let label = Hoverable::new(row_state.mouse.clone(), move |_state| {
            let text_element = Text::new(model_id.clone(), font_family, font_size)
                .with_style(warpui::fonts::Properties {
                    weight: warpui::fonts::Weight::Medium,
                    ..Default::default()
                })
                .with_color(text_color)
                .finish();
            let icon_element =
                ConstrainedBox::new(chevron_icon.to_warpui_icon(text_color.into()).finish())
                    .with_width(font_size)
                    .with_height(font_size)
                    .finish();
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_main_axis_size(MainAxisSize::Min)
                .with_spacing(4.)
                .with_child(icon_element)
                .with_child(text_element)
                .finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(RequestMetadataTurnViewAction::ToggleModelExpanded(index));
        })
        .finish();

        let mut rows = vec![(label, value)];
        if expanded {
            let breakdown_font_size = appearance.ui_font_size() - 1.;
            let mut push = |label: &str, tokens: u32| {
                rows.push((
                    render_indented_label_text(label, breakdown_font_size, appearance),
                    render_value_text(
                        format_tokens(u64::from(tokens)),
                        breakdown_font_size,
                        appearance,
                    ),
                ));
            };
            push(&crate::t!("ai-usage-turn-input"), charge.input_tokens);
            push(&crate::t!("ai-usage-turn-output"), charge.output_tokens);
            if charge.cache_read_tokens > 0 {
                push(
                    &crate::t!("ai-usage-turn-cache-read"),
                    charge.cache_read_tokens,
                );
            }
            if charge.cache_write_tokens > 0 {
                push(
                    &crate::t!("ai-usage-turn-cache-write"),
                    charge.cache_write_tokens,
                );
            }
            if charge.web_search_count > 0 {
                rows.push((
                    render_indented_label_text(
                        &crate::t!("ai-usage-turn-web-search"),
                        breakdown_font_size,
                        appearance,
                    ),
                    render_value_text(
                        format_web_searches(charge.web_search_count),
                        breakdown_font_size,
                        appearance,
                    ),
                ));
            }
        }
        rows
    }

    fn model_usage_rows(&self, appearance: &Appearance) -> Vec<LabelValueRow> {
        (0..self.summary.model_charges.len())
            .flat_map(|index| self.model_row(index, appearance))
            .collect()
    }

    fn inference_usage_header_row(&self, appearance: &Appearance) -> LabelValueRow {
        let header_font_size = appearance.overline_font_size() + 3.;
        let theme = appearance.theme();
        let value = Text::new(
            format_tokens(self.summary.total_tokens()),
            appearance.ui_font_family(),
            header_font_size,
        )
        .with_style(warpui::fonts::Properties {
            weight: warpui::fonts::Weight::Bold,
            ..Default::default()
        })
        .with_color(internal_colors::text_main(theme, theme.surface_2()))
        .finish();
        (
            Self::render_section_header(
                &crate::t!("ai-usage-turn-inference-usage-header"),
                appearance,
            ),
            value,
        )
    }

    fn context_window_usage_row(&self, appearance: &Appearance) -> Option<LabelValueRow> {
        let usage = self.summary.context_window_usage?;
        let font_size = appearance.ui_font_size() + 2.;
        let theme = appearance.theme();
        let text_color = internal_colors::text_main(theme, theme.surface_2());

        let label = Text::new(
            crate::t!("ai-usage-turn-context-window-usage"),
            appearance.ui_font_family(),
            font_size,
        )
        .with_color(text_color)
        .finish();
        let fraction = usage.clamp(0., 1.);
        let percent = (fraction * 100.).round();
        let value = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_main_axis_size(MainAxisSize::Min)
            .with_spacing(4.)
            .with_child(
                ConstrainedBox::new(render_context_window_usage_icon(fraction, theme, None))
                    .with_width(font_size)
                    .with_height(font_size)
                    .finish(),
            )
            .with_child(
                Text::new(
                    format!("{percent}%"),
                    appearance.ui_font_family(),
                    font_size,
                )
                .with_color(text_color)
                .finish(),
            )
            .finish();
        Some((label, value))
    }

    fn tool_call_summary_rows(&self, appearance: &Appearance) -> Option<Vec<LabelValueRow>> {
        let tool_calls = self.summary.tool_calls?;
        let font_size = appearance.ui_font_size() + 2.;
        let theme = appearance.theme();

        let diffs_value = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_main_axis_size(MainAxisSize::Min)
            .with_spacing(8.)
            .with_child(
                Text::new(
                    format!("+{}", self.summary.lines_added.unwrap_or(0)),
                    appearance.ui_font_family(),
                    font_size,
                )
                .with_color(theme.ansi_fg_green())
                .finish(),
            )
            .with_child(
                Text::new(
                    format!("-{}", self.summary.lines_removed.unwrap_or(0)),
                    appearance.ui_font_family(),
                    font_size,
                )
                .with_color(theme.ansi_fg_red())
                .finish(),
            )
            .finish();

        Some(vec![
            (
                render_label_text(&crate::t!("ai-usage-tool-calls"), appearance),
                render_value_text(tool_calls.to_string(), font_size, appearance),
            ),
            (
                render_label_text(&crate::t!("ai-usage-files-changed"), appearance),
                render_value_text(
                    self.summary.files_changed.unwrap_or(0).to_string(),
                    font_size,
                    appearance,
                ),
            ),
            (
                render_label_text(&crate::t!("ai-usage-diffs-applied"), appearance),
                diffs_value,
            ),
            (
                render_label_text(&crate::t!("ai-usage-commands-executed"), appearance),
                render_value_text(
                    self.summary.commands_executed.unwrap_or(0).to_string(),
                    font_size,
                    appearance,
                ),
            ),
        ])
    }

    fn response_time_rows(&self, appearance: &Appearance) -> Option<Vec<LabelValueRow>> {
        let font_size = appearance.ui_font_size() + 2.;
        let mut rows = Vec::new();
        if let Some(ttft) = self.summary.time_to_first_token_ms() {
            rows.push((
                render_label_text(&crate::t!("ai-usage-time-to-first-token"), appearance),
                render_value_text(format_seconds(ttft), font_size, appearance),
            ));
        }
        // The agent's own processing time: the sum of the turn's per-request processing
        // windows, excluding the tool-execution gaps between them. Unknown unless every
        // record carries its timing.
        let per_request_total_ms: Option<i64> = self
            .summary
            .records
            .iter()
            .map(|record| record.request_duration_ms())
            .sum();
        if let Some(total) = per_request_total_ms {
            rows.push((
                render_label_text(&crate::t!("ai-usage-total-agent-response-time"), appearance),
                render_value_text(format_seconds(total), font_size, appearance),
            ));
        }
        // Earliest request start to latest request end, including tool execution between
        // requests.
        if let Some(wall_ms) = self.summary.request_duration_ms() {
            rows.push((
                render_label_text(
                    &crate::t!("ai-usage-total-time-including-tool-calls"),
                    appearance,
                ),
                render_value_text(format_seconds(wall_ms), font_size, appearance),
            ));
        }
        (!rows.is_empty()).then_some(rows)
    }

    fn build_label_value_columns(&self, appearance: &Appearance) -> LabelValueColumns {
        const ROW_MARGIN_BOTTOM: f32 = 6.;
        const SECTION_END_EXTRA_MARGIN: f32 = 8.;

        let mut labels: Vec<Box<dyn Element>> = Vec::new();
        let mut values: Vec<Box<dyn Element>> = Vec::new();
        let mut push_row =
            |label: Box<dyn Element>, value: Box<dyn Element>, margin_bottom: f32| {
                labels.push(
                    Container::new(label)
                        .with_margin_bottom(margin_bottom)
                        .finish(),
                );
                values.push(
                    Container::new(value)
                        .with_margin_bottom(margin_bottom)
                        .finish(),
                );
            };
        let push_section_rows =
            |rows: Vec<LabelValueRow>,
             push_row: &mut dyn FnMut(Box<dyn Element>, Box<dyn Element>, f32)| {
                let last_index = rows.len().checked_sub(1);
                for (i, (label, value)) in rows.into_iter().enumerate() {
                    let margin_bottom = if Some(i) == last_index {
                        ROW_MARGIN_BOTTOM + SECTION_END_EXTRA_MARGIN
                    } else {
                        ROW_MARGIN_BOTTOM
                    };
                    push_row(label, value, margin_bottom);
                }
            };

        {
            let (inference_label, inference_value) = self.inference_usage_header_row(appearance);
            push_row(inference_label, inference_value, 8.);
            push_section_rows(self.model_usage_rows(appearance), &mut push_row);
        }

        if let Some((label, value)) = self.context_window_usage_row(appearance) {
            push_row(label, value, ROW_MARGIN_BOTTOM + SECTION_END_EXTRA_MARGIN);
        }

        if let Some(rows) = self.tool_call_summary_rows(appearance) {
            push_row(
                Self::render_section_header(
                    &crate::t!("ai-usage-tool-call-summary-header"),
                    appearance,
                ),
                Self::render_section_header("", appearance),
                8.,
            );
            push_section_rows(rows, &mut push_row);
        }

        if let Some(rows) = self.response_time_rows(appearance) {
            push_row(
                Self::render_section_header(
                    &crate::t!("ai-usage-turn-response-time-header"),
                    appearance,
                ),
                Self::render_section_header("", appearance),
                8.,
            );
            push_section_rows(rows, &mut push_row);
        }

        (labels, values)
    }
}

impl View for RequestMetadataTurnView {
    fn ui_name() -> &'static str {
        "RequestMetadataTurnView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();

        let (labels, values) = self.build_label_value_columns(appearance);

        let content = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(
                Container::new(self.render_header(appearance))
                    .with_margin_bottom(12.)
                    .finish(),
            )
            .with_child(
                Flex::row()
                    .with_spacing(16.)
                    .with_child(Flex::column().with_children(labels).finish())
                    .with_child(Flex::column().with_children(values).finish())
                    .finish(),
            );

        Container::new(content.finish())
            .with_uniform_padding(12.)
            .with_background(theme.surface_2())
            .with_border(Border::all(1.0).with_border_fill(theme.outline()))
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
            .with_uniform_margin(16.)
            .with_drop_shadow(
                DropShadow::new_with_standard_offset_and_spread(ColorU::new(0, 0, 0, 32))
                    .with_offset(vec2f(0., 2.)),
            )
            .finish()
    }
}

impl Entity for RequestMetadataTurnView {
    type Event = RequestMetadataTurnViewEvent;
}

impl TypedActionView for RequestMetadataTurnView {
    type Action = RequestMetadataTurnViewAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            RequestMetadataTurnViewAction::Close => {
                ctx.emit(RequestMetadataTurnViewEvent::CloseRequested);
            }
            RequestMetadataTurnViewAction::ToggleModelExpanded(index) => {
                if let Some(row) = self.model_rows.get_mut(*index) {
                    row.expanded = !row.expanded;
                }
                ctx.notify();
            }
        }
    }
}

pub(crate) fn turn_panel_tooltip_text_for_data(data: &TurnPanelData) -> String {
    turn_panel_tooltip_text(data.records())
}

/// The trigger icon's hover tooltip: the turn's token total, or just "Turn" when no record
/// reports one.
pub(crate) fn turn_panel_tooltip_text(records: &[RequestMetadataRecord]) -> String {
    let total_tokens: u64 = records.iter().map(|record| record.total_tokens()).sum();
    if total_tokens == 0 {
        crate::t!("ai-usage-turn-title")
    } else {
        crate::t!(
            "ai-usage-turn-tooltip",
            tokens = format_tokens(total_tokens)
        )
    }
}
fn render_label_text(text: &str, appearance: &Appearance) -> Box<dyn Element> {
    render_label_text_sized(text, appearance.ui_font_size() + 2., appearance)
}

fn render_label_text_sized(
    text: &str,
    font_size: f32,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    Text::new(text.to_string(), appearance.ui_font_family(), font_size)
        .with_color(internal_colors::text_sub(theme, theme.surface_2()))
        .finish()
}

fn render_indented_label_text(
    text: &str,
    font_size: f32,
    appearance: &Appearance,
) -> Box<dyn Element> {
    Container::new(render_label_text_sized(text, font_size, appearance))
        .with_margin_left(16.)
        .finish()
}

fn render_value_text(text: String, font_size: f32, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    Text::new(text, appearance.ui_font_family(), font_size)
        .with_color(internal_colors::text_main(theme, theme.surface_2()))
        .finish()
}

pub(crate) fn format_tokens(tokens: u64) -> String {
    crate::t!(
        "ai-usage-turn-token-count",
        count = (tokens as i64),
        tokens = tokens.separate_with_commas()
    )
}

pub(crate) fn format_web_searches(count: u32) -> String {
    crate::t!("ai-usage-turn-search-count", count = i64::from(count))
}

fn format_seconds(ms: i64) -> String {
    crate::t!(
        "ai-usage-seconds",
        seconds = format!("{:.1}", ms as f64 / 1000.0)
    )
}

#[cfg(test)]
#[path = "request_metadata_turn_view_tests.rs"]
mod tests;
