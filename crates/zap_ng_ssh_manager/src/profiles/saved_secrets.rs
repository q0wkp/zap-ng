// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The secrets saved for the profiles, as a terminal offers them to be typed at a prompt it
//! did not expect: a password prompt of a program run in the session, or `su` asking for
//! root's password.

use std::collections::BTreeSet;

use zeroize::Zeroizing;

use super::document::{CredentialKind, ProfilesDocument};
use super::questions::{SecretSlot, key_passphrase_slot, password_slot};
use crate::secrets::{SecretKind, SshSecretStore};

/// What a saved secret answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedSecretKind {
    Password,
    Passphrase,
}

/// A saved secret, with what the user tells it from the others by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedSecret {
    /// The name of the shared credential or the profile, or the file name of the key.
    pub label: String,
    /// The user of a shared credential, the address of a profile, or the path of a key.
    pub detail: String,
    pub secret: Zeroizing<String>,
    pub kind: SavedSecretKind,
}

fn read(store: &dyn SshSecretStore, slot: &SecretSlot) -> Option<Zeroizing<String>> {
    match store.get(&slot.0, slot.1) {
        Ok(secret) => secret.filter(|secret| !secret.is_empty()),
        Err(error) => {
            log::warn!("ssh profiles: could not read a saved secret: {error}");
            None
        }
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}

/// The secrets `store` holds for `document`, in the order they are offered: the shared
/// credentials, then the passwords saved for single profiles, then the passphrases of the
/// private keys the profiles name. A credential, a profile or a key with nothing saved is
/// left out, and a key several profiles use is listed once.
pub fn saved_secrets(document: &ProfilesDocument, store: &dyn SshSecretStore) -> Vec<SavedSecret> {
    let mut secrets = Vec::new();
    // The ids of the keys' slots: two profiles may write the path of one key differently.
    let mut keys = BTreeSet::new();

    for credential in &document.credentials {
        match credential.kind {
            CredentialKind::Password => {
                let slot = (credential.id.clone(), SecretKind::OneKeyPassword);
                if let Some(secret) = read(store, &slot) {
                    secrets.push(SavedSecret {
                        label: credential.label.clone(),
                        detail: credential.username.clone(),
                        secret,
                        kind: SavedSecretKind::Password,
                    });
                }
            }
            CredentialKind::Key => {
                let slot = key_passphrase_slot(&credential.key_path);
                // A passphrase saved before keys had slots of their own is under the
                // credential's id.
                let secret = (!credential.key_path.is_empty())
                    .then(|| read(store, &slot))
                    .flatten()
                    .or_else(|| read(store, &(credential.id.clone(), SecretKind::Passphrase)));
                if let Some(secret) = secret {
                    keys.insert(slot.0);
                    secrets.push(SavedSecret {
                        label: credential.label.clone(),
                        detail: credential.key_path.clone(),
                        secret,
                        kind: SavedSecretKind::Passphrase,
                    });
                }
            }
        }
    }

    let resolved: Vec<_> = document
        .profiles
        .iter()
        .map(|profile| document.resolve(profile))
        .collect();

    for profile in &resolved {
        let settings = &profile.settings;
        let slot = password_slot(document, profile, &settings.user);
        // A profile that logs in with a shared credential has no password of its own.
        if slot.1 != SecretKind::Password {
            continue;
        }
        if let Some(secret) = read(store, &slot) {
            let address = if settings.user.is_empty() {
                format!("{}:{}", settings.host, settings.port)
            } else {
                format!("{}@{}:{}", settings.user, settings.host, settings.port)
            };
            secrets.push(SavedSecret {
                label: profile.name.clone(),
                detail: address,
                secret,
                kind: SavedSecretKind::Password,
            });
        }
    }

    for profile in &resolved {
        for path in &profile.settings.private_keys {
            let slot = key_passphrase_slot(path);
            if keys.contains(&slot.0) {
                continue;
            }
            let secret = read(store, &slot).or_else(|| {
                (!profile.id.is_empty())
                    .then(|| read(store, &(profile.id.clone(), SecretKind::Passphrase)))
                    .flatten()
            });
            if let Some(secret) = secret {
                keys.insert(slot.0);
                secrets.push(SavedSecret {
                    label: file_name(path).to_string(),
                    detail: path.clone(),
                    secret,
                    kind: SavedSecretKind::Passphrase,
                });
            }
        }
    }

    secrets
}

/// The slot of root's password on the host of the profile `profile_id`, typed when `su`
/// asks for it. A connection made from an address typed into quick connect has no profile
/// to keep one under.
pub fn root_password_slot(profile_id: &str) -> Option<SecretSlot> {
    (!profile_id.is_empty()).then(|| (profile_id.to_string(), SecretKind::RootPassword))
}

/// Root's password as `store` holds it for the profile `profile_id`: `None` where there is
/// no profile, nothing saved, or an empty password.
pub fn root_password(store: &dyn SshSecretStore, profile_id: &str) -> Option<Zeroizing<String>> {
    read(store, &root_password_slot(profile_id)?)
}

#[cfg(test)]
#[path = "saved_secrets_tests.rs"]
mod tests;
