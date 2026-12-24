// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::super::zmx_sessions::ZmxChoice;
use super::*;
use crate::terminal::model::session::SessionInfo;

#[test]
fn a_forward_is_shown_by_where_it_listens_and_leads() {
    crate::i18n::init(Some("en"));
    let mut forward = ForwardedPort::default();
    assert_eq!(
        forward_route(&forward),
        "127.0.0.1:8000 \u{2192} 127.0.0.1:80"
    );
    forward.kind = ForwardType::Dynamic;
    assert_eq!(
        forward_route(&forward),
        "127.0.0.1:8000 \u{2192} SOCKS proxy"
    );
}

#[test]
fn each_field_of_the_form_reads_and_writes_its_own_text() {
    let mut fields = ForwardFields::default();
    for (index, field) in PORT_FIELDS.into_iter().enumerate() {
        set_field_text(&mut fields, field, format!("value {index}"));
    }
    for (index, field) in PORT_FIELDS.into_iter().enumerate() {
        assert_eq!(field_text(&fields, field), format!("value {index}"));
    }
}

#[test]
fn the_types_carry_tabbys_names() {
    crate::i18n::init(Some("en"));
    assert_eq!(kind_label(ForwardType::Local), "Local");
    assert_eq!(kind_label(ForwardType::Remote), "Remote");
    assert_eq!(kind_label(ForwardType::Dynamic), "Dynamic");
}

/// The tab outside any zmx session, its connection open.
fn outside_a_session() -> ZmxSwitchState {
    ZmxSwitchState {
        has_route: true,
        ..Default::default()
    }
}

/// The tab in a zmx session, its connection open.
fn in_a_session() -> ZmxSwitchState {
    ZmxSwitchState {
        in_session: true,
        has_route: true,
        ..Default::default()
    }
}

#[test]
fn outside_a_session_only_a_shell_waiting_at_its_prompt_attaches() {
    assert_eq!(
        zmx_switch_way(ZmxSwitchState {
            at_idle_prompt: true,
            ..outside_a_session()
        }),
        ZmxSwitchWay::AtPrompt
    );
    // A program runs, something is typed, or the shell has no input of ZapNG's to tell.
    assert_eq!(zmx_switch_way(outside_a_session()), ZmxSwitchWay::NewTab);
    // A zmx client id left from a session the tab was in changes nothing.
    assert_eq!(
        zmx_switch_way(ZmxSwitchState {
            names_client: true,
            ..outside_a_session()
        }),
        ZmxSwitchWay::NewTab
    );
}

#[test]
fn in_a_session_zmx_moves_the_client_it_can_name() {
    assert_eq!(
        zmx_switch_way(ZmxSwitchState {
            names_client: true,
            ..in_a_session()
        }),
        ZmxSwitchWay::ByClient
    );
    // The shell's being idle is no reason to type into the session.
    assert_eq!(
        zmx_switch_way(ZmxSwitchState {
            names_client: true,
            takes_detach_key: true,
            at_idle_prompt: true,
            ..in_a_session()
        }),
        ZmxSwitchWay::ByClient
    );
}

#[test]
fn in_a_session_without_a_client_id_the_tab_moves_only_where_the_clients_end_is_seen() {
    assert_eq!(
        zmx_switch_way(ZmxSwitchState {
            takes_detach_key: true,
            ..in_a_session()
        }),
        ZmxSwitchWay::InTerminal
    );
    assert_eq!(zmx_switch_way(in_a_session()), ZmxSwitchWay::NewTab);
    // The prompt ZapNG sees is the one inside the session, not the one the attach would
    // be typed at.
    assert_eq!(
        zmx_switch_way(ZmxSwitchState {
            at_idle_prompt: true,
            ..in_a_session()
        }),
        ZmxSwitchWay::NewTab
    );
}

#[test]
fn a_connection_that_is_not_open_opens_no_tab() {
    assert_eq!(
        zmx_switch_way(ZmxSwitchState::default()),
        ZmxSwitchWay::Nothing
    );
    assert_eq!(
        zmx_switch_way(ZmxSwitchState {
            in_session: true,
            names_client: true,
            ..Default::default()
        }),
        ZmxSwitchWay::Nothing
    );
    assert_eq!(
        zmx_switch_way(ZmxSwitchState {
            at_idle_prompt: true,
            ..Default::default()
        }),
        ZmxSwitchWay::Nothing
    );
}

