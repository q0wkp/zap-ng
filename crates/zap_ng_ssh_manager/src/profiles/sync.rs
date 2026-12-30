// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The SSH profiles as a section of the settings sync: the profiles with their groups,
//! defaults and options as one document, and the secrets the keychain holds for its
//! profiles, credentials and keys and the hosts' memory files, each of these encrypted with
//! the sync token.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zap_ng_sync::{SyncDataProvider, SyncEngineError, crypto};
use zeroize::Zeroizing;

use super::command::key_path;
use super::document::ProfilesDocument;
use super::memory::{MemoryOwner, read_memory};
use super::passphrases::{old_passphrase_slots, old_passphrase_slots_of};
use super::questions::{SecretSlot, key_passphrase_slot};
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

/// The places the keychain may hold a secret of the profile `id` alone: its password and root
/// password. The passphrase of a private key belongs to the key, and a shared credential's
/// secret to the credential, whichever profiles use them.
pub fn profile_secret_slots(id: &str) -> Vec<SecretSlot> {
    [SecretKind::Password, SecretKind::RootPassword]
        .into_iter()
        .map(|kind| (id.to_string(), kind))
        .collect()
}

/// Removes from `store` what it holds for the profile `id` alone, a passphrase that an earlier
/// version kept under the id included. Returns the first failure; the other secrets are removed
/// all the same.
pub fn delete_profile_secrets(
    store: &dyn SshSecretStore,
    id: &str,
) -> Result<(), crate::secrets::SshSecretStoreError> {
    let mut result = Ok(());
    let slots = profile_secret_slots(id);
    for (owner, kind) in slots.into_iter().chain(old_passphrase_slots([id])) {
        if let Err(error) = store.delete(&owner, kind)
            && result.is_ok()
        {
            result = Err(error);
        }
    }
    result
}

/// The private keys a profile, a group's defaults, the global defaults or a shared credential
/// of `document` names, as they are written there.
fn private_keys(document: &ProfilesDocument) -> BTreeSet<&str> {
    let groups = document.groups.iter().map(|group| &group.defaults);
    let profiles = document.profiles.iter().map(|profile| &profile.settings);
    std::iter::once(&document.defaults)
        .chain(groups)
        .chain(profiles)
        .flat_map(|settings| settings.private_keys.iter().flatten())
        .chain(
            document
                .credentials
                .iter()
                .map(|credential| &credential.key_path),
        )
        .map(String::as_str)
        .filter(|key| !key.is_empty())
        .collect()
}

/// Every place the keychain may hold a secret for `document`: each profile's password and root
/// password, each shared credential's password, and the passphrase of each private key named
/// in it.
pub fn secret_slots(document: &ProfilesDocument) -> Vec<SecretSlot> {
    let mut slots = Vec::new();
    for profile in &document.profiles {
        slots.extend(profile_secret_slots(&profile.id));
    }
    for credential in &document.credentials {
        slots.push((credential.id.clone(), SecretKind::OneKeyPassword));
    }
    for key in private_keys(document) {
        let slot = key_passphrase_slot(key);
        if !slots.contains(&slot) {
            slots.push(slot);
        }
    }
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

/// What is synced, as it is here.
struct LocalProfiles {
    document: ProfilesDocument,
    secrets: Vec<(String, SecretKind, Zeroizing<String>)>,
    /// The memory files that are not empty, by [`MemoryOwner::key`].
    memories: BTreeMap<String, String>,
}

impl<S: SshSecretStore> ProfilesSyncProvider<S> {
    fn read(&self) -> Result<LocalProfiles, SyncEngineError> {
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
            if let Some(secret) = secret.filter(|secret| !secret.is_empty()) {
                secrets.push((owner, kind, secret));
            }
        }
        let (store, _) = ProfileStore::open(&self.path);
        let mut memories = BTreeMap::new();
        for owner in store.memory_owners() {
            let Some(path) = store.memory_path_of(&owner) else {
                continue;
            };
            let text = read_memory(&path);
            if !text.trim().is_empty() {
                memories.insert(owner.key(), text);
            }
        }
        Ok(LocalProfiles {
            document,
            secrets,
            memories,
        })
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
        let local = self.read()?;
        let encrypt = |text: &str| {
            crypto::encrypt(token, text).map_err(|error| SyncEngineError::Crypto(error.to_string()))
        };
        let mut secrets = Vec::new();
        for (owner, kind, secret) in local.secrets {
            secrets.push(SyncedSecret {
                owner,
                kind: kind_name(kind).to_string(),
                value: encrypt(&secret)?,
            });
        }
        let mut memories = Vec::new();
        for (owner, text) in local.memories {
            memories.push(SyncedMemory {
                owner,
                value: encrypt(&text)?,
            });
        }
        serde_json::to_value(SyncedProfiles {
            document: local.document,
            secrets,
            memories: Some(memories),
        })
        .map_err(provider_error)
    }

    fn fingerprint(&self, token: &str) -> Result<Option<String>, SyncEngineError> {
        let local = self.read()?;
        if local.document == ProfilesDocument::default() && local.memories.is_empty() {
            return Ok(None);
        }
        // The fingerprint is kept outside the keychain, so it starts with the token: nobody without it can
        // try passwords against it. A new token also makes the secrets upload again, encrypted with it.
        let mut hash = Sha256::new();
        hash.update(Sha256::digest(token.as_bytes()));
        let mut add = |part: &[u8]| {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part);
        };
        add(&serde_json::to_vec(&local.document).map_err(provider_error)?);
        for (owner, kind, secret) in &local.secrets {
            add(owner.as_bytes());
            add(kind_name(*kind).as_bytes());
            add(secret.as_bytes());
        }
        for (owner, text) in &local.memories {
            add(owner.as_bytes());
            add(text.as_bytes());
        }
        Ok(Some(
            hash.finalize()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        ))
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
        let here = secret_slots(&synced.document);
        // The slot of a key under `~` follows from the home directory. A machine with another
        // one uploads the passphrase under a slot of its own, so that the upload never says
        // that a key named here has none.
        let under_home: Vec<SecretSlot> = private_keys(&synced.document)
            .into_iter()
            .filter(|key| key_path(key).starts_with("~/"))
            .map(key_passphrase_slot)
            .collect();
        for slot in secret_slots(&before).iter().chain(&here) {
            let (owner, kind) = slot;
            if !downloaded.contains(&(owner.clone(), kind_name(*kind)))
                && !under_home.contains(slot)
            {
                let _ = self.store.delete(owner, *kind);
            }
        }
        // A passphrase an earlier version kept under the id of a profile that goes now would
        // be out of the migration's reach. It goes also when such a version uploaded one.
        for (owner, kind) in old_passphrase_slots_of(&before) {
            let _ = self.store.delete(&owner, kind);
        }
        for (owner, kind, value) in &secrets {
            // Nothing here would read or remove a secret kept anywhere else, such as a
            // passphrase under the id of a profile, as earlier versions upload it.
            if !here.contains(&(owner.clone(), *kind)) {
                continue;
            }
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
