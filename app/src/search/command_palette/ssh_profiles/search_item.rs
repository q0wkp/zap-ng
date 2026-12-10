// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG; showed an SSH profile.

use fuzzy_match::FuzzyMatchResult;
use ordered_float::OrderedFloat;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon as UiIcon;
use warp_core::ui::theme::Fill;
use warp_search_core::item::SearchItem;
use warp_search_core::result_renderer::ItemHighlightState;
use warpui::elements::{Align, ConstrainedBox, Flex, Highlight, ParentElement, Shrinkable, Text};
use warpui::fonts::{Properties, Weight};
use warpui::{AppContext, Element, SingletonEntity};
use zap_ng_ssh_manager::profiles::Profile;

use crate::search::action::search_item::styles;
use crate::search::command_palette::mixer::CommandPaletteItemAction;
use crate::search::command_palette::render_util;

#[derive(Debug)]
pub struct SshProfileSearchItem {
    pub profile: Profile,
    /// Where the profile connects to, drawn muted beside its name.
    pub description: String,
    pub match_result: FuzzyMatchResult,
}

impl SshProfileSearchItem {
    pub fn new(profile: Profile, description: String, match_result: FuzzyMatchResult) -> Self {
        Self {
            profile,
            description,
            match_result,
        }
    }

    fn render_label(
        &self,
        item_highlight_state: ItemHighlightState,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        // The name, with the characters matched in it marked, and the description muted
        // beside it. The match was made on the name, a space and the description, so the
        // indices below the name's length are the name's.
        let main_color = item_highlight_state.main_text_fill(appearance).into_solid();
        let sub_color = item_highlight_state.sub_text_fill(appearance).into_solid();
        let name_length = self.profile.name.chars().count();

        let name_part = Text::new_inline(
            self.profile.name.clone(),
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(main_color)
        .with_style(Properties::default().weight(Weight::Bold))
        .with_single_highlight(
            Highlight::new()
                .with_properties(Properties::default().weight(Weight::Bold))
                .with_foreground_color(main_color),
            self.match_result
                .matched_indices
                .iter()
                .copied()
                .filter(|i| *i < name_length)
                .collect(),
        )
        .finish();

        if self.description.is_empty() {
            return name_part;
        }

        let host_part = Text::new_inline(
            self.description.clone(),
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(sub_color)
        .finish();

        Flex::row()
            .with_spacing(8.0)
            .with_child(name_part)
            .with_child(host_part)
            .finish()
    }

    fn render(
        &self,
        item_highlight_state: ItemHighlightState,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let label = self.render_label(item_highlight_state, appearance);
        let mut row = Flex::row();
        row.add_child(Shrinkable::new(1., Align::new(label).left().finish()).finish());
        ConstrainedBox::new(row.finish())
            .with_height(styles::SEARCH_ITEM_HEIGHT)
            .finish()
    }
}

impl SearchItem for SshProfileSearchItem {
    type Action = CommandPaletteItemAction;

    fn render_icon(
        &self,
        highlight_state: ItemHighlightState,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let icon_color: Fill = appearance.theme().terminal_colors().normal.cyan.into();
        render_util::render_search_item_icon(
            appearance,
            UiIcon::Key,
            icon_color.into_solid(),
            highlight_state,
        )
    }

    fn render_item(
        &self,
        highlight_state: ItemHighlightState,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        self.render(highlight_state, appearance)
    }

    fn render_details(&self, _ctx: &AppContext) -> Option<Box<dyn Element>> {
        None
    }

    fn score(&self) -> OrderedFloat<f64> {
        OrderedFloat(self.match_result.score as f64)
    }

    fn accept_result(&self) -> CommandPaletteItemAction {
        CommandPaletteItemAction::OpenSshProfile {
            profile: Box::new(self.profile.clone()),
        }
    }

    fn execute_result(&self) -> CommandPaletteItemAction {
        self.accept_result()
    }

    fn accessibility_label(&self) -> String {
        crate::t!(
            "ssh-profiles-palette-accessibility-label",
            name = self.profile.name.as_str(),
            host = self.description.as_str()
        )
    }
}
