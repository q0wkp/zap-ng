// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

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
            attach_is_a_block: true,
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
            attach_is_a_block: true,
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

        let way = toolbar.update(&mut app, |toolbar, ctx| toolbar.switch_zmx("api", ctx));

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

        let way = toolbar.update(&mut app, |toolbar, ctx| toolbar.switch_zmx("api", ctx));

        assert_eq!(way, ZmxSwitchWay::NewTab);
        assert!(
            written.borrow().is_empty(),
            "the click wrote into the terminal: {:?}",
            written.borrow()
        );
    })
}
