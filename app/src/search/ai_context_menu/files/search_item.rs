// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use std::fmt::Debug;
use std::path::PathBuf;

use fuzzy_match::FuzzyMatchResult;
use ordered_float::OrderedFloat;
use warp_core::ui::appearance::Appearance;
use warp_search_core::item::SearchItem;
use warp_search_core::result_renderer::ItemHighlightState;
use warpui::elements::{ConstrainedBox, Container, Icon};
use warpui::{AppContext, Element};

use crate::search::ai_context_menu::mixer::AIContextMenuSearchableAction;
use crate::search::ai_context_menu::styles;
use crate::search::files::icon::icon_from_file_path;
use crate::ui_components::render_file_search_row::{FileSearchRowOptions, render_file_search_row};

#[derive(Debug)]
pub struct FileSearchItem {
    pub path: PathBuf,
    pub match_result: FuzzyMatchResult,
    pub is_directory: bool,
}

impl SearchItem for FileSearchItem {
    type Action = AIContextMenuSearchableAction;

    fn render_icon(
        &self,
        highlight_state: ItemHighlightState,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        Container::new(
            ConstrainedBox::new(if self.is_directory {
                Icon::new(
                    "bundled/svg/completion-folder.svg",
                    highlight_state.icon_fill(appearance).into_solid(),
                )
                .finish()
            } else {
                icon_from_file_path(&self.path.to_string_lossy(), appearance, highlight_state)
            })
            .with_width(styles::ICON_SIZE)
            .with_height(styles::ICON_SIZE)
            .finish(),
        )
        .with_margin_right(styles::MARGIN_RIGHT)
        .finish()
    }

    fn render_item(
        &self,
        highlight_state: ItemHighlightState,
        app: &AppContext,
    ) -> Box<dyn Element> {
        render_file_search_row(
            &self.path,
            FileSearchRowOptions {
                match_result: Some(&self.match_result),
                highlight_state,
                ..Default::default()
            },
            app,
        )
    }

    fn score(&self) -> OrderedFloat<f64> {
        OrderedFloat(self.match_result.score as f64)
    }

    fn accept_result(&self) -> Self::Action {
        AIContextMenuSearchableAction::InsertFilePath {
            file_path: self.path.to_string_lossy().to_string(),
        }
    }

    fn execute_result(&self) -> Self::Action {
        self.accept_result()
    }

    fn accessibility_label(&self) -> String {
        let path = self.path.display().to_string();
        if self.is_directory {
            crate::t!(
                "ai-context-files-directory-accessibility-label",
                path = path
            )
        } else {
            crate::t!("ai-context-files-file-accessibility-label", path = path)
        }
    }
}