/// The toolbar of `terminal`, as a session's start gives it one.
fn toolbar_of(
    app: &mut warpui::App,
    terminal: &ViewHandle<crate::terminal::TerminalView>,
) -> ViewHandle<SshSessionToolbar> {
    let terminal_id = terminal.id();
    terminal.update(app, |view, ctx| {
        let toolbar = ctx.add_typed_action_view(|ctx| SshSessionToolbar::new(terminal_id, ctx));
        view.set_ssh_session_toolbar(Some(toolbar.clone()), ctx);
        toolbar
    })
}

#[test]
fn a_click_outside_a_session_types_nothing_into_a_running_program() {
    use super::super::test_support::{record_pty_writes, terminal_with_open_session};

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let toolbar = toolbar_of(&mut app, &terminal);
        let written = record_pty_writes(&mut app, &terminal);
        // A program has the terminal, as vim or an agent does.
        terminal.update(&mut app, |view, _| {
            view.model.lock().simulate_long_running_block("vim", "");
        });

        let way = toolbar.update(&mut app, |toolbar, ctx| {
            let host = toolbar.zmx_host(ctx).expect("the tab has a session");
            toolbar.switch_zmx(&host, "api", ctx)
        });

        assert_eq!(way, ZmxSwitchWay::NewTab);
        assert!(
            written.borrow().is_empty(),
            "the click wrote into the program: {:?}",
            written.borrow()
        );
        terminal.read(&app, |view, ctx| {
            assert!(view.input().as_ref(ctx).buffer_text(ctx).is_empty());
            assert!(!view.has_pending_command_or_awaiting_completion(ctx));
        });
    })
}

#[test]
fn a_click_in_a_session_whose_clients_end_is_not_seen_types_nothing() {
    use super::super::test_support::{record_pty_writes, terminal_with_open_session};

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let toolbar = toolbar_of(&mut app, &terminal);
        let written = record_pty_writes(&mut app, &terminal);
        // ssh has the terminal, and a zmx without client ids reported its session "dev" in
        // the remote shell. Whether the terminal is still in it cannot be told from here.
        terminal.update(&mut app, |view, _| {
            let mut model = view.model.lock();
            model.simulate_long_running_block("ssh web.example.com", "");
            model.process_bytes("\x1b]1337;SetUserVar=zmx_session=ZGV2\x07");
            assert_eq!(model.zmx_session(), Some("dev"));
        });

        let way = toolbar.update(&mut app, |toolbar, ctx| {
            let host = toolbar.zmx_host(ctx).expect("the tab has a session");
            toolbar.switch_zmx(&host, "api", ctx)
        });

        assert_eq!(way, ZmxSwitchWay::NewTab);
        assert!(
            written.borrow().is_empty(),
            "the click wrote into the terminal: {:?}",
            written.borrow()
        );
    })
}

#[test]
fn the_menu_of_the_last_button_offers_disconnect_only_while_ssh_runs() {
    crate::i18n::init(Some("en"));
    let entries = |running| -> Vec<_> {
        SshSessionToolbar::more_menu_items(running)
            .iter()
            .filter_map(|item| item.fields())
            .map(|fields| {
                (
                    fields.label().to_string(),
                    fields.on_select_action().cloned(),
                )
            })
            .collect()
    };
    let reconnect = (
        "Reconnect".to_string(),
        Some(SshSessionToolbarAction::Reconnect),
    );
    let disconnect = (
        "Disconnect".to_string(),
        Some(SshSessionToolbarAction::Disconnect),
    );
    assert_eq!(entries(true), [reconnect.clone(), disconnect]);
    assert_eq!(entries(false), [reconnect]);
}

