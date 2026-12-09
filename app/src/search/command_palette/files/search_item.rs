// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use std::fmt::Debug;
use std::path::PathBuf;

use fuzzy_match::FuzzyMatchResult;
use ordered_float::OrderedFloat;
use warp_core::ui::appearance::Appearance;
use warp_search_core::item::{IconLocation, SearchItem};
use warp_search_core::result_renderer::ItemHighlightState;
use warp_util::path::LineAndColumnArg;
use warpui::elements::{Align, ConstrainedBox, Container, Flex, Icon, ParentElement, Text};
use warpui::fonts::{Properties, Weight};
use warpui::{AppContext, Element, SingletonEntity};

use crate::search::command_palette::mixer::CommandPaletteItemAction;
use crate::search::command_palette::styles;
use crate::search::files::icon::icon_from_file_path;
use crate::ui_components::render_file_search_row::{FileSearchRowOptions, render_file_search_row};

#[derive(Debug)]
pub struct FileSearchItem {
    pub path: PathBuf,
    pub project_directory: String,
    pub match_result: FuzzyMatchResult,
    pub line_and_column_arg: Option<LineAndColumnArg>,
    pub is_directory: bool,
}

impl SearchItem for FileSearchItem {
    type Action = CommandPaletteItemAction;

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
            .with_width(styles::SEARCH_ITEM_TEXT_PADDING * 4.0)
            .with_height(styles::SEARCH_ITEM_TEXT_PADDING * 4.0)
            .finish(),
        )
        .with_margin_right(styles::SEARCH_ITEM_TEXT_PADDING)
        .finish()
    }

    fn icon_location(&self, _appearance: &Appearance) -> IconLocation {
        IconLocation::Centered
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
                max_combined_length: None,
                ..Default::default()
            },
            app,
        )
    }

    fn score(&self) -> OrderedFloat<f64> {
        OrderedFloat(self.match_result.score as f64)
    }

    fn accept_result(&self) -> Self::Action {
        if self.is_directory {
            CommandPaletteItemAction::OpenDirectory {
                path: self.path.to_string_lossy().to_string(),
                project_directory: self.project_directory.clone(),
            }
        } else {
            CommandPaletteItemAction::OpenFile {
                path: self.path.to_string_lossy().to_string(),
                project_directory: self.project_directory.clone(),
                line_and_column_arg: self.line_and_column_arg,
            }
        }
    }

    fn execute_result(&self) -> Self::Action {
        self.accept_result()
    }

    fn accessibility_label(&self) -> String {
        if self.is_directory {
            crate::t!(
                "search-a11y-directory",
                name = self.path.display().to_string()
            )
        } else {
            crate::t!("search-a11y-file", name = self.path.display().to_string())
        }
    }

    fn accessibility_help_message(&self) -> Option<String> {
        Some(if self.is_directory {
            crate::t!("search-a11y-press-enter-to-open-directory")
        } else {
            crate::t!("search-a11y-press-enter-to-open-file")
        })
    }

    fn render_details(&self, _ctx: &AppContext) -> Option<Box<dyn Element>> {
        None
    }
}

/// A search item for creating a new file with the specified name
#[derive(Debug)]
pub struct CreateFileSearchItem {
    pub file_name: String,
    pub current_directory: String,
}

impl SearchItem for CreateFileSearchItem {
    type Action = CommandPaletteItemAction;

    fn render_icon(
        &self,
        highlight_state: ItemHighlightState,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        Container::new(
            ConstrainedBox::new(
                Icon::new(
                    "bundled/svg/plus-circle.svg",
                    highlight_state.icon_fill(appearance).into_solid(),
                )
                .finish(),
            )
            .with_width(styles::SEARCH_ITEM_TEXT_PADDING * 4.0)
            .with_height(styles::SEARCH_ITEM_TEXT_PADDING * 4.0)
            .finish(),
        )
        .with_margin_right(styles::SEARCH_ITEM_TEXT_PADDING)
        .finish()
    }

    fn icon_location(&self, _appearance: &Appearance) -> IconLocation {
        IconLocation::Centered
    }

    fn render_item(
        &self,
        highlight_state: ItemHighlightState,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);

        let text_color = highlight_state.sub_text_fill(appearance).into_solid();

        let label = Text::new_inline(
            crate::t!(
                "search-files-create-file-named",
                name = self.file_name.clone()
            ),
            appearance.ui_font_family(),
            appearance.monospace_font_size(),
        )
        .with_color(text_color)
        .with_style(Properties::default().weight(Weight::Normal))
        .finish();

        ConstrainedBox::new(
            Align::new(Flex::row().with_child(label).finish())
                .left()
                .finish(),
        )
        .with_height(40.0)
        .finish()
    }

    fn score(&self) -> OrderedFloat<f64> {
        // Give it a very low score so it appears at the bottom
        OrderedFloat(-100000.0)
    }

    fn accept_result(&self) -> Self::Action {
        CommandPaletteItemAction::CreateFile {
            file_name: self.file_name.clone(),
            current_directory: self.current_directory.clone(),
        }
    }

    fn execute_result(&self) -> Self::Action {
        self.accept_result()
    }

    fn accessibility_label(&self) -> String {
        crate::t!("search-a11y-create-file", name = self.file_name.clone())
    }

    fn accessibility_help_message(&self) -> Option<String> {
        Some(crate::t!(
            "search-a11y-press-enter-to-create-file",
            name = self.file_name.clone()
        ))
    }

    fn render_details(&self, _ctx: &AppContext) -> Option<Box<dyn Element>> {
        None
    }
}
