// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: added a count of the secrets stored in the in-memory store, for tests, and updated the platform comment after dropping Windows; renamed the Warp and Zap names to ZapNG.

//! OS keychain 封装 — 用 `keyring` crate 跨平台。
//! macOS = Keychain / Linux = Secret Service。
//!
//! Account key 形如 `<node_uuid>:password` 或 `<node_uuid>:passphrase`,
//! 不依赖 host/username,**节点改名或改 host 不丢密码**。

use std::sync::mpsc;
use std::time::Duration;

use thiserror::Error;
use zeroize::Zeroizing;

const SERVICE: &str = "zap-ng.ssh";

/// How long [`delete_unasked`] waits for the keychain.
const DELETE_TIMEOUT: Duration = Duration::from_secs(5);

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
    /// The keychain would have asked the user first, where it was not to.
    #[error("the keychain is locked, or asks before it deletes")]
    WouldAsk,
    #[error("the keychain did not answer")]
    NoAnswer,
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

/// Copies the secret another application's keychain service holds under `account` to ZapNG's own
/// service, under the same account, and returns whether there was one. The other service's
/// entry is left as it is.
pub fn copy_secret(service: &str, account: &str) -> Result<bool, SshSecretStoreError> {
    let Some(secret) = read_account(service, account)? else {
        return Ok(false);
    };
    keyring::Entry::new(SERVICE, account)?.set_password(&secret)?;
    Ok(true)
}

/// The secret of `kind` another application's keychain service holds for the id `node_id`.
pub fn read_secret_of(
    service: &str,
    node_id: &str,
    kind: SecretKind,
) -> Result<Option<Zeroizing<String>>, SshSecretStoreError> {
    read_account(service, &account_key(node_id, kind))
}

fn read_account(
    service: &str,
    account: &str,
) -> Result<Option<Zeroizing<String>>, SshSecretStoreError> {
    match keyring::Entry::new(service, account)?.get_password() {
        Ok(secret) => Ok(Some(Zeroizing::new(secret))),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Deletes what ZapNG's own keychain service holds in `slots`, without reading it and without
/// the user being asked for anything: where the keychain is locked, or would ask first, this
/// fails, and so it does where the keychain takes too long. One that holds nothing in a slot is
/// no failure, nor is a computer on which nothing keeps secrets.
pub fn delete_unasked(slots: Vec<(String, SecretKind)>) -> Result<(), SshSecretStoreError> {
    if slots.is_empty() {
        return Ok(());
    }
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(delete_unasked_now(&slots));
    });
    receiver
        .recv_timeout(DELETE_TIMEOUT)
        .unwrap_or(Err(SshSecretStoreError::NoAnswer))
}

/// `keyring` would unlock a locked keychain, which waits for the user, so the secret service is
/// spoken to directly.
#[cfg(not(target_os = "macos"))]
fn delete_unasked_now(slots: &[(String, SecretKind)]) -> Result<(), SshSecretStoreError> {
    use std::collections::HashMap;

    use dbus_secret_service::{EncryptionType, Error, SecretService};

    const NO_SUCH_SERVICE: &str = "org.freedesktop.DBus.Error.ServiceUnknown";

    fn failed(error: Error) -> SshSecretStoreError {
        match error {
            Error::Locked | Error::Prompt => SshSecretStoreError::WouldAsk,
            error => SshSecretStoreError::Keyring(error.to_string()),
        }
    }

    // No secret goes over the session, so it needs no encryption. With no time for a prompt,
    // none is shown.
    let service = match SecretService::connect_with_max_prompt_timeout(EncryptionType::Plain, 0) {
        Ok(service) => service,
        // No program on this computer keeps secrets, so none was ever saved.
        Err(Error::Dbus(error)) if error.name() == Some(NO_SUCH_SERVICE) => return Ok(()),
        Err(error) => return Err(failed(error)),
    };
    // A locked collection may not say what is in it.
    match service.get_default_collection() {
        Ok(collection) if collection.is_locked().map_err(failed)? => {
            return Err(SshSecretStoreError::WouldAsk);
        }
        Ok(_) | Err(Error::NoResult) => {}
        Err(error) => return Err(failed(error)),
    }
    for (id, kind) in slots {
        let account = account_key(id, *kind);
        // The attributes `keyring` finds an entry by.
        let attributes = HashMap::from([
            ("service", SERVICE),
            ("username", account.as_str()),
            ("target", "default"),
        ]);
        let found = service.search_items(attributes).map_err(failed)?;
        if !found.locked.is_empty() {
            return Err(SshSecretStoreError::WouldAsk);
        }
        for item in found.unlocked {
            item.delete().map_err(failed)?;
        }
    }
    Ok(())
}

/// `keyring` reads an entry before it deletes it, for which macOS may ask, once an entry. This
/// reads none, and macOS is told not to ask while it runs.
#[cfg(target_os = "macos")]
fn delete_unasked_now(slots: &[(String, SecretKind)]) -> Result<(), SshSecretStoreError> {
    use security_framework::base::Error;
    use security_framework::os::macos::keychain::SecKeychain;
    use security_framework::passwords::delete_generic_password;

    const ITEM_NOT_FOUND: i32 = -25300;
    const INTERACTION_NOT_ALLOWED: i32 = -25308;

    fn failed(error: Error) -> SshSecretStoreError {
        match error.code() {
            INTERACTION_NOT_ALLOWED => SshSecretStoreError::WouldAsk,
            _ => SshSecretStoreError::Keyring(error.to_string()),
        }
    }

    let _no_questions = SecKeychain::disable_user_interaction().map_err(failed)?;
    for (id, kind) in slots {
        match delete_generic_password(SERVICE, &account_key(id, *kind)) {
            Ok(()) => {}
            Err(error) if error.code() == ITEM_NOT_FOUND => {}
            Err(error) => return Err(failed(error)),
        }
    }
    Ok(())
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