#[test]
fn the_menu_opens_and_closes_at_its_button_and_holds_the_toolbar() {
    use super::super::test_support::terminal_with_open_session;

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let toolbar = toolbar_of(&mut app, &terminal);
        toolbar.read(&app, |toolbar, _| assert!(!toolbar.is_revealed()));

        toolbar.update(&mut app, |toolbar, ctx| {
            toolbar.handle_action(&SshSessionToolbarAction::ToggleMore, ctx);
        });
        toolbar.read(&app, |toolbar, ctx| {
            assert!(toolbar.more_open);
            // A toolbar that hides stays while its menu is open.
            assert!(toolbar.is_revealed());
            assert_eq!(toolbar.more_menu.as_ref(ctx).items().len(), 2);
        });

        toolbar.update(&mut app, |toolbar, ctx| {
            toolbar.handle_action(&SshSessionToolbarAction::ToggleMore, ctx);
        });
        toolbar.read(&app, |toolbar, _| {
            assert!(!toolbar.more_open);
            assert!(!toolbar.is_revealed());
        });
    })
}

#[test]
fn the_setting_decides_whether_the_toolbar_has_a_row_of_its_own() {
    use ::settings::Setting as _;

    use super::super::test_support::terminal_with_open_session;

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let toolbar = toolbar_of(&mut app, &terminal);
        // Kept in view unless the user says otherwise.
        toolbar.read(&app, |toolbar, ctx| assert!(toolbar.is_docked(ctx)));

        SshSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .pin_session_toolbar
                .set_value(false, ctx)
                .expect("the setting is stored");
        });
        toolbar.read(&app, |toolbar, ctx| assert!(!toolbar.is_docked(ctx)));
    })
}

#[test]
fn the_pointer_brings_the_toolbar_forward_and_it_leaves_after_the_wait() {
    use ::settings::Setting as _;

    use super::super::test_support::terminal_with_open_session;

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let toolbar = toolbar_of(&mut app, &terminal);
        SshSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .session_toolbar_hide_delay_ms
                .set_value(20, ctx)
                .expect("the setting is stored");
        });

        toolbar.update(&mut app, |toolbar, ctx| {
            toolbar.handle_action(&SshSessionToolbarAction::PointerOver(true), ctx);
        });
        toolbar.read(&app, |toolbar, _| assert!(toolbar.is_revealed()));

        // The pointer leaves the tab bar and the toolbar: it stays for the wait.
        toolbar.update(&mut app, |toolbar, ctx| {
            toolbar.handle_action(&SshSessionToolbarAction::PointerOver(false), ctx);
        });
        toolbar.read(&app, |toolbar, _| assert!(toolbar.is_revealed()));

        Timer::after(Duration::from_millis(300)).await;
        toolbar.read(&app, |toolbar, _| assert!(!toolbar.is_revealed()));
    })
}

#[test]
fn the_pointer_coming_back_during_the_wait_keeps_the_toolbar_forward() {
    use ::settings::Setting as _;

    use super::super::test_support::terminal_with_open_session;

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let toolbar = toolbar_of(&mut app, &terminal);
        SshSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .session_toolbar_hide_delay_ms
                .set_value(20, ctx)
                .expect("the setting is stored");
        });

        for inside in [true, false, true] {
            toolbar.update(&mut app, |toolbar, ctx| {
                toolbar.handle_action(&SshSessionToolbarAction::PointerOver(inside), ctx);
            });
        }
        Timer::after(Duration::from_millis(300)).await;
        toolbar.read(&app, |toolbar, _| assert!(toolbar.is_revealed()));
    })
}

#[test]
fn the_toolbar_goes_by_the_pane_groups_focused_pane_and_not_by_the_keyboards_focus() {
    use super::super::test_support::terminal_with_open_session;
    use crate::pane_group::focus_state::{PaneFocusHandle, PaneGroupFocusState};
    use crate::pane_group::pane::{BackingView as _, PaneId, TerminalPaneId};

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let toolbar = toolbar_of(&mut app, &terminal);
        let terminal_id = terminal.id();
        let own: PaneId = TerminalPaneId::dummy_terminal_pane_id().into();
        let other: PaneId = TerminalPaneId::dummy_terminal_pane_id().into();
        let show_in = |app: &mut warpui::App, focused: PaneId, is_split: bool| {
            terminal.update(app, |view, ctx| {
                let state = ctx.add_model(|_| PaneGroupFocusState::new(focused, None, is_split));
                view.set_focus_handle(PaneFocusHandle::new(own, state), ctx);
            });
        };
        let in_focused_pane = |app: &warpui::App| {
            app.read(|ctx| SshSessionToolbar::in_focused_pane(terminal_id, ctx))
        };

        show_in(&mut app, own, false);
        assert!(in_focused_pane(&app), "the only pane");
        show_in(&mut app, own, true);
        assert!(in_focused_pane(&app), "the focused pane of a split");

        // The list of forwarded ports takes the keyboard with its first field.
        toolbar.update(&mut app, |toolbar, ctx| {
            toolbar.handle_action(&SshSessionToolbarAction::TogglePorts, ctx);
        });
        assert!(in_focused_pane(&app), "a list of its own has the keyboard");

        show_in(&mut app, other, true);
        assert!(
            !in_focused_pane(&app),
            "another pane of the split is focused"
        );
    })
}

