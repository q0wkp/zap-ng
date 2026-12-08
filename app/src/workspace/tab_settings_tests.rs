// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: added tests of the accidental tab close check; renamed the Warp and Zap names to ZapNG.

use settings::Setting;
use warpui::{App, SingletonEntity};

use super::*;
use crate::test_util::settings::initialize_settings_for_tests;
use crate::workspace::header_toolbar_item::HeaderToolbarItemKind;

#[test]
fn use_latest_user_prompt_as_conversation_title_in_tab_names_defaults_to_false() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        TabSettings::handle(&app).read(&app, |settings, _ctx| {
            assert!(!*settings.use_latest_user_prompt_as_conversation_title_in_tab_names);
        });
    });
}

#[test]
fn use_latest_user_prompt_as_conversation_title_in_tab_names_uses_vertical_tabs_path() {
    assert_eq!(
        UseLatestUserPromptAsConversationTitleInTabNames::toml_path(),
        Some("appearance.vertical_tabs.use_latest_prompt_as_title")
    );
    assert_eq!(
        UseLatestUserPromptAsConversationTitleInTabNames::hierarchy(),
        Some("appearance.vertical_tabs")
    );
    assert_eq!(
        UseLatestUserPromptAsConversationTitleInTabNames::toml_key(),
        "use_latest_prompt_as_title"
    );
}

#[test]
fn show_vertical_tab_panel_in_restored_windows_defaults_to_false() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        TabSettings::handle(&app).read(&app, |settings, _ctx| {
            assert!(!*settings.show_vertical_tab_panel_in_restored_windows);
        });
    });
}

#[test]
fn show_vertical_tab_panel_in_restored_windows_uses_vertical_tabs_path() {
    assert_eq!(
        ShowVerticalTabPanelInRestoredWindows::toml_path(),
        Some("appearance.vertical_tabs.show_panel_in_restored_windows")
    );
    assert_eq!(
        ShowVerticalTabPanelInRestoredWindows::hierarchy(),
        Some("appearance.vertical_tabs")
    );
    assert_eq!(
        ShowVerticalTabPanelInRestoredWindows::toml_key(),
        "show_panel_in_restored_windows"
    );
}

#[test]
fn header_toolbar_chip_selection_default_contains_code_review() {
    let config = HeaderToolbarChipSelection::Default;
    assert!(config.contains_item(&HeaderToolbarItemKind::CodeReview));
}

#[test]
fn header_toolbar_chip_selection_custom_without_code_review_reports_absent() {
    let config = HeaderToolbarChipSelection::Custom {
        left: vec![
            HeaderToolbarItemKind::TabsPanel,
            HeaderToolbarItemKind::ToolsPanel,
        ],
        right: vec![HeaderToolbarItemKind::NotificationsMailbox],
    };
    assert!(!config.contains_item(&HeaderToolbarItemKind::CodeReview));
    assert!(config.contains_item(&HeaderToolbarItemKind::TabsPanel));
    assert!(config.contains_item(&HeaderToolbarItemKind::ToolsPanel));
    assert!(config.contains_item(&HeaderToolbarItemKind::NotificationsMailbox));
    assert!(!config.contains_item(&HeaderToolbarItemKind::AgentManagement));
}

#[test]
fn header_toolbar_chip_selection_custom_with_code_review_on_left_reports_present() {
    let config = HeaderToolbarChipSelection::Custom {
        left: vec![HeaderToolbarItemKind::CodeReview],
        right: vec![],
    };
    assert!(config.contains_item(&HeaderToolbarItemKind::CodeReview));
}

#[test]
fn header_toolbar_chip_selection_custom_empty_reports_all_absent() {
    let config = HeaderToolbarChipSelection::Custom {
        left: vec![],
        right: vec![],
    };
    for item in HeaderToolbarItemKind::all_items() {
        assert!(!config.contains_item(&item));
    }
}

#[test]
fn a_close_click_soon_after_reaching_the_button_looks_accidental() {
    use std::time::Duration;
    let threshold = Duration::from_millis(250);
    assert!(tab_close_click_looks_accidental(None, threshold));
    assert!(tab_close_click_looks_accidental(
        Some(Duration::from_millis(80)),
        threshold
    ));
    assert!(!tab_close_click_looks_accidental(
        Some(Duration::from_millis(250)),
        threshold
    ));
    assert!(!tab_close_click_looks_accidental(
        Some(Duration::from_secs(2)),
        threshold
    ));
}

#[test]
fn quick_tab_close_is_confirmed_by_default() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        TabSettings::handle(&app).read(&app, |settings, _ctx| {
            assert!(*settings.confirm_quick_tab_close);
            assert_eq!(*settings.quick_tab_close_threshold_ms, 250);
        });
    });
}

#[test]
fn the_dwell_is_timed_from_the_tab_when_the_button_first_saw_the_click() {
    use std::time::Duration;

    use instant::Instant;
    let now = Instant::now() + Duration::from_secs(10);
    let tab = Some(now - Duration::from_millis(900));
    // The pointer moved onto the button 300 ms before the click.
    assert_eq!(
        tab_close_dwell(tab, Some(now - Duration::from_millis(300)), now),
        Some(Duration::from_millis(300))
    );
    // The button first heard of the pointer from the press itself.
    assert_eq!(
        tab_close_dwell(tab, Some(now - Duration::from_millis(2)), now),
        Some(Duration::from_millis(900))
    );
    assert_eq!(
        tab_close_dwell(tab, None, now),
        Some(Duration::from_millis(900))
    );
    assert_eq!(tab_close_dwell(None, None, now), None);
}
