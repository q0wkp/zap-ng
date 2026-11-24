// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn rich_content_event_dispatch_prefers_last_painted_item() {
    let first_view_id = EntityId::from_usize(10);
    let second_view_id = EntityId::from_usize(20);
    let third_view_id = EntityId::from_usize(30);

    let visible_items = vec![
        VisibleItem::RichContent {
            view_id: first_view_id,
            height_px: 24.,
            index: TotalIndex(0),
        },
        VisibleItem::Gap {
            height_px: 4.,
            index: TotalIndex(1),
        },
        VisibleItem::RichContent {
            view_id: second_view_id,
            height_px: 24.,
            index: TotalIndex(2),
        },
        VisibleItem::RichContent {
            view_id: third_view_id,
            height_px: 24.,
            index: TotalIndex(3),
        },
    ];

    assert_eq!(
        visible_rich_content_views_for_event_dispatch(Some(&visible_items)),
        vec![third_view_id, second_view_id, first_view_id]
    );
}

#[test]
fn rich_content_selection_mouse_events_stop_after_being_handled() {
    let position = vec2f(4., 8.);
    let modifiers = ModifiersState::default();

    assert!(should_stop_after_rich_content_handles_event(
        &Event::LeftMouseDown {
            position,
            modifiers,
            click_count: 1,
            is_first_mouse: false,
        }
    ));
    assert!(should_stop_after_rich_content_handles_event(
        &Event::LeftMouseDragged {
            position,
            modifiers,
        }
    ));
    assert!(should_stop_after_rich_content_handles_event(
        &Event::LeftMouseUp {
            position,
            modifiers,
        }
    ));
    assert!(should_stop_after_rich_content_handles_event(
        &Event::RightMouseDown {
            position,
            cmd: false,
            shift: false,
            click_count: 1,
        }
    ));

    assert!(!should_stop_after_rich_content_handles_event(
        &Event::MouseMoved {
            position,
            cmd: false,
            shift: false,
            is_synthetic: false,
        }
    ));
}

#[test]
fn cli_subagent_layout_max_size_allows_nearly_full_block_list_width() {
    assert_eq!(
        cli_subagent_layout_max_size(vec2f(1000., 700.), 900., true),
        vec2f(972., 686.)
    );
}

#[test]
fn cli_subagent_layout_max_size_allows_nearly_full_height_when_agent_blocked() {
    assert_eq!(
        cli_subagent_layout_max_size(vec2f(1000., 700.), 300., true),
        vec2f(972., 686.)
    );
}

#[test]
fn cli_subagent_layout_max_size_keeps_block_height_limit_when_not_agent_blocked() {
    assert_eq!(
        cli_subagent_layout_max_size(vec2f(1000., 700.), 300., false),
        vec2f(972., 284.)
    );
}

#[test]
fn cli_subagent_layout_max_size_does_not_go_negative() {
    assert_eq!(
        cli_subagent_layout_max_size(vec2f(4., 4.), 10., false),
        vec2f(360., 0.)
    );
}

#[test]
fn cli_subagent_layout_max_size_keeps_min_width_for_narrow_windows() {
    assert_eq!(
        cli_subagent_layout_max_size(vec2f(320., 700.), 300., true).x(),
        360.
    );
}