#[test]
fn reconnect_asks_only_while_a_connection_would_be_lost() {
    assert!(asks_before_ending(true, true));
    // The user said not to be asked again.
    assert!(!asks_before_ending(true, false));
    // Ended, or waiting to connect: nothing is lost.
    assert!(!asks_before_ending(false, true));
}

/// Answers the question as a click on the button `button` does, the box ticked or not.
fn answer(
    app: &mut warpui::App,
    mut dialog: AlertDialogWithCallbacks<AppModalCallback>,
    button: usize,
    ticked: bool,
) {
    // As the dialog does: a ticked box is kept first, and not for the last button.
    let keeps =
        ticked && warpui::modals::button_keeps_dont_show_again(button, dialog.button_data.len());
    let on_click = dialog.button_data.remove(button).on_click;
    app.update(|ctx| {
        if keeps {
            (dialog.on_disable)(ctx);
        }
        on_click(ctx);
    });
}

/// The question `action` asks about the session in `terminal`.
fn question_of(
    action: EndingAction,
    app: &warpui::App,
    terminal: &ViewHandle<TerminalView>,
) -> AlertDialogWithCallbacks<AppModalCallback> {
    let window_id = app.read(|ctx| terminal.window_id(ctx));
    ending_question(
        action,
        window_id,
        terminal.id(),
        "web.example.com:22".into(),
    )
}

#[test]
fn either_answer_gives_the_terminal_the_keys_back() {
    use super::super::test_support::terminal_with_open_session;

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let window_id = app.read(|ctx| terminal.window_id(ctx));
        for action in [EndingAction::Reconnect, EndingAction::Disconnect] {
            for button in [1, 0] {
                let dialog = question_of(action, &app, &terminal);
                // The dialog has the keys while it asks; a view of no other use stands for it.
                let asking = terminal.update(&mut app, |_, ctx| {
                    let asking =
                        ctx.add_typed_action_view(|_| Menu::<SshSessionToolbarAction>::new());
                    ctx.focus(&asking);
                    asking
                });
                assert_eq!(app.focused_view_id(window_id), Some(asking.id()));

                answer(&mut app, dialog, button, false);

                assert_ne!(app.focused_view_id(window_id), Some(asking.id()));
                app.read(|ctx| {
                    assert!(ctx.check_view_or_child_focused(window_id, &terminal.id()));
                });
            }
        }
    })
}

#[test]
fn the_question_names_the_session_and_offers_reconnect_first() {
    crate::i18n::init(Some("en"));
    let dialog = ending_question(
        EndingAction::Reconnect,
        WindowId::new(),
        EntityId::new(),
        "deploy@web.example.com:22".into(),
    );
    assert_eq!(dialog.message_text, "Disconnect and reconnect?");
    assert_eq!(dialog.info_text, "deploy@web.example.com:22");
    let buttons: Vec<_> = dialog
        .button_data
        .iter()
        .map(|button| button.title.as_str())
        .collect();
    // Enter presses the first, Escape the last.
    assert_eq!(buttons, ["Reconnect", "Cancel"]);
}

