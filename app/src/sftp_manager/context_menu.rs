// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: kept each context menu item's mouse state in the menu so hover no longer re-renders endlessly, with a test; renamed the Warp and Zap names to ZapNG.

//! 右键上下文菜单渲染组件
//!
//! 提供文件条目的右键菜单渲染，包括打开、下载、重命名、删除、详情等操作。
//! author: logic
//! date: 2026-05-26

use pathfinder_geometry::vector::Vector2F;
use warp_core::ui::appearance::Appearance;
use warpui::Element;
use warpui::elements::{
    Border, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Dismiss, Flex, Hoverable,
    MainAxisSize, MouseStateHandle, ParentElement, Radius, SavePosition, Text,
};
use warpui::platform::Cursor;

/// 右键菜单宽度
const CONTEXT_MENU_WIDTH: f32 = 150.0;
/// The number of items `build_file_menu_items` returns.
const CONTEXT_MENU_ITEM_COUNT: usize = 5;

use crate::sftp_manager::browser::SftpBrowserAction;

/// 右键菜单状态
#[derive(Debug)]
pub struct ContextMenuState {
    /// 关联的文件条目索引
    pub entry_index: usize,
    /// 菜单弹出位置
    pub position: Vector2F,
    /// Mouse state of each menu item. It is kept here, for as long as the menu is open, because
    /// a state made anew on every render reports a hover change each frame while the pointer is
    /// over the item, which re-renders without end.
    item_states: Vec<MouseStateHandle>,
}

impl ContextMenuState {
    /// 创建新的右键菜单状态
    pub fn new(entry_index: usize, position: Vector2F) -> Self {
        Self {
            entry_index,
            position,
            item_states: (0..CONTEXT_MENU_ITEM_COUNT)
                .map(|_| MouseStateHandle::default())
                .collect(),
        }
    }
}

/// 菜单项定义
struct MenuItem {
    /// 显示标签
    label: String,
    /// 关联动作
    action: SftpBrowserAction,
}

/// 构建文件右键菜单项列表
fn build_file_menu_items(entry_index: usize) -> Vec<MenuItem> {
    vec![
        MenuItem {
            label: crate::t!("sftp-menu-open"),
            action: SftpBrowserAction::OpenEntry(entry_index),
        },
        MenuItem {
            label: crate::t!("sftp-menu-download"),
            action: SftpBrowserAction::DownloadEntry(entry_index),
        },
        MenuItem {
            label: crate::t!("common-rename"),
            action: SftpBrowserAction::RenameEntry(entry_index),
        },
        MenuItem {
            label: crate::t!("common-delete"),
            action: SftpBrowserAction::DeleteEntry(entry_index),
        },
        MenuItem {
            label: crate::t!("sftp-menu-details"),
            action: SftpBrowserAction::DetailsEntry(entry_index),
        },
    ]
}

/// 渲染单个菜单项
fn render_menu_item(
    label: &str,
    action: SftpBrowserAction,
    appearance: &Appearance,
    position_id: &str,
    mouse_state: MouseStateHandle,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let text_color = theme.active_ui_text_color();
    let hover_bg = theme.surface_3();
    let default_bg = theme.surface_2();
    let ui_font = appearance.ui_font_family();
    let ui_font_size = appearance.ui_font_size();
    let label_owned = label.to_string();

    let item_el = Hoverable::new(mouse_state, move |state| {
        let bg = if state.is_hovered() || state.is_clicked() {
            hover_bg
        } else {
            default_bg
        };
        let text_el = Text::new_inline(label_owned.clone(), ui_font, ui_font_size)
            .with_color(text_color.into())
            .finish();
        Container::new(text_el)
            .with_background(bg)
            .with_padding_left(12.0)
            .with_padding_right(12.0)
            .with_padding_top(6.0)
            .with_padding_bottom(6.0)
            .finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_mouse_down(move |ctx, _, _| {
        ctx.dispatch_typed_action(action.clone());
        ctx.dispatch_typed_action(SftpBrowserAction::CloseContextMenu);
    })
    .finish();

    SavePosition::new(item_el, position_id).finish()
}

/// 渲染右键上下文菜单
pub fn render_context_menu(state: &ContextMenuState, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let menu_items = build_file_menu_items(state.entry_index);

    let mut col = Flex::column()
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_main_axis_size(MainAxisSize::Min);

    for (index, item) in menu_items.iter().enumerate() {
        let position_id = match &item.action {
            SftpBrowserAction::OpenEntry(_) => "sftp_ctx:open",
            SftpBrowserAction::DownloadEntry(_) => "sftp_ctx:download",
            SftpBrowserAction::RenameEntry(_) => "sftp_ctx:rename",
            SftpBrowserAction::DeleteEntry(_) => "sftp_ctx:delete",
            SftpBrowserAction::DetailsEntry(_) => "sftp_ctx:details",
            SftpBrowserAction::NavigateTo(_)
            | SftpBrowserAction::GoUp
            | SftpBrowserAction::GoBack
            | SftpBrowserAction::GoForward
            | SftpBrowserAction::Refresh
            | SftpBrowserAction::SelectEntry(_)
            | SftpBrowserAction::UploadFile
            | SftpBrowserAction::NewFolder
            | SftpBrowserAction::ConfirmDelete
            | SftpBrowserAction::ConfirmRename
            | SftpBrowserAction::ConfirmNewFolder
            | SftpBrowserAction::ConfirmOverwrite
            | SftpBrowserAction::ContextMenu { .. }
            | SftpBrowserAction::CloseContextMenu
            | SftpBrowserAction::CloseDialog
            | SftpBrowserAction::SetSearchFilter(_)
            | SftpBrowserAction::ClearSearchFilter
            | SftpBrowserAction::NavigateUp
            | SftpBrowserAction::DeleteSelected
            | SftpBrowserAction::CreateFolder
            | SftpBrowserAction::DragFilesEnter
            | SftpBrowserAction::DragFilesLeave
            | SftpBrowserAction::DragAndDropFiles(_)
            | SftpBrowserAction::ExecuteUpload(_)
            | SftpBrowserAction::DownloadSaveAs { .. }
            | SftpBrowserAction::ConfirmMove
            | SftpBrowserAction::CancelTransfer(_)
            | SftpBrowserAction::ToggleTransferPanel
            | SftpBrowserAction::ConfirmCloseTransferPanel
            | SftpBrowserAction::CopyFailure(_)
            | SftpBrowserAction::DismissFailure => "sftp_ctx:unknown",
        };
        let mouse_state = state.item_states.get(index).cloned().unwrap_or_default();
        let el = render_menu_item(
            &item.label,
            item.action.clone(),
            appearance,
            position_id,
            mouse_state,
        );
        col.add_child(el);
    }

    let menu_inner = ConstrainedBox::new(
        Container::new(col.finish())
            .with_background(theme.surface_2())
            .with_border(Border::all(1.0).with_border_color(theme.surface_3().into()))
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.0)))
            .with_uniform_padding(4.0)
            .finish(),
    )
    .with_width(CONTEXT_MENU_WIDTH)
    .finish();

    Dismiss::new(menu_inner)
        .prevent_interaction_with_other_elements()
        .on_dismiss(|ctx, _| {
            ctx.dispatch_typed_action(SftpBrowserAction::CloseContextMenu);
        })
        .finish()
}

#[cfg(test)]
#[path = "context_menu_tests.rs"]
mod tests;
