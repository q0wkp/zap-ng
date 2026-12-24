// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What the conversion of earlier configuration does with the passphrases of private keys: one
//! that comes with the hosts of Zap is kept for its key, and those that earlier versions kept
//! under the id of a profile or a shared credential are deleted.

use zeroize::Zeroizing;

use super::document::ProfilesDocument;
use super::questions::{KEY_SLOT_PREFIX, SecretSlot, key_passphrase_slot};
use crate::secrets::{SecretKind, SshSecretStore, SshSecretStoreError};

/// Keeps the passphrase that `read` finds for the private key at `key`, as a profile writes the
/// path, unless `store` holds one for that key already: then nothing is read. Returns whether
/// there is one now.
pub fn import_passphrase(
    store: &dyn SshSecretStore,
    key: &str,
    read: impl FnOnce() -> Result<Option<Zeroizing<String>>, SshSecretStoreError>,
) -> Result<bool, SshSecretStoreError> {
    if key.is_empty() {
        return Ok(false);
    }
    let (id, kind) = key_passphrase_slot(key);
    let is_passphrase = |secret: &Zeroizing<String>| !secret.is_empty();
    if store.get(&id, kind)?.as_ref().is_some_and(is_passphrase) {
        return Ok(true);
    }
    let Some(passphrase) = read()?.filter(is_passphrase) else {
        return Ok(false);
    };
    store.set(&id, kind, &passphrase)?;
    Ok(true)
}

/// Where earlier versions kept a passphrase for the profiles and shared credentials `ids`. An
/// id that reads as a key's own slot gives none.
pub fn old_passphrase_slots<'a>(ids: impl IntoIterator<Item = &'a str>) -> Vec<SecretSlot> {
    ids.into_iter()
        .filter(|id| !id.is_empty() && !id.starts_with(KEY_SLOT_PREFIX))
        .map(|id| (id.to_owned(), SecretKind::Passphrase))
        .collect()
}

/// The same for every profile and shared credential of `document`.
pub fn old_passphrase_slots_of(document: &ProfilesDocument) -> Vec<SecretSlot> {
    let profiles = document.profiles.iter().map(|profile| &profile.id);
    let credentials = document.credentials.iter().map(|credential| &credential.id);
    old_passphrase_slots(profiles.chain(credentials).map(String::as_str))
}

#[cfg(test)]
#[path = "passphrases_tests.rs"]
mod tests;
