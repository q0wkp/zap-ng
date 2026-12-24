// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use instant::Instant;
use warpui::App;
use warpui::r#async::Timer;
use zap_ng_ssh_manager::profiles::askpass::NOTICE_KIND;

use super::*;

/// Connects to the model's socket and asks as ssh's askpass process does: the stream is the
/// process, which has ended once it is dropped.
fn askpass_process(app: &mut App, kind: &str, prompt: &str) -> UnixStream {
    let socket = app
        .read(SshAskpass::handle)
        .read(app, |askpass, _| askpass.socket.clone())
        .expect("the socket was made");
    let mut stream = UnixStream::connect(socket).unwrap();
    let request = AskpassRequest {
        token: "t".into(),
        kind: kind.into(),
        prompt: prompt.into(),
    };
    stream.write_all(&request.encode()).unwrap();
    stream
}

/// Waits until as many questions wait for the user as `count` says.
async fn wait_for_pending(app: &mut App, count: usize) {
    let askpass = app.read(SshAskpass::handle);
    let started = Instant::now();
    while askpass.read(app, |askpass, _| askpass.pending.len()) != count {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "expected {count} waiting questions"
        );
        Timer::after(Duration::from_millis(10)).await;
    }
}

const TOUCH: &str = "Confirm user presence for key ED25519-SK SHA256:78+Susu2PAWN5";

#[test]
fn a_request_to_touch_the_security_key_waits_until_ssh_ends_its_process() {
    App::test((), |mut app| async move {
        app.add_singleton_model(SshAskpass::new);
        let process = askpass_process(&mut app, NOTICE_KIND, TOUCH);
        wait_for_pending(&mut app, 1).await;
        app.read(SshAskpass::handle).read(&app, |askpass, _| {
            assert!(matches!(
                askpass.first_pending().map(|question| &question.prompt),
                Some(SshPrompt::SecurityKeyTouch { .. })
            ));
        });

        // The key was touched: ssh ends the process.
        drop(process);

        wait_for_pending(&mut app, 0).await;
    });
}

#[test]
fn a_question_goes_away_with_the_ssh_that_asked_it() {
    App::test((), |mut app| async move {
        app.add_singleton_model(SshAskpass::new);
        let mut process = askpass_process(&mut app, "", "root@web.lan's password: ");
        wait_for_pending(&mut app, 1).await;

        let askpass = app.read(SshAskpass::handle);
        askpass.update(&mut app, |askpass, ctx| askpass.end_launch("other", ctx));
        wait_for_pending(&mut app, 1).await;
        askpass.update(&mut app, |askpass, ctx| askpass.end_launch("t", ctx));

        wait_for_pending(&mut app, 0).await;
        // The process, which outlives its ssh, is told to end.
        let mut reply = Vec::new();
        std::io::Read::read_to_end(&mut process, &mut reply).unwrap();
        assert_eq!(AskpassReply::decode(&reply), AskpassReply::Cancelled);
    });
}

#[test]
fn quitting_removes_the_socket_directory() {
    App::test((), |mut app| async move {
        app.add_singleton_model(SshAskpass::new);
        let askpass = app.read(SshAskpass::handle);
        let socket = askpass.read(&app, |askpass, _| {
            askpass.socket.clone().expect("the socket was made")
        });
        let directory = socket.parent().expect("a socket in a directory");
        assert!(socket.exists());

        askpass.update(&mut app, |askpass, _| askpass.remove_socket_for_quit());

        assert!(!directory.exists());
        askpass.update(&mut app, |askpass, _| {
            assert!(askpass.socket.is_none());
            // No connection is pointed at a socket that is gone.
            assert!(askpass.start_launch(Launch::default()).is_empty());
        });
    });
}
