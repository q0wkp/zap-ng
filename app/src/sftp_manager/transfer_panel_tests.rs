// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use pathfinder_geometry::vector::vec2f;
use warpui::platform::WindowStyle;
use warpui::{
    App, AppContext, Entity, EntityIdSet, Event, Presenter, SingletonEntity, TypedActionView, View,
    ViewContext, WindowInvalidation,
};

use super::*;

struct TransferPanelTestView {
    transfers: Vec<TransferTask>,
    close_btn_state: MouseStateHandle,
}

impl TransferPanelTestView {
    /// 创建用于验证传输面板点击行为的测试视图
    fn new() -> Self {
        Self {
            transfers: vec![make_transfer_task(1)],
            close_btn_state: MouseStateHandle::default(),
        }
    }
}

impl Entity for TransferPanelTestView {
    type Event = ();
}

impl TypedActionView for TransferPanelTestView {
    type Action = SftpBrowserAction;

    /// 处理传输面板派发的测试动作
    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        if matches!(action, SftpBrowserAction::CancelTransfer(_)) {
            ctx.notify();
        }
    }
}

impl View for TransferPanelTestView {
    fn ui_name() -> &'static str {
        "TransferPanelTestView"
    }

    /// 渲染测试用传输面板
    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        render_transfer_panel(&self.transfers, appearance, self.close_btn_state.clone())
    }
}

/// 初始化传输面板测试所需的外观单例
fn initialize_app(app: &mut App) {
    app.add_singleton_model(|_| Appearance::mock());
}

/// 创建一个测试用传输任务
fn make_transfer_task(id: usize) -> TransferTask {
    TransferTask::new(
        id,
        PathBuf::from(format!("/remote/file_{id}.txt")),
        PathBuf::from(format!("/local/file_{id}.txt")),
        TransferDirection::Download,
        1024,
    )
}

/// 验证点击传输面板背景区域不会影响传输内容展示
#[test]
fn clicking_panel_background_does_not_toggle_transfer_panel() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let (window_id, view) =
            app.add_window(WindowStyle::NotStealFocus, |_| TransferPanelTestView::new());
        let root_view_id = app.root_view_id(window_id).expect("测试窗口应包含根视图");
        let presenter = Rc::new(RefCell::new(Presenter::new(window_id)));
        let mut updated = EntityIdSet::default();
        updated.insert(root_view_id);
        let invalidation = WindowInvalidation {
            updated,
            ..Default::default()
        };

        app.update({
            let presenter = presenter.clone();
            move |ctx| {
                presenter.borrow_mut().invalidate(invalidation, ctx);
                presenter
                    .borrow_mut()
                    .build_scene(vec2f(320., 120.), 1., None, ctx);

                ctx.simulate_window_event(
                    Event::LeftMouseDown {
                        position: vec2f(4., 12.),
                        modifiers: Default::default(),
                        click_count: 1,
                        is_first_mouse: false,
                    },
                    window_id,
                    presenter.clone(),
                );
                ctx.simulate_window_event(
                    Event::LeftMouseUp {
                        position: vec2f(4., 12.),
                        modifiers: Default::default(),
                    },
                    window_id,
                    presenter,
                );
            }
        });

        view.read(&app, |view, _| {
            assert_eq!(
                view.transfers.len(),
                1,
                "点击传输面板背景区域后传输内容应保持显示"
            );
        });
    });
}
