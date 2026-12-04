// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Answering ssh's questions: from the keychain where a saved secret fits, otherwise by
//! handing the question to the interface, and saving what the user asks to be remembered.

use std::collections::HashMap;

use sha2::{Digest, Sha256};

use super::askpass::{AskpassReply, AskpassRequest};
use super::document::{CredentialKind, ProfilesDocument, ResolvedProfile};
use super::prompts::{PasswordAnswer, PasswordPrompts, SshPrompt, asks_for_password, parse_prompt};
use crate::secrets::{SecretKind, SshSecretStore};

/// Where the keychain keeps a secret: the id it is stored under and its kind.
pub type SecretSlot = (String, SecretKind);

/// The slot of the password for logging in to `profile` as `user`: the shared credential's
/// when the profile uses one, the profile's own under its id, or, for an address typed into
/// quick connect, one named after the address.
pub fn password_slot(
    document: &ProfilesDocument,
    profile: &ResolvedProfile,
    user: &str,
) -> SecretSlot {
    if let Some(credential) = document.credential(&profile.settings.credential) {
        if credential.kind == CredentialKind::Password {
            return (credential.id.clone(), SecretKind::OneKeyPassword);
        }
    }
    if profile.id.is_empty() {
        let settings = &profile.settings;
        return (
            format!("ssh@{}:{}/{user}", settings.host, settings.port),
            SecretKind::Password,
        );
    }
    (profile.id.clone(), SecretKind::Password)
}

/// The slot of the passphrase of the private key at `path`, whichever profile uses the key.
pub fn passphrase_slot(path: &str) -> SecretSlot {
    let digest = Sha256::digest(path.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    (format!("key:{hex}"), SecretKind::Passphrase)
}

/// One connection attempt, as far as its questions are concerned.
#[derive(Clone, Debug, Default)]
pub struct Launch {
    /// The profile's name, for the dialogs.
    pub profile_name: String,
    pub password: Option<SecretSlot>,
    /// Where a passphrase saved before keys had slots of their own may still be: under the
    /// profile's id, or under the shared key credential's.
    pub legacy_passphrase: Option<SecretSlot>,
    /// The arguments its ssh is started with, by which ssh can be asked what it would do
    /// (`ssh -G`); empty when not known.
    pub ssh_args: Vec<String>,
    passwords: PasswordPrompts,
    passphrases: HashMap<String, PasswordPrompts>,
}

impl Launch {
    pub fn new(document: &ProfilesDocument, profile: &ResolvedProfile, user: &str) -> Self {
        let legacy_passphrase = match document.credential(&profile.settings.credential) {
            Some(credential) if credential.kind == CredentialKind::Key => {
                Some((credential.id.clone(), SecretKind::Passphrase))
            }
            _ if !profile.id.is_empty() => Some((profile.id.clone(), SecretKind::Passphrase)),
            _ => None,
        };
        Self {
            profile_name: profile.name.clone(),
            password: Some(password_slot(document, profile, user)),
            legacy_passphrase,
            ..Default::default()
        }
    }
}

/// A question the user has to answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub id: u64,
    pub token: String,
    /// The name of the profile being connected to; empty for an ssh ZapNG did not start.
    pub profile_name: String,
    pub prompt: SshPrompt,
    /// The saved secret to start the field with.
    pub prefill: Option<String>,
    /// Where the answer goes when the user asks for it to be remembered; `None` when the
    /// question has nothing worth saving.
    pub remember: Option<SecretSlot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Answered without the user.
    Reply(AskpassReply),
    Ask(Question),
}

pub struct Questions<S> {
    store: S,
    launches: HashMap<String, Launch>,
    next_id: u64,
}

impl<S: SshSecretStore> Questions<S> {
    pub fn new(store: S) -> Self {
        Self {
            store,
            launches: HashMap::new(),
            next_id: 1,
        }
    }

    /// Announces a connection attempt whose questions carry `token`.
    pub fn register(&mut self, token: &str, launch: Launch) {
        self.launches.insert(token.to_string(), launch);
    }

    /// The connection attempt whose questions carry `token`.
    pub fn launch(&self, token: &str) -> Option<&Launch> {
        self.launches.get(token)
    }

    pub fn unregister(&mut self, token: &str) {
        self.launches.remove(token);
    }

    fn saved(&self, slot: &SecretSlot) -> Option<String> {
        match self.store.get(&slot.0, slot.1) {
            Ok(secret) => secret.map(|secret| secret.as_str().to_string()),
            Err(error) => {
                log::warn!("ssh profiles: could not read a saved secret: {error}");
                None
            }
        }
    }

    /// Takes a question from ssh: answers it from the keychain, or makes it a question for
    /// the user.
    pub fn receive(&mut self, request: &AskpassRequest) -> Outcome {
        let prompt = parse_prompt(&request.prompt, request.kind == "confirm");
        let mut prefill = None;
        let mut remember = None;
        let mut profile_name = String::new();
        // A notice needs no answer.
        if request.kind == "none" {
            return Outcome::Reply(AskpassReply::Answer(String::new()));
        }
        let asks_password = match &prompt {
            SshPrompt::Password { .. } => true,
            SshPrompt::Other { text } => asks_for_password(text),
            _ => false,
        };
        let passphrase_key = match &prompt {
            SshPrompt::Passphrase { key } => Some(key.clone()),
            _ => None,
        };
        if let Some(mut launch) = self.launches.remove(&request.token) {
            profile_name = launch.profile_name.clone();
            let mut answer = None;
            if asks_password {
                if let Some(slot) = launch.password.clone() {
                    answer = Some(launch.passwords.next(self.saved(&slot)));
                    remember = Some(slot);
                }
            } else if let Some(key) = passphrase_key {
                let slot = passphrase_slot(&key);
                let saved = self.saved(&slot).or_else(|| {
                    launch
                        .legacy_passphrase
                        .as_ref()
                        .and_then(|legacy| self.saved(legacy))
                });
                answer = Some(launch.passphrases.entry(key).or_default().next(saved));
                remember = Some(slot);
            }
            self.launches.insert(request.token.clone(), launch);
            match answer {
                Some(PasswordAnswer::UseSaved(secret)) => {
                    return Outcome::Reply(AskpassReply::Answer(secret));
                }
                Some(PasswordAnswer::Ask { prefill: saved }) => prefill = saved,
                None => {}
            }
        } else if let Some(key) = passphrase_key {
            // An ssh ZapNG did not start may still use a key whose passphrase is saved.
            remember = Some(passphrase_slot(&key));
        }
        let id = self.next_id;
        self.next_id += 1;
        Outcome::Ask(Question {
            id,
            token: request.token.clone(),
            profile_name,
            prompt,
            prefill,
            remember,
        })
    }

    /// Saves the user's answer to `question` where it belongs, when asked to remember it.
    pub fn remember(&self, question: &Question, answer: &str) {
        let Some((id, kind)) = &question.remember else {
            return;
        };
        if let Err(error) = self.store.set(id, *kind, answer) {
            log::warn!("ssh profiles: could not save a secret: {error}");
        }
    }

    pub fn store(&self) -> &S {
        &self.store
    }
}

#[cfg(test)]
#[path = "questions_tests.rs"]
mod tests;
