// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Answering ssh's questions: from the keychain where a saved secret fits, otherwise by
//! handing the question to the interface, and saving what the user asks to be remembered.

use std::collections::HashMap;
use std::path::Path;

use sha2::{Digest, Sha256};

use super::askpass::{AskpassReply, AskpassRequest, NOTICE_KIND};
use super::command::{LoginUser, key_path, login_user};
use super::document::{CredentialKind, ProfilesDocument, ResolvedProfile};
use super::prompts::{
    PasswordAnswer, PasswordPrompts, SshPrompt, asked_user, asks_for_password, parse_notice,
    parse_prompt,
};
use super::settings::AuthMethod;
use super::typed::TypedSsh;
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
    if let Some(credential) = document.credential(&profile.settings.credential)
        && credential.kind == CredentialKind::Password
    {
        return (credential.id.clone(), SecretKind::OneKeyPassword);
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

/// A saved password for an ssh the user ran by hand, and the host of the profile it was
/// saved for, which ssh may name in its question in place of the typed one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedPassword {
    pub slot: SecretSlot,
    pub host: String,
}

/// The saved password for `typed`, an ssh the user ran by hand: that of the one
/// stored profile that logs in to the same host (by its address or its ssh alias, either
/// case) and port, as the same user, with a password. `None` when the command names no
/// user, or when no profile or more than one fits, so that a password never goes to
/// another host. `env` gives the environment variables a profile's user may name.
pub fn typed_password_slot(
    document: &ProfilesDocument,
    typed: &TypedSsh,
    env: impl Fn(&str) -> Option<String>,
) -> Option<TypedPassword> {
    let user = typed.user.as_deref()?;
    let port = typed.port.unwrap_or(22);
    let mut found = document.profiles.iter().filter_map(|profile| {
        let resolved = document.resolve(profile);
        let settings = &resolved.settings;
        let credential = document.credential(&settings.credential);
        let by_password = match credential {
            Some(credential) => credential.kind == CredentialKind::Password,
            None => matches!(settings.auth, AuthMethod::Auto | AuthMethod::Password),
        };
        let login = match credential.filter(|credential| !credential.username.is_empty()) {
            Some(credential) => Some(credential.username.clone()),
            None => match login_user(&settings.user, &env) {
                LoginUser::Named(name) => Some(name),
                LoginUser::Ask => None,
            },
        };
        let same_host = settings.host.eq_ignore_ascii_case(&typed.host)
            || resolved
                .openssh_alias
                .as_deref()
                .is_some_and(|alias| alias.eq_ignore_ascii_case(&typed.host));
        let fits = by_password && same_host && settings.port == port;
        (fits && login.as_deref() == Some(user)).then(|| TypedPassword {
            slot: password_slot(document, &resolved, user),
            host: settings.host.clone(),
        })
    });
    let slot = found.next()?;
    found.next().is_none().then_some(slot)
}

/// What the id of a private key's slot begins with.
pub(super) const KEY_SLOT_PREFIX: &str = "key:";

/// The slot of the passphrase of the private key at `path`, as ssh names it in its question,
/// whichever profile uses the key.
pub fn passphrase_slot(path: &str) -> SecretSlot {
    let digest = Sha256::digest(path.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    (format!("{KEY_SLOT_PREFIX}{hex}"), SecretKind::Passphrase)
}

/// The slot of the passphrase of the private key a profile or a shared credential names as
/// `key`: the one ssh's question about that key leads to.
pub fn key_passphrase_slot(key: &str) -> SecretSlot {
    passphrase_slot(&path_in_question(key, dirs::home_dir().as_deref()))
}

/// The path by which ssh, given `key` with `-i`, asks for its passphrase: `home` takes the
/// place of a leading `~`, and anything else stays as it is written, a relative path too.
/// The tokens of `IdentityFile` (`%d`, `%u`) are none in `-i`: ssh leaves such a key out.
fn path_in_question(key: &str, home: Option<&Path>) -> String {
    let path = key_path(key);
    match (path.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home
            .join(rest.trim_start_matches('/'))
            .to_string_lossy()
            .into_owned(),
        _ => path.to_string(),
    }
}

/// One connection attempt, as far as its questions are concerned.
#[derive(Clone, Debug, Default)]
pub struct Launch {
    /// The profile's name, for the dialogs.
    pub profile_name: String,
    pub password: Option<SecretSlot>,
    /// The arguments its ssh is started with, by which ssh can be asked what it would do
    /// (`ssh -G`); empty when not known.
    pub ssh_args: Vec<String>,
    /// The password's slot is named after the address, and who logs in there is left to
    /// ssh: its question says it, and the slot is that user's.
    user_from_ssh: bool,
    passwords: PasswordPrompts,
    passphrases: HashMap<String, PasswordPrompts>,
}

impl Launch {
    pub fn new(document: &ProfilesDocument, profile: &ResolvedProfile, user: &str) -> Self {
        Self {
            profile_name: profile.name.clone(),
            password: Some(password_slot(document, profile, user)),
            user_from_ssh: profile.id.is_empty() && user.is_empty(),
            ..Default::default()
        }
    }

    /// The slot of the password `prompt` asks for; `None` where it cannot be told whose
    /// password that is.
    fn slot_asked_for(&self, prompt: &SshPrompt) -> Option<SecretSlot> {
        let (id, kind) = self.password.clone()?;
        // A shared credential's password is the same whoever ssh logs in as.
        if !self.user_from_ssh || kind != SecretKind::Password {
            return Some((id, kind));
        }
        let user = asked_user(prompt)?;
        Some((format!("{id}{user}"), kind))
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
        let prompt = if request.kind == NOTICE_KIND {
            match parse_notice(&request.prompt) {
                Some(notice) => notice,
                // It asks nothing of the user.
                None => return Outcome::Reply(AskpassReply::Answer(String::new())),
            }
        } else {
            parse_prompt(&request.prompt, request.kind == "confirm")
        };
        let mut prefill = None;
        let mut remember = None;
        let mut profile_name = String::new();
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
                if let Some(slot) = launch.slot_asked_for(&prompt) {
                    answer = Some(launch.passwords.next(self.saved(&slot)));
                    remember = Some(slot);
                }
            } else if let Some(key) = passphrase_key {
                let slot = passphrase_slot(&key);
                let saved = self.saved(&slot);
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
