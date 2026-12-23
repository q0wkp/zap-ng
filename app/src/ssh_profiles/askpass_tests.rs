// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use warpui::App;

use super::*;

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
