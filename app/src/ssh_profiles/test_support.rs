// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! A secret store in memory, for tests that must not touch the keychain: the unit tests and
//! the integration tests, which run the whole app. For the unit tests, also a terminal with
//! an open SSH session and a record of what is written into it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use zap_ng_ssh_manager::{SecretKind, SshSecretStore, SshSecretStoreError};
use zeroize::Zeroizing;

/// Clones share their secrets, so a test keeps one and gives the model the other.
#[derive(Clone, Default)]
pub struct MemorySecretStore {
    secrets: Arc<Mutex<HashMap<(String, &'static str), String>>>,
}

fn kind_name(kind: SecretKind) -> &'static str {
    match kind {
        SecretKind::Password => "password",
        SecretKind::Passphrase => "passphrase",
        SecretKind::RootPassword => "root_password",
        SecretKind::OneKeyPassword => "onekey_password",
    }
}

impl MemorySecretStore {
    /// The number of secrets stored.
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.secrets.lock().unwrap().len()
    }
}

impl SshSecretStore for MemorySecretStore {
    fn set(
        &self,
        node_id: &str,
        kind: SecretKind,
        secret: &str,
    ) -> Result<(), SshSecretStoreError> {
        self.secrets
            .lock()
            .unwrap()
            .insert((node_id.to_string(), kind_name(kind)), secret.to_string());
        Ok(())
    }

    fn get(
        &self,
        node_id: &str,
        kind: SecretKind,
    ) -> Result<Option<Zeroizing<String>>, SshSecretStoreError> {
        Ok(self
            .secrets
            .lock()
            .unwrap()
            .get(&(node_id.to_string(), kind_name(kind)))
            .cloned()
            .map(Zeroizing::new))
    }

    fn delete(&self, node_id: &str, kind: SecretKind) -> Result<(), SshSecretStoreError> {
        self.secrets
            .lock()
            .unwrap()
            .remove(&(node_id.to_string(), kind_name(kind)));
        Ok(())
    }
}

/// A terminal in a window of its own that an SSH session is shown open in, launched as a
/// quick connect to a host: the session takes commands, and a tab can be opened for it
/// again, and it follows what the terminal tells. No ssh runs.
#[cfg(test)]
pub fn terminal_with_open_session(
    app: &mut warpui::App,
) -> warpui::ViewHandle<crate::terminal::TerminalView> {
    use warpui::SingletonEntity;
    use zap_ng_ssh_manager::profiles::{BackspaceMode, Profile, ProfileSettings, SessionSetup};

    use super::session::SshConnection;
    use super::{SshAskpass, SshProfileLaunch, SshProfiles, SshSessions, ZmxSessions};

    crate::test_util::terminal::initialize_app_for_terminal_view(app);
    app.add_singleton_model(|_| SshProfiles::mock());
    app.add_singleton_model(SshAskpass::new);
    app.add_singleton_model(SshSessions::new);
    app.add_singleton_model(ZmxSessions::new);
    let terminal = crate::test_util::terminal::add_window_with_terminal(app, None);
    let profile = Profile {
        name: "web".into(),
        settings: ProfileSettings {
            host: Some("web.example.com".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    let line = "ssh web.example.com".to_string();
    let connection = SshConnection {
        line: line.clone(),
        name: "web".into(),
        host: "web.example.com".into(),
        port: 22,
        user: None,
        control_path: "/nonexistent/zap-ng-test-socket".into(),
        shares_connection: false,
        title: None,
        setup: SessionSetup::default(),
        backspace: BackspaceMode::Backspace,
        forwards: Vec::new(),
        configured_args: None,
    };
    terminal.update(app, |view, _| {
        view.set_ssh_profile_launch(SshProfileLaunch::new(&profile, None, line));
    });
    SshSessions::handle(app).update(app, |sessions, ctx| {
        sessions.show_open_for_test(&terminal, connection, ctx);
        // As for a session that ssh started: what the terminal reports reaches the session.
        ctx.subscribe_to_view(&terminal, |sessions, terminal, event, ctx| {
            sessions.on_terminal_event(&terminal, event, ctx);
        });
    });
    terminal
}

/// Records what is written into `terminal` from here on.
#[cfg(test)]
pub fn record_pty_writes(
    app: &mut warpui::App,
    terminal: &warpui::ViewHandle<crate::terminal::TerminalView>,
) -> std::rc::Rc<std::cell::RefCell<Vec<Vec<u8>>>> {
    let written = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let writes = written.clone();
    app.update(|ctx| {
        ctx.subscribe_to_view(terminal, move |_, event, _| {
            if let crate::terminal::Event::WriteBytesToPty { bytes } = event {
                writes.borrow_mut().push(bytes.to_vec());
            }
        });
    });
    written
}
