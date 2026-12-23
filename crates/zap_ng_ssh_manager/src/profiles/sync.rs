// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The SSH profiles as a section of the settings sync: the profiles with their groups,
//! defaults and options as one document, and the secrets the keychain holds for its
//! profiles, credentials and keys and the hosts' memory files, each of these encrypted with
//! the sync token.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use zap_ng_sync::{SyncDataProvider, SyncEngineError, crypto};

use super::document::ProfilesDocument;
use super::memory::{MemoryOwner, read_memory};
use super::questions::{SecretSlot, passphrase_slot};
use super::store::{ProfileStore, load_profiles, save_profiles, write_text};
use crate::secrets::{SecretKind, SshSecretStore};

/// The section's name in the synced file.
pub const SECTION_KEY: &str = "ssh_profiles";

#[derive(Debug, Serialize, Deserialize)]
struct SyncedSecret {
    owner: String,
    kind: String,
    value: String,
}

/// One host's memory file: whose it is ([`MemoryOwner::key`]) and its text, encrypted.
#[derive(Debug, Serialize, Deserialize)]
struct SyncedMemory {
    owner: String,
    value: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct SyncedProfiles {
    document: ProfilesDocument,
    #[serde(default)]
    secrets: Vec<SyncedSecret>,
    /// The memory files that are not empty. `None` in an upload that knew of no memories,
    /// which says nothing about them: a download of it leaves the local ones as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    memories: Option<Vec<SyncedMemory>>,
}

fn kind_name(kind: SecretKind) -> &'static str {
    match kind {
        SecretKind::Password => "password",
        SecretKind::Passphrase => "passphrase",
        SecretKind::RootPassword => "root_password",
        SecretKind::OneKeyPassword => "onekey_password",
    }
}

fn kind_named(name: &str) -> Option<SecretKind> {
    [
        SecretKind::Password,
        SecretKind::Passphrase,
        SecretKind::RootPassword,
        SecretKind::OneKeyPassword,
    ]
    .into_iter()
    .find(|kind| kind_name(*kind) == name)
}

/// The places the keychain may hold a secret of the profile `id` alone: its password, root
/// password and passphrase. The passphrase of a private key belongs to the key, and a shared
/// credential's secret to the credential, whichever profiles use them.
pub fn profile_secret_slots(id: &str) -> Vec<SecretSlot> {
    [
        SecretKind::Password,
        SecretKind::RootPassword,
        SecretKind::Passphrase,
    ]
    .into_iter()
    .map(|kind| (id.to_string(), kind))
    .collect()
}

/// Removes from `store` what it holds for the profile `id` alone. Returns the first failure;
/// the other secrets are removed all the same.
pub fn delete_profile_secrets(
    store: &dyn SshSecretStore,
    id: &str,
) -> Result<(), crate::secrets::SshSecretStoreError> {
    let mut result = Ok(());
    for (owner, kind) in profile_secret_slots(id) {
        if let Err(error) = store.delete(&owner, kind)
            && result.is_ok()
        {
            result = Err(error);
        }
    }
    result
}

/// Every place the keychain may hold a secret for `document`: each profile's password, root
/// password and passphrase, each shared credential's secret, and the passphrase of each
/// private key a profile, a group's defaults or the global defaults name.
pub fn secret_slots(document: &ProfilesDocument) -> Vec<SecretSlot> {
    let mut slots = Vec::new();
    let mut keys = BTreeSet::new();
    let mut note_keys = |paths: &Option<Vec<String>>| {
        keys.extend(paths.iter().flatten().cloned());
    };
    note_keys(&document.defaults.private_keys);
    for group in &document.groups {
        note_keys(&group.defaults.private_keys);
    }
    for profile in &document.profiles {
        note_keys(&profile.settings.private_keys);
        slots.extend(profile_secret_slots(&profile.id));
    }
    for credential in &document.credentials {
        slots.push((credential.id.clone(), SecretKind::OneKeyPassword));
        slots.push((credential.id.clone(), SecretKind::Passphrase));
        if !credential.key_path.is_empty() {
            keys.insert(credential.key_path.clone());
        }
    }
    slots.extend(keys.iter().map(|path| passphrase_slot(path)));
    slots
}

pub struct ProfilesSyncProvider<S> {
    path: PathBuf,
    store: S,
    /// Why an earlier version's profiles are not in `path` yet.
    not_converted: Option<String>,
}

impl<S> ProfilesSyncProvider<S> {
    /// Syncs the profiles directory at `path` and the secrets `store` holds for it.
    pub fn new(path: PathBuf, store: S) -> Self {
        Self {
            path,
            store,
            not_converted: None,
        }
    }

    /// The same, where the profiles of an earlier version could not be converted for the
    /// reason given, if there is one: until there is a profiles directory nothing is
    /// uploaded, since that would replace the synced profiles by none.
    pub fn with_not_converted(mut self, reason: Option<String>) -> Self {
        self.not_converted = reason;
        self
    }
}

