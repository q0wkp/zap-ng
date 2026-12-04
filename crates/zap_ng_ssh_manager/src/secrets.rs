// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: added a count of the secrets stored in the in-memory store, for tests, and updated the platform comment after dropping Windows; renamed the Warp and Zap names to ZapNG.

//! OS keychain 封装 — 用 `keyring` crate 跨平台。
//! macOS = Keychain / Linux = Secret Service。
//!
//! Account key 形如 `<node_uuid>:password` 或 `<node_uuid>:passphrase`,
//! 不依赖 host/username,**节点改名或改 host 不丢密码**。

use thiserror::Error;
use zeroize::Zeroizing;

const SERVICE: &str = "zap-ng.ssh";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SecretKind {
    Password,
    Passphrase,
    RootPassword,
    OneKeyPassword,
}

impl SecretKind {
    fn suffix(&self) -> &'static str {
        match self {
            SecretKind::Password => "password",
            SecretKind::Passphrase => "passphrase",
            SecretKind::RootPassword => "root_password",
            SecretKind::OneKeyPassword => "onekey_password",
        }
    }
}

#[derive(Debug, Error)]
pub enum SshSecretStoreError {
    /// 平台没有可用的 keychain backend(常见于 Linux headless / WSL 无
    /// Secret Service)。UI 层应提示用户改用私钥。
    #[error("no keychain backend available on this platform")]
    NoBackend,
    #[error("keyring error: {0}")]
    Keyring(String),
}

impl From<keyring::Error> for SshSecretStoreError {
    fn from(e: keyring::Error) -> Self {
        match e {
            keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_) => {
                SshSecretStoreError::NoBackend
            }
            other => SshSecretStoreError::Keyring(other.to_string()),
        }
    }
}

/// 凭据存储抽象 — `KeychainSecretStore` 是默认实现,测试可用 mock。
pub trait SshSecretStore: Send + Sync {
    fn set(&self, node_id: &str, kind: SecretKind, secret: &str)
    -> Result<(), SshSecretStoreError>;

    fn get(
        &self,
        node_id: &str,
        kind: SecretKind,
    ) -> Result<Option<Zeroizing<String>>, SshSecretStoreError>;

    fn delete(&self, node_id: &str, kind: SecretKind) -> Result<(), SshSecretStoreError>;
}

#[derive(Default, Clone, Copy, Debug)]
pub struct KeychainSecretStore;

fn account_key(node_id: &str, kind: SecretKind) -> String {
    format!("{node_id}:{}", kind.suffix())
}

/// The keychain service the original Zap saved the SSH manager's secrets under.
pub const ZAP_SERVICE: &str = "zap.ssh";

const KINDS: [SecretKind; 4] = [
    SecretKind::Password,
    SecretKind::Passphrase,
    SecretKind::RootPassword,
    SecretKind::OneKeyPassword,
];

/// Copies the secrets another keychain service holds for `node_ids` to ZapNG's own service, and
/// returns how many there were. The other service's entries are left as they are.
pub fn copy_secrets_from_service<'a>(
    service: &str,
    node_ids: impl IntoIterator<Item = &'a str>,
) -> Result<usize, SshSecretStoreError> {
    let mut copied = 0;
    for node_id in node_ids {
        for kind in KINDS {
            let account = account_key(node_id, kind);
            match keyring::Entry::new(service, &account)?.get_password() {
                Ok(secret) => {
                    keyring::Entry::new(SERVICE, &account)?.set_password(&secret)?;
                    copied += 1;
                }
                Err(keyring::Error::NoEntry) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    Ok(copied)
}

/// Removes every secret saved for `node_ids` from ZapNG's own service, and returns how many
/// could not be removed.
pub fn delete_secrets<'a>(node_ids: impl IntoIterator<Item = &'a str>) -> usize {
    let mut failed = 0;
    for node_id in node_ids {
        for kind in KINDS {
            if KeychainSecretStore.delete(node_id, kind).is_err() {
                failed += 1;
            }
        }
    }
    failed
}

impl SshSecretStore for KeychainSecretStore {
    fn set(
        &self,
        node_id: &str,
        kind: SecretKind,
        secret: &str,
    ) -> Result<(), SshSecretStoreError> {
        let entry = keyring::Entry::new(SERVICE, &account_key(node_id, kind))?;
        entry.set_password(secret)?;
        Ok(())
    }

    fn get(
        &self,
        node_id: &str,
        kind: SecretKind,
    ) -> Result<Option<Zeroizing<String>>, SshSecretStoreError> {
        let entry = keyring::Entry::new(SERVICE, &account_key(node_id, kind))?;
        match entry.get_password() {
            Ok(s) => Ok(Some(Zeroizing::new(s))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn delete(&self, node_id: &str, kind: SecretKind) -> Result<(), SshSecretStoreError> {
        let entry = keyring::Entry::new(SERVICE, &account_key(node_id, kind))?;
        match entry.delete_credential() {
            Ok(()) => Ok(()),
            Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    //! 进程内的内存 mock,绕开 OS keychain — CI / 单测用。

    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    pub struct InMemorySecretStore {
        inner: Mutex<HashMap<String, String>>,
    }

    impl InMemorySecretStore {
        /// The number of secrets stored.
        pub fn count(&self) -> usize {
            self.inner.lock().unwrap().len()
        }
    }

    impl SshSecretStore for InMemorySecretStore {
        fn set(
            &self,
            node_id: &str,
            kind: SecretKind,
            secret: &str,
        ) -> Result<(), SshSecretStoreError> {
            self.inner
                .lock()
                .unwrap()
                .insert(account_key(node_id, kind), secret.to_string());
            Ok(())
        }

        fn get(
            &self,
            node_id: &str,
            kind: SecretKind,
        ) -> Result<Option<Zeroizing<String>>, SshSecretStoreError> {
            Ok(self
                .inner
                .lock()
                .unwrap()
                .get(&account_key(node_id, kind))
                .cloned()
                .map(Zeroizing::new))
        }

        fn delete(&self, node_id: &str, kind: SecretKind) -> Result<(), SshSecretStoreError> {
            self.inner
                .lock()
                .unwrap()
                .remove(&account_key(node_id, kind));
            Ok(())
        }
    }
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
