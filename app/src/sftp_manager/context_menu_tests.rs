// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use pathfinder_geometry::vector::Vector2F;
use zap_ng_ui::TypedActionView;

use super::*;

// ============================================================
// ContextMenuState 测试
// ============================================================

/// 测试 ContextMenuState 构造函数正确设置字段
#[test]
fn test_context_menu_state_new() {
    let position = Vector2F::new(100.0, 200.0);
    let state = ContextMenuState::new(3, position);
    assert_eq!(state.entry_index, 3);
    assert_eq!(state.position, position);
}

/// 测试 ContextMenuState 在 index=0 时正确构造
#[test]
fn test_context_menu_state_zero_index() {
    let position = Vector2F::new(0.0, 0.0);
    let state = ContextMenuState::new(0, position);
    assert_eq!(state.entry_index, 0);
    assert_eq!(state.position, position);
}

/// 测试 ContextMenuState 大索引值
#[test]
fn test_context_menu_state_large_index() {
    let position = Vector2F::new(500.0, 600.0);
    let state = ContextMenuState::new(usize::MAX, position);
    assert_eq!(state.entry_index, usize::MAX);
}

/// 测试 ContextMenuState 负坐标（Vector2F 支持负值）
#[test]
fn test_context_menu_state_negative_position() {
    let position = Vector2F::new(-50.0, -100.0);
    let state = ContextMenuState::new(1, position);
    assert_eq!(state.position, position);
}

// ============================================================
// build_file_menu_items 测试
// ============================================================

/// 测试菜单项数量为 5
#[test]
fn test_build_file_menu_items_count() {
    let items = build_file_menu_items(0);
    assert_eq!(items.len(), 5, "应有 5 个菜单项");
}

/// An item without a mouse state of its own would get a fresh one on every render.
#[test]
fn test_context_menu_state_has_a_mouse_state_for_every_item() {
    let state = ContextMenuState::new(0, Vector2F::new(0.0, 0.0));
    assert_eq!(state.item_states.len(), build_file_menu_items(0).len());
}

/// 测试菜单项标签正确
#[test]
fn test_build_file_menu_items_labels() {
    // 断言英文 locale 下的实际文案,避免与 `build_file_menu_items` 用同一个 `t!`
    // key 自我比较(那样无论翻译对不对都会通过)。
    crate::i18n::init(Some("en"));
    let items = build_file_menu_items(0);
    let expected_labels = ["Open", "Download", "Rename", "Delete", "Details"];
    for (item, expected) in items.iter().zip(expected_labels.iter()) {
        assert_eq!(&item.label.as_str(), expected, "标签应为 {expected}");
    }
}

/// 测试菜单项动作绑定正确的 index
#[test]
fn test_build_file_menu_items_actions_index() {
    let index = 7;
    let items = build_file_menu_items(index);

    assert!(matches!(&items[0].action, SftpBrowserAction::OpenEntry(7)));
    assert!(matches!(
        &items[1].action,
        SftpBrowserAction::DownloadEntry(7)
    ));
    assert!(matches!(
        &items[2].action,
        SftpBrowserAction::RenameEntry(7)
    ));
    assert!(matches!(
        &items[3].action,
        SftpBrowserAction::DeleteEntry(7)
    ));
    assert!(matches!(
        &items[4].action,
        SftpBrowserAction::DetailsEntry(7)
    ));
}

/// 测试 index=0 时菜单项动作正确
#[test]
fn test_build_file_menu_items_zero_index() {
    let items = build_file_menu_items(0);
    assert!(matches!(&items[0].action, SftpBrowserAction::OpenEntry(0)));
    assert!(matches!(
        &items[3].action,
        SftpBrowserAction::DeleteEntry(0)
    ));
    assert!(matches!(
        &items[4].action,
        SftpBrowserAction::DetailsEntry(0)
    ));
}

// ============================================================
// render_context_menu 渲染测试（通过 browser 视图验证）
// ============================================================

/// 通过 browser 视图触发 ContextMenu 后渲染不 panic
#[test]
fn test_render_context_menu_via_browser() {
    use zap_ng_core::ui::appearance::Appearance;

    use crate::settings_view::keybindings::KeybindingChangedNotifier;
    use crate::test_util::settings::initialize_settings_for_tests;

    zap_ng_ui::App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        app.add_singleton_model(|_| Appearance::mock());
        app.add_singleton_model(|_| KeybindingChangedNotifier::mock());
        app.add_singleton_model(|_| crate::workspace::ToastStack);

        let temp_db = std::env::temp_dir().join("warp_sftp_ctx_test.sqlite");
        let _ = zap_ng_ssh_manager::set_database_path(temp_db);

        let (_, view) = app.add_window(zap_ng_ui::platform::WindowStyle::NotStealFocus, |ctx| {
            crate::sftp_manager::browser::SftpBrowserView::new("test-node".to_string(), ctx)
        });

        // 触发右键菜单
        view.update(&mut app, |view, ctx| {
            view.handle_action(
                &SftpBrowserAction::ContextMenu {
                    index: 2,
                    position: Vector2F::new(150.0, 250.0),
                },
                ctx,
            );
        });

        // 渲染不应 panic（视图会自动重新渲染）
        view.read(&app, |view, _| {
            assert!(view.context_menu.is_some(), "菜单应已打开");
        });
    });
}