fn provider_error(error: impl std::fmt::Display) -> SyncEngineError {
    SyncEngineError::Provider(error.to_string())
}

impl<S: SshSecretStore> SyncDataProvider for ProfilesSyncProvider<S> {
    fn section_key(&self) -> &str {
        SECTION_KEY
    }

    fn collect_data(&self, token: &str) -> Result<serde_json::Value, SyncEngineError> {
        if let Some(reason) = &self.not_converted
            && !self.path.exists()
        {
            return Err(provider_error(reason));
        }
        let document = load_profiles(&self.path).map_err(provider_error)?;
        let mut secrets = Vec::new();
        for (owner, kind) in secret_slots(&document) {
            // A keychain that cannot be read must not upload the profiles without their
            // secrets, which a later download would take for the profiles having none.
            let secret = self.store.get(&owner, kind).map_err(|error| {
                provider_error(format!(
                    "Failed to read the keychain: {error}. Unlock the keychain, then retry the upload."
                ))
            })?;
            let Some(secret) = secret.filter(|secret| !secret.is_empty()) else {
                continue;
            };
            secrets.push(SyncedSecret {
                owner,
                kind: kind_name(kind).to_string(),
                value: crypto::encrypt(token, &secret)
                    .map_err(|error| SyncEngineError::Crypto(error.to_string()))?,
            });
        }
        let (store, _) = ProfileStore::open(&self.path);
        let mut memories = Vec::new();
        for owner in store.memory_owners() {
            let Some(path) = store.memory_path_of(&owner) else {
                continue;
            };
            let text = read_memory(&path);
            if text.trim().is_empty() {
                continue;
            }
            memories.push(SyncedMemory {
                owner: owner.key(),
                value: crypto::encrypt(token, &text)
                    .map_err(|error| SyncEngineError::Crypto(error.to_string()))?,
            });
        }
        serde_json::to_value(SyncedProfiles {
            document,
            secrets,
            memories: Some(memories),
        })
        .map_err(provider_error)
    }

    fn apply_data(&self, token: &str, data: &serde_json::Value) -> Result<(), SyncEngineError> {
        let synced: SyncedProfiles =
            serde_json::from_value(data.clone()).map_err(provider_error)?;
        // Decrypt everything before anything is written, so that a wrong token changes nothing.
        let mut secrets = Vec::new();
        for secret in &synced.secrets {
            let Some(kind) = kind_named(&secret.kind) else {
                continue;
            };
            let value = crypto::decrypt(token, &secret.value)
                .map_err(|error| SyncEngineError::Crypto(error.to_string()))?;
            secrets.push((secret.owner.clone(), kind, value));
        }
        let memories = match &synced.memories {
            Some(memories) => {
                let mut texts = BTreeMap::new();
                for memory in memories {
                    let text = crypto::decrypt(token, &memory.value)
                        .map_err(|error| SyncEngineError::Crypto(error.to_string()))?;
                    texts.insert(MemoryOwner::from_key(&memory.owner), text.to_string());
                }
                Some(texts)
            }
            None => None,
        };
        // What the profiles here had and the downloaded ones no longer have is removed.
        let downloaded: BTreeSet<(String, &str)> = secrets
            .iter()
            .map(|(owner, kind, _)| (owner.clone(), kind_name(*kind)))
            .collect();
        let before = load_profiles(&self.path).unwrap_or_default();
        let mut slots = secret_slots(&before);
        slots.extend(secret_slots(&synced.document));
        for (owner, kind) in slots {
            if !downloaded.contains(&(owner.clone(), kind_name(kind))) {
                let _ = self.store.delete(&owner, kind);
            }
        }
        for (owner, kind, value) in &secrets {
            self.store
                .set(owner, *kind, value)
                .map_err(provider_error)?;
        }
        save_profiles(&self.path, &synced.document).map_err(provider_error)?;
        let Some(memories) = memories else {
            return Ok(());
        };
        // Every memory here becomes the downloaded one: written where there is one, removed
        // where there is none.
        let (store, _) = ProfileStore::open(&self.path);
        let mut owners: BTreeSet<MemoryOwner> = store.memory_owners().into_iter().collect();
        owners.extend(memories.keys().cloned());
        for owner in owners {
            // The memory of a profile the download does not have went with the profile.
            let Some(path) = store.memory_path_of(&owner) else {
                continue;
            };
            match memories.get(&owner) {
                Some(text) => write_text(&path, text).map_err(provider_error)?,
                None => {
                    if let Err(error) = std::fs::remove_file(&path)
                        && error.kind() != std::io::ErrorKind::NotFound
                    {
                        return Err(provider_error(error));
                    }
                    if matches!(owner, MemoryOwner::OpenSsh(_))
                        && let Some(directory) = path.parent()
                    {
                        let _ = std::fs::remove_dir(directory);
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