#[test]
fn disconnect_has_a_question_of_its_own_and_turns_off_only_that() {
    use super::super::test_support::{record_pty_writes, terminal_with_open_session};

    crate::i18n::init(Some("en"));
    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let written = record_pty_writes(&mut app, &terminal);
        let dialog = question_of(EndingAction::Disconnect, &app, &terminal);
        assert_eq!(dialog.message_text, "Disconnect?");
        assert_eq!(dialog.info_text, "web.example.com:22");
        assert_eq!(dialog.button_data[0].title, "Disconnect");

        // Backing out keeps the question, whatever the box says.
        answer(&mut app, dialog, 1, true);
        SshSettings::handle(&app).read(&app, |settings, _| {
            assert!(*settings.confirm_disconnect);
        });

        let dialog = question_of(EndingAction::Disconnect, &app, &terminal);
        answer(&mut app, dialog, 0, true);
        SshSettings::handle(&app).read(&app, |settings, _| {
            assert!(!*settings.confirm_disconnect);
            assert!(*settings.confirm_reconnect);
        });
        assert!(written.borrow().is_empty());
    })
}

#[test]
fn backing_out_with_the_box_ticked_keeps_the_question() {
    use super::super::test_support::{record_pty_writes, terminal_with_open_session};

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let written = record_pty_writes(&mut app, &terminal);
        let dialog = question_of(EndingAction::Reconnect, &app, &terminal);

        answer(&mut app, dialog, 1, true);

        SshSettings::handle(&app).read(&app, |settings, _| {
            assert!(*settings.confirm_reconnect);
        });
        SshSessions::handle(&app).read(&app, |sessions, _| {
            let session = sessions.session(terminal.id()).expect("the session");
            assert_eq!(session.state(), SessionState::Open);
        });
        assert!(written.borrow().is_empty());
    })
}

#[test]
fn reconnecting_with_the_box_ticked_stops_the_question() {
    use super::super::test_support::terminal_with_open_session;

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let dialog = question_of(EndingAction::Reconnect, &app, &terminal);

        answer(&mut app, dialog, 0, true);

        SshSettings::handle(&app).read(&app, |settings, _| {
            assert!(!*settings.confirm_reconnect);
        });
    })
}

#[test]
fn reconnecting_with_the_box_clear_asks_again_next_time() {
    use super::super::test_support::terminal_with_open_session;

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let dialog = question_of(EndingAction::Reconnect, &app, &terminal);

        answer(&mut app, dialog, 0, false);

        SshSettings::handle(&app).read(&app, |settings, _| {
            assert!(*settings.confirm_reconnect);
        });
    })
}

#[test]
fn a_session_chosen_in_the_terminals_own_menu_goes_by_the_rule_of_the_list() {
    use super::super::test_support::{record_pty_writes, terminal_with_open_session};

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let toolbar = toolbar_of(&mut app, &terminal);
        let written = record_pty_writes(&mut app, &terminal);
        // A program runs in the zmx session "dev", whose client zmx cannot name and whose
        // end cannot be seen; the toolbar's list is open.
        terminal.update(&mut app, |view, _| {
            let mut model = view.model.lock();
            model.simulate_long_running_block("ssh web.example.com", "");
            model.process_bytes("\x1b]1337;SetUserVar=zmx_session=ZGV2\x07");
            assert_eq!(model.zmx_session(), Some("dev"));
        });
        toolbar.update(&mut app, |toolbar, _| toolbar.zmx_open = true);

        // The SSH sessions hear from the terminal that a session was chosen in its menu, while
        // they are being updated, as every event of a terminal reaches them.
        SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
            let chosen = crate::terminal::Event::ZmxSwitchAsked(ZmxChoice {
                further_login: None,
                session: "api".into(),
            });
            sessions.on_terminal_event(&terminal, &chosen, ctx);
        });

        // The toolbar took a way, as after a click in its list, and that way wrote nothing.
        assert!(!toolbar.read(&app, |toolbar, _| toolbar.zmx_open));
        assert!(
            written.borrow().is_empty(),
            "the menu wrote into the terminal: {:?}",
            written.borrow()
        );
    })
}

#[test]
fn a_shell_on_another_host_never_attaches() {
    // Whatever else holds, the attach is not run where the sessions were not listed, and
    // zmx on the listed host is not asked to move a client it does not have.
    for in_session in [false, true] {
        for names_client in [false, true] {
            for takes_detach_key in [false, true] {
                for at_idle_prompt in [false, true] {
                    let state = ZmxSwitchState {
                        in_session,
                        names_client,
                        takes_detach_key,
                        at_idle_prompt,
                        has_route: true,
                        on_another_host: true,
                    };
                    assert_eq!(zmx_switch_way(state), ZmxSwitchWay::NewTab, "{state:?}");
                    let state = ZmxSwitchState {
                        has_route: false,
                        ..state
                    };
                    assert_eq!(zmx_switch_way(state), ZmxSwitchWay::Nothing, "{state:?}");
                }
            }
        }
    }
}

