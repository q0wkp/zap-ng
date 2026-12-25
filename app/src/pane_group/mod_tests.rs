// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: kept the tests of a shell that exits, with a set-up of their own.

use std::collections::HashMap;
use std::sync::Arc;

use warp_core::execution_mode::{AppExecutionMode, ExecutionMode};
use warpui::platform::WindowStyle;
use warpui::{App, Entity, ModelHandle, SingletonEntity, ViewHandle};

use super::{Event, PaneGroup, PaneId};
use crate::banner::BannerState;
use crate::resource_center::TipsCompleted;
use crate::terminal::TerminalView;
use crate::terminal::model::session::SessionInfo;
use crate::workspace::view::tests::initialize_app;

fn mock_pane_group(app: &mut App) -> ViewHandle<PaneGroup> {
    let tips_model = app.add_model(|_| TipsCompleted::default());
    let (_, pane_group) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
        let banner_model = ctx.add_model(|_| BannerState::default());
        PaneGroup::new_with_panes_layout(
            tips_model,
            banner_model,
            Default::default(),
            Arc::new(HashMap::new()),
            None,
            ctx,
        )
    });
    pane_group
}

fn get_newly_created_pane_id(panes: &PaneGroup, existing_ids: &[PaneId]) -> PaneId {
    panes
        .pane_ids()
        .find(|id| !existing_ids.contains(id))
        .unwrap()
}

struct PaneGroupExitObserver {
    exited: bool,
}

impl Entity for PaneGroupExitObserver {
    type Event = ();
}

fn setup_bootstrapped_terminal_pane_group(
    app: &mut App,
    mode: ExecutionMode,
) -> (
    ViewHandle<PaneGroup>,
    PaneId,
    ViewHandle<TerminalView>,
    ModelHandle<PaneGroupExitObserver>,
) {
    initialize_app(app);
    let execution_mode = app.add_model(|ctx| AppExecutionMode::new(mode, false, ctx));
    AppExecutionMode::handle(app).update(app, |current, ctx| {
        *current = execution_mode.as_ref(ctx).clone();
    });

    let pane_group = mock_pane_group(app);
    let exit_observer = app.add_model(|ctx| {
        ctx.subscribe_to_view(
            &pane_group,
            |observer: &mut PaneGroupExitObserver, _, event, _| {
                if matches!(event, Event::Exited { .. }) {
                    observer.exited = true;
                }
            },
        );
        PaneGroupExitObserver { exited: false }
    });

    let (pane_id, terminal_view) = pane_group.read(app, |panes, ctx| {
        let pane_id = get_newly_created_pane_id(panes, &[]);
        let terminal_view = panes
            .terminal_view_from_pane_id(pane_id, ctx)
            .expect("newly created pane should be a terminal");
        (pane_id, terminal_view)
    });

    terminal_view.update(app, |terminal, ctx| {
        let session_info = SessionInfo::new_for_test();
        terminal.sessions_model().update(ctx, |sessions, ctx| {
            sessions.initialize_bootstrapped_session(
                session_info,
                String::new(),
                vec![],
                None,
                ctx,
            );
        });
    });
    terminal_view.read(app, |terminal, _| {
        assert!(
            terminal.is_login_shell_bootstrapped(),
            "terminal view should be bootstrapped before emitting Event::Exited"
        );
    });

    (pane_group, pane_id, terminal_view, exit_observer)
}

#[test]
fn autonomous_mode_keeps_bootstrapped_terminal_pane_open_on_shell_exit() {
    App::test((), |mut app| async move {
        let (pane_group, pane_id, terminal_view, exit_observer) =
            setup_bootstrapped_terminal_pane_group(&mut app, ExecutionMode::Sdk);

        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(crate::terminal::view::Event::Exited);
        });

        pane_group.read(&app, |panes, ctx| {
            assert_eq!(panes.pane_count(), 1);
            assert!(panes.terminal_view_from_pane_id(pane_id, ctx).is_some());
        });
        assert!(!exit_observer.read(&app, |observer, _| observer.exited));
    });
}

#[test]
fn app_mode_closes_bootstrapped_terminal_pane_on_shell_exit() {
    App::test((), |mut app| async move {
        let (_pane_group, _pane_id, terminal_view, exit_observer) =
            setup_bootstrapped_terminal_pane_group(&mut app, ExecutionMode::App);

        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(crate::terminal::view::Event::Exited);
        });

        assert!(exit_observer.read(&app, |observer, _| observer.exited));
    });
}
