// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use zap_ng_core::context_flag::ContextFlag;
use zap_ng_core::features::FeatureFlag;
use zap_ng_ui::ViewContext;

use super::{
    ContentItem, ContentSectionData, FeatureItem, FeatureSection, FeatureSectionData,
    ResourceCenterMainView, Section, Tip, TipAction, TipHint,
};

pub fn sections(ctx: &mut ViewContext<ResourceCenterMainView>) -> Vec<Section> {
    let mut sections = vec![Section::Changelog()];

    if FeatureFlag::AvatarInTabBar.is_enabled() {
        return sections;
    }

    let get_started = FeatureSectionData {
        section_name: FeatureSection::GettingStarted,
        items: vec![
            FeatureItem::new(
                crate::t!("resource-center-create-first-block-title"),
                crate::t!("resource-center-create-first-block-description"),
                Tip::Hint(TipHint::CreateBlock),
                ctx,
            ),
            FeatureItem::new(
                crate::t!("resource-center-navigate-blocks-title"),
                crate::t!("resource-center-navigate-blocks-description"),
                Tip::Hint(TipHint::BlockSelect),
                ctx,
            ),
            FeatureItem::new(
                crate::t!("resource-center-block-action-title"),
                crate::t!("resource-center-block-action-description"),
                Tip::Hint(TipHint::BlockAction),
                ctx,
            ),
            FeatureItem::new(
                crate::t!("resource-center-command-palette-title"),
                crate::t!("resource-center-command-palette-description"),
                Tip::Action(TipAction::CommandPalette),
                ctx,
            ),
            FeatureItem::new(
                crate::t!("resource-center-set-theme-title"),
                crate::t!("resource-center-set-theme-description"),
                Tip::Action(TipAction::ThemePicker),
                ctx,
            ),
        ],
    };
    sections.push(Section::Feature(get_started));

    let maximize_zap_ng = FeatureSectionData {
        section_name: FeatureSection::MaximizeZapNG,
        items: maximize_zap_ng_items(ctx),
    };
    sections.push(Section::Feature(maximize_zap_ng));

    let advanced_setup = ContentSectionData {
        section_name: FeatureSection::AdvancedSetup,
        items: vec![
            ContentItem {
                title: crate::t!("resource-center-custom-prompt-title"),
                description: crate::t!("resource-center-custom-prompt-description"),
                url: "",
                button_label: crate::t!("resource-center-view-documentation"),
            },
            ContentItem {
                title: crate::t!("resource-center-integrate-ide-title"),
                description: crate::t!("resource-center-integrate-ide-description"),
                url: "",
                button_label: crate::t!("resource-center-view-documentation"),
            },
            ContentItem {
                title: crate::t!("resource-center-how-warp-uses-warp-title"),
                description: crate::t!("resource-center-how-warp-uses-warp-description"),
                url: "https://www.warp.dev/blog/how-warp-uses-warp",
                button_label: crate::t!("resource-center-read-article"),
            },
        ],
    };
    sections.push(Section::Content(advanced_setup));

    sections
}

fn maximize_zap_ng_items(ctx: &mut ViewContext<ResourceCenterMainView>) -> Vec<FeatureItem> {
    let mut maximize_zap_ng_items = vec![];

    maximize_zap_ng_items.push(FeatureItem::new(
        crate::t!("resource-center-command-search-title"),
        crate::t!("resource-center-command-search-description"),
        Tip::Action(TipAction::CommandSearch),
        ctx,
    ));

    maximize_zap_ng_items.push(FeatureItem::new(
        crate::t!("resource-center-ai-command-search-title"),
        crate::t!("resource-center-ai-command-search-description"),
        Tip::Action(TipAction::AiCommandSearch),
        ctx,
    ));

    if ContextFlag::CreateNewSession.is_enabled() {
        maximize_zap_ng_items.push(FeatureItem::new(
            crate::t!("resource-center-split-panes-title"),
            crate::t!("resource-center-split-panes-description"),
            Tip::Action(TipAction::SplitPane),
            ctx,
        ));
    }

    if ContextFlag::LaunchConfigurations.is_enabled() {
        maximize_zap_ng_items.push(FeatureItem::new(
            crate::t!("resource-center-launch-configuration-title"),
            crate::t!("resource-center-launch-configuration-description"),
            Tip::Action(TipAction::SaveNewLaunchConfig),
            ctx,
        ));
    }

    maximize_zap_ng_items
}