#[test]
fn a_switch_asked_of_zmx_is_read_from_what_the_terminal_reports() {
    // The terminal still reports the session it was in: nothing is known until the wait
    // is over, and then zmx had no such client.
    assert_eq!(
        zmx_switch_outcome(Some("dev"), Some("dev"), false),
        ZmxSwitchOutcome::Pending
    );
    assert_eq!(
        zmx_switch_outcome(Some("dev"), Some("dev"), true),
        ZmxSwitchOutcome::Unmoved
    );
    // A report settles it at once, before the wait is over and after.
    for waited in [false, true] {
        assert_eq!(
            zmx_switch_outcome(Some("dev"), Some("api"), waited),
            ZmxSwitchOutcome::Moved
        );
        assert_eq!(
            zmx_switch_outcome(Some("dev"), None, waited),
            ZmxSwitchOutcome::Left
        );
    }
}

#[test]
fn a_switch_is_awaited_only_until_the_terminal_reports_that_its_client_left() {
    use super::super::test_support::terminal_with_open_session;

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let toolbar = toolbar_of(&mut app, &terminal);
        // zmx reported the session "dev" and this client's id in the shell ssh runs, and
        // was asked to move the client to "api".
        terminal.update(&mut app, |view, ctx| {
            let local_shell = view.model.lock().block_list().active_block().session_id();
            let local_shell = local_shell.expect("the prompt is a shell's").as_u64();
            view.sessions_model().update(ctx, |sessions, _| {
                sessions
                    .register_session_for_test(SessionInfo::new_for_test().with_id(local_shell));
            });
            let mut model = view.model.lock();
            model.simulate_long_running_block("ssh web.example.com", "");
            model.process_bytes(
                "\x1b]1337;SetUserVar=zmx_session=ZGV2\x07\x1b]1337;SetUserVar=zmx_client=Nw==\x07",
            );
        });
        toolbar.update(&mut app, |toolbar, ctx| {
            let host = toolbar.zmx_host(ctx).expect("the tab has a session");
            toolbar.confirm_switch_later(host.clone(), "api".to_string(), ctx);
            assert_eq!(
                toolbar.zmx_confirming,
                Some((host, Some("dev".to_string()), "api".to_string()))
            );
            // Nothing new from the terminal: the wait goes on.
            toolbar.on_session_changed(ctx);
            assert!(toolbar.zmx_confirming.is_some());
        });

        // The client reports that it left without arriving anywhere.
        terminal.update(&mut app, |view, _| {
            view.model
                .lock()
                .process_bytes("\x1b]1337;SetUserVar=zmx_session=\x07");
        });
        toolbar.update(&mut app, |toolbar, ctx| {
            toolbar.on_session_changed(ctx);
            assert_eq!(toolbar.zmx_confirming, None);
        });
    })
}

#[test]
fn a_client_that_could_not_be_detached_is_told_and_nothing_is_typed() {
    use super::super::test_support::{record_pty_writes, terminal_with_open_session};
    use crate::workspace::ToastStackEvent;

    warpui::App::test((), |mut app| async move {
        crate::i18n::init(Some("en"));
        let terminal = terminal_with_open_session(&mut app);
        app.add_singleton_model(|_| ToastStack);
        let told = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let tells = told.clone();
        app.update(|ctx| {
            ctx.subscribe_to_model(&ToastStack::handle(ctx), move |_, event, _| {
                if let ToastStackEvent::AddEphemeralToast { toast, .. } = event {
                    tells.borrow_mut().push(toast.test_main_text().to_string());
                }
            });
        });
        let toolbar = toolbar_of(&mut app, &terminal);
        let written = record_pty_writes(&mut app, &terminal);

        for (status, text) in [
            (Some(2), "This terminal is no longer in zmx session dev"),
            (
                Some(3),
                "This zmx can't detach a single terminal. Update zmx.",
            ),
            (Some(255), "Couldn't detach from zmx: no route to host"),
        ] {
            toolbar.update(&mut app, |toolbar, ctx| {
                let host = toolbar.zmx_host(ctx).expect("the tab has a session");
                toolbar.zmx_detaching = Some((host.clone(), "dev".into()));
                let event = ZmxSessionsEvent::Finished {
                    host,
                    name: "dev".into(),
                    operation: ZmxOperation::DetachClient,
                    result: Err(CommandFailure {
                        status,
                        message: "no route to host".into(),
                    }),
                };
                toolbar.on_zmx_event(&event, ctx);
                // It is another tab's from here on.
                toolbar.on_zmx_event(&event, ctx);
            });
            let told = std::mem::take(&mut *told.borrow_mut());
            let told: Vec<String> = told
                .iter()
                .map(|text| text.replace(['\u{2068}', '\u{2069}'], ""))
                .collect();
            assert_eq!(told, vec![text.to_string()]);
        }
        assert!(written.borrow().is_empty());
    })
}

