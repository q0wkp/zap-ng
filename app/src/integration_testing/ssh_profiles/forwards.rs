// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The steps that type an `ssh -N` that only forwards a port into the local shell, to the
//! sshd of [`super::start_local_sshd`]: the program runs the forward itself, the terminal
//! shows its block and no running command, the port carries the sshd's greeting, the forward
//! outlives its tab, a forward to a port that is taken fails with ssh's error, and the port
//! forwarding panel lists both.

use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use warpui::integration::TestStep;
use warpui::{async_assert, App, SingletonEntity};
use zap_ng_ssh_manager::profiles::ForwardStatus;

use super::step::{act, first_view, press, shot, workspace};
use super::typed::{free_port, print_logs, sshd_port, typed_command};
use crate::integration_testing::terminal::wait_until_bootstrapped_single_pane_for_tab;
use crate::ssh_profiles::port_forward_block::PortForwardBlock;
use crate::ssh_profiles::port_forward_widgets::PortForwardAction;
use crate::ssh_profiles::port_forwards_view::PortForwardsPanel;
use crate::ssh_profiles::PortForwards;
use crate::terminal::TerminalView;
use crate::workspace::WorkspaceAction;

/// The statuses of the program's forwards, in their order.
fn statuses(app: &mut App) -> Vec<ForwardStatus> {
    app.read(|ctx| {
        PortForwards::as_ref(ctx)
            .entries()
            .iter()
            .map(|entry| entry.status.clone())
            .collect()
    })
}

/// What a connection to `port` on this computer reads first, within two seconds.
fn greeting(port: u16) -> String {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else {
        return String::new();
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buffer = [0u8; 64];
    let read = stream.read(&mut buffer).unwrap_or(0);
    String::from_utf8_lossy(&buffer[..read]).to_string()
}

/// Types `line` into the terminal of the active tab.
fn type_line(line: String) -> Vec<TestStep> {
    vec![
        TestStep::new("Focus the terminal").with_action(|app, window_id, _| {
            if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                terminal.update(app, |_, ctx| ctx.focus_self());
            }
        }),
        TestStep::new(&format!("Type '{line}'"))
            .with_input_string(&line, None)
            .set_post_step_pause(Duration::from_millis(300)),
        press(&["enter"]),
    ]
}

