// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! A secret store in memory, for tests that must not touch the keychain: the unit tests and
//! the integration tests, which run the whole app.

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
