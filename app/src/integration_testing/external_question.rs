// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What the card on which a third-party agent asks for a permission shows, and where, for the
//! tests that answer it with the keyboard and the mouse.

use warpui::geometry::rect::RectF;
use warpui::geometry::vector::Vector2F;
use warpui::{App, ViewHandle, WindowId};

use crate::ai::blocklist::inline_action::external_question_view::ExternalQuestionView;

/// The open question, as the user sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownQuestion {
    pub title: String,
    /// The names of the agent's choices, in the order they stand in.
    pub options: Vec<String>,
    /// Whether the keyboard goes to the card.
    pub is_focused: bool,
}

fn question_view(app: &App, window_id: WindowId) -> Option<ViewHandle<ExternalQuestionView>> {
    app.views_of_type::<ExternalQuestionView>(window_id)
        .and_then(|views| views.into_iter().next())
}

pub fn shown_question(app: &App, window_id: WindowId) -> Option<ShownQuestion> {
    let question = question_view(app, window_id)?;
    let is_focused = app.read(|ctx| ctx.check_view_or_child_focused(window_id, &question.id()));
    question.read(app, |view, _| {
        let request = view.request();
        Some(ShownQuestion {
            title: request.title.clone(),
            options: request
                .options
                .iter()
                .map(|option| option.name.clone())
                .collect(),
            is_focused,
        })
    })
}

/// The saved position of the open question's option at `index`, which a step can click.
pub fn option_position_id(app: &App, window_id: WindowId, index: usize) -> String {
    question_view(app, window_id)
        .expect("a question should be open")
        .read(app, |view, ctx| view.option_position_id(index, ctx))
}

/// Whether the whole of the option at `index` is in the visible part of the list.
pub fn is_option_in_view(app: &App, window_id: WindowId, index: usize) -> bool {
    /// Rounding of the positions to pixels.
    const TOLERANCE: f32 = 1.;
    let id = option_position_id(app, window_id, index);
    app.read(|ctx| ctx.element_position_by_id_at_last_frame(window_id, id))
        .zip(options_viewport(app, window_id))
        .is_some_and(|(option, viewport)| {
            option.min_y() >= viewport.min_y() - TOLERANCE
                && option.max_y() <= viewport.max_y() + TOLERANCE
        })
}

/// The middle of the visible part of the list, where a step turns the wheel.
pub fn options_center(app: &App, window_id: WindowId) -> Vector2F {
    options_viewport(app, window_id)
        .expect("the options should be drawn")
        .center()
}

/// The saved position of the open question's button that turns auto-approve on.
pub fn auto_approve_position_id(app: &App, window_id: WindowId) -> String {
    question_view(app, window_id)
        .expect("a question should be open")
        .read(app, |view, _| view.auto_approve_position_id())
}

fn options_viewport(app: &App, window_id: WindowId) -> Option<RectF> {
    let id = question_view(app, window_id)?.read(app, |view, _| view.options_list_position_id());
    app.read(|ctx| ctx.element_position_by_id_at_last_frame(window_id, id))
}