pub fn app_forward_steps(tag: &str) -> Vec<TestStep> {
    let port = free_port();
    let forward = format!("-N -L 127.0.0.1:{port}:127.0.0.1:{} ", sshd_port());
    // A port something else holds, for the forward that is to fail.
    let taken = TcpListener::bind("127.0.0.1:0").expect("a port to hold");
    let taken_port = taken.local_addr().expect("its address").port();
    // Held for the rest of the run.
    Box::leak(Box::new(taken));
    let failing = format!("-N -L 127.0.0.1:{taken_port}:127.0.0.1:{} ", sshd_port());

    let mut steps = vec![wait_until_bootstrapped_single_pane_for_tab(0)];
    steps.extend(type_line(typed_command(&forward, "")));
    steps.extend([
        TestStep::new("Wait for the forward to stand")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the program forwards the port", |app, _| {
                let seen = statuses(app);
                async_assert!(
                    seen == [ForwardStatus::Up],
                    "Expected one forward, up, found {seen:?}"
                )
            })
            .add_named_assertion("the terminal shows the block", |app, window_id| {
                async_assert!(
                    first_view::<PortForwardBlock>(app, window_id).is_some(),
                    "Expected the forward's block in the terminal"
                )
            })
            .add_named_assertion("the shell runs nothing", |app, window_id| {
                let running = first_view::<TerminalView>(app, window_id)
                    .map(|terminal| app.read(|ctx| terminal.as_ref(ctx).runs_command()));
                async_assert!(
                    running == Some(false),
                    "Expected no running command, found {running:?}"
                )
            })
            .add_named_assertion("the port leads to the sshd", move |_, _| {
                let seen = greeting(port);
                async_assert!(
                    seen.starts_with("SSH-"),
                    "Expected the sshd's greeting through the port, read {seen:?}"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, "forwards-01-block-up"),
        TestStep::new("Open the forward's block")
            .with_action(|app, window_id, _| {
                let id = app.read(|ctx| {
                    PortForwards::as_ref(ctx)
                        .entries()
                        .first()
                        .map(|entry| entry.id().to_string())
                });
                if let (Some(block), Some(id)) =
                    (first_view::<PortForwardBlock>(app, window_id), id)
                {
                    block.update(app, |block, ctx| {
                        use warpui::TypedActionView;
                        block.handle_action(&PortForwardAction::ToggleDetails(id), ctx)
                    });
                }
            })
            .set_post_step_pause(Duration::from_millis(500)),
        shot(tag, "forwards-02-block-open"),
    ]);
    steps.extend(type_line(typed_command(&failing, "")));
    steps.extend([
        TestStep::new("Wait for the forward to a taken port to fail")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("ssh's error is kept", |app, _| {
                let seen = statuses(app);
                let failed = matches!(
                    seen.get(1),
                    Some(ForwardStatus::Failed { error }) if error.contains("Address already in use")
                );
                async_assert!(
                    failed && seen.first() == Some(&ForwardStatus::Up),
                    "Expected the second forward to fail on the taken port, found {seen:?}"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, "forwards-03-block-failed"),
        workspace("Open a second tab", WorkspaceAction::AddDefaultTab),
        workspace("Close the first tab", WorkspaceAction::CloseTab(0)),
        TestStep::new("The forward outlives its tab")
            .set_timeout(Duration::from_secs(10))
            .add_named_assertion("still up after the tab closed", move |app, _| {
                let seen = statuses(app);
                let greeting = greeting(port);
                async_assert!(
                    seen.first() == Some(&ForwardStatus::Up) && greeting.starts_with("SSH-"),
                    "Expected the forward to stand, found {seen:?}, read {greeting:?}"
                )
            }),
        workspace(
            "Open the port forwarding panel",
            WorkspaceAction::TogglePortForwards,
        ),
        TestStep::new("The panel is there")
            .set_timeout(Duration::from_secs(10))
            .add_named_assertion("the panel shows", |app, window_id| {
                async_assert!(
                    first_view::<PortForwardsPanel>(app, window_id).is_some(),
                    "Expected the port forwarding panel"
                )
            }),
        TestStep::new("Open both forwards' details")
            .with_action(|app, window_id, _| {
                let ids: Vec<String> = app.read(|ctx| {
                    PortForwards::as_ref(ctx)
                        .entries()
                        .iter()
                        .map(|entry| entry.id().to_string())
                        .collect()
                });
                if let Some(panel) = first_view::<PortForwardsPanel>(app, window_id) {
                    for id in ids {
                        panel.update(app, |panel, ctx| {
                            use warpui::TypedActionView;
                            panel.handle_action(&PortForwardAction::ToggleDetails(id), ctx)
                        });
                    }
                }
            })
            .set_post_step_pause(Duration::from_millis(500)),
        shot(tag, "forwards-04-panel"),
        act::<PortForwardsPanel>(
            "Open the new forward form",
            PortForwardAction::ToggleNewForward,
        ),
        shot(tag, "forwards-05-panel-new"),
        act::<PortForwardsPanel>("Close the form", PortForwardAction::ToggleNewForward),
        TestStep::new("Stop the forward from the panel").with_action(|app, window_id, _| {
            let id = app.read(|ctx| {
                PortForwards::as_ref(ctx)
                    .entries()
                    .first()
                    .map(|entry| entry.id().to_string())
            });
            if let (Some(panel), Some(id)) = (first_view::<PortForwardsPanel>(app, window_id), id) {
                panel.update(app, |panel, ctx| {
                    use warpui::TypedActionView;
                    panel.handle_action(&PortForwardAction::Stop(id), ctx)
                });
            }
        }),
        TestStep::new("The stopped forward lets its port go")
            .set_timeout(Duration::from_secs(10))
            .add_named_assertion("stopped, and the port is free", move |app, _| {
                let seen = statuses(app);
                let free = TcpListener::bind(("127.0.0.1", port)).is_ok();
                async_assert!(
                    seen.first() == Some(&ForwardStatus::Stopped) && free,
                    "Expected the forward stopped and its port free, found {seen:?}, free {free}"
                )
            })
            .set_post_step_pause(Duration::from_millis(500)),
        shot(tag, "forwards-06-panel-stopped"),
    ]);
    steps
}