#[test]
fn a_switch_of_a_client_that_is_gone_opens_a_new_tab() {
    use super::super::test_support::{record_pty_writes, terminal_with_open_session};
    use crate::workspace::ToastStackEvent;

    warpui::App::test((), |mut app| async move {
        crate::i18n::init(Some("en"));
        let terminal = terminal_with_open_session(&mut app);
        app.add_singleton_model(|_| ToastStack);
        let told = std::rc::Rc::new(std::cell::Cell::new(0));
        let tells = told.clone();
        app.update(|ctx| {
            ctx.subscribe_to_model(&ToastStack::handle(ctx), move |_, event, _| {
                if matches!(event, ToastStackEvent::AddEphemeralToast { .. }) {
                    tells.set(tells.get() + 1);
                }
            });
        });
        let toolbar = toolbar_of(&mut app, &terminal);
        let written = record_pty_writes(&mut app, &terminal);
        // The terminal still shows the session its client was in.
        terminal.update(&mut app, |view, _| {
            let mut model = view.model.lock();
            model.simulate_long_running_block("ssh web.example.com", "");
            model.process_bytes(
                "\x1b]1337;SetUserVar=zmx_session=ZGV2\x07\x1b]1337;SetUserVar=zmx_client=Nw==\x07",
            );
        });

        for (status, way, messages) in [
            // zmx has no such client.
            (Some(2), ZmxSwitchWay::NewTab, 0),
            // zmx knows no such request, and typing here is not safe.
            (Some(126), ZmxSwitchWay::NewTab, 0),
            // The host was not reached, or zmx failed otherwise.
            (Some(255), ZmxSwitchWay::Nothing, 1),
            (Some(1), ZmxSwitchWay::Nothing, 1),
            (None, ZmxSwitchWay::Nothing, 1),
        ] {
            told.set(0);
            let failure = CommandFailure {
                status,
                message: "error".into(),
            };
            let taken = toolbar.update(&mut app, |toolbar, ctx| {
                let host = toolbar.zmx_host(ctx).expect("the tab has a session");
                toolbar.on_switch_failed(&host, "api", &failure, ctx)
            });
            assert_eq!((taken, told.get()), (way, messages), "{status:?}");
        }
        assert!(written.borrow().is_empty());
        terminal.read(&app, |view, ctx| {
            assert_eq!(view.zmx_session().as_deref(), Some("dev"));
            assert!(view.input().as_ref(ctx).buffer_text(ctx).is_empty());
        });
    })
}

#[test]
fn a_failed_switch_is_over_for_the_tab() {
    use super::super::test_support::terminal_with_open_session;

    warpui::App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let toolbar = toolbar_of(&mut app, &terminal);
        toolbar.update(&mut app, |toolbar, ctx| {
            let host = toolbar.zmx_host(ctx).expect("the tab has a session");
            toolbar.zmx_switching = Some((host.clone(), "api".into()));
            let event = ZmxSessionsEvent::Finished {
                host,
                name: "api".into(),
                operation: ZmxOperation::Switch,
                result: Err(CommandFailure {
                    status: Some(2),
                    message: "error".into(),
                }),
            };
            toolbar.on_zmx_event(&event, ctx);
            assert_eq!(toolbar.zmx_switching, None);
            // Nothing is waited for in this terminal either.
            assert_eq!(toolbar.zmx_confirming, None);
        });
    })
}
