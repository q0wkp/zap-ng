// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use std::sync::Arc;

use fuzzy_match::FuzzyMatchResult;
use ordered_float::OrderedFloat;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_search_core::result_renderer::ItemHighlightState;
use warpui::{AppContext, Element, SingletonEntity};

use super::new_session_option::NewSessionOption;
use crate::search::command_palette::mixer::CommandPaletteItemAction;
use crate::search::command_palette::render_util::render_search_item_icon;

#[derive(Debug)]
pub struct SearchItem {
    match_result: FuzzyMatchResult,
    option: Arc<NewSessionOption>,
}

impl SearchItem {
    pub fn new(option: Arc<NewSessionOption>, match_result: FuzzyMatchResult) -> Self {
        Self {
            match_result,
            option,
        }
    }
}

impl warp_search_core::item::SearchItem for SearchItem {
    type Action = CommandPaletteItemAction;

    fn is_multiline(&self) -> bool {
        true
    }

    fn render_icon(
        &self,
        highlight_state: ItemHighlightState,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        render_search_item_icon(
            appearance,
            Icon::Terminal,
            appearance.theme().foreground().into_solid(),
            highlight_state,
        )
    }

    fn render_item(
        &self,
        highlight_state: ItemHighlightState,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        self.option.render(
            appearance,
            highlight_state,
            self.match_result.matched_indices.clone(),
        )
    }

    fn score(&self) -> OrderedFloat<f64> {
        OrderedFloat::from(self.match_result.score as f64)
    }

    fn accept_result(&self) -> Self::Action {
        CommandPaletteItemAction::NewSession {
            source: self.option.clone(),
        }
    }

    fn execute_result(&self) -> Self::Action {
        self.accept_result()
    }

    fn accessibility_label(&self) -> String {
        crate::t!(
            "search-a11y-item-selected",
            name = self.option.description().to_string()
        )
    }

    fn accessibility_help_message(&self) -> Option<String> {
        Some(crate::t!("search-a11y-press-enter-to-launch-session"))
    }
}
