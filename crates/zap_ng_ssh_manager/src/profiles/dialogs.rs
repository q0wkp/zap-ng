// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What the dialog for one of ssh's questions consists of and what each of its buttons
//! answers, apart from how it is drawn.

use std::sync::LazyLock;

use regex::Regex;

use super::prompts::{ChangedHostKey, SshPrompt};
use super::questions::Question;

/// Whether the "Remember" box of a dialog starts ticked: it does not, as in Tabby.
pub const REMEMBER_BY_DEFAULT: bool = false;

/// The field a dialog has for the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptInput {
    /// No field: the dialog is answered with its buttons.
    None,
    /// A field that hides what is typed.
    Masked,
    /// A field that shows what is typed.
    Plain,
}

/// Whether the answer to a server's own question may be shown while it is typed. ssh does
/// not pass on whether the server asked for the answer to be echoed, so the question's
/// wording decides: only one that asks who is logging in, and names no secret, is shown.
pub fn echoes_answer(text: &str) -> bool {
    let text = text.to_lowercase();
    let asks_who = ["username", "user name", "login name", "login:", "login as"]
        .iter()
        .any(|word| text.contains(word));
    let names_secret = [
        "password",
        "passphrase",
        "passcode",
        "code",
        "token",
        "pin",
        "secret",
        "otp",
    ]
    .iter()
    .any(|word| text.contains(word));
    asks_who && !names_secret
}

/// The field of the dialog for `prompt`.
pub fn prompt_input(prompt: &SshPrompt) -> PromptInput {
    match prompt {
        SshPrompt::HostKey { .. }
        | SshPrompt::Confirm { .. }
        | SshPrompt::SecurityKeyTouch { .. } => PromptInput::None,
        SshPrompt::Password { .. } | SshPrompt::Passphrase { .. } => PromptInput::Masked,
        SshPrompt::Other { text } if echoes_answer(text) => PromptInput::Plain,
        SshPrompt::Other { .. } => PromptInput::Masked,
    }
}

/// Whether the dialog for `question` offers to remember the answer.
pub fn offers_remember(question: &Question) -> bool {
    question.remember.is_some() && prompt_input(&question.prompt) != PromptInput::None
}

/// Whether `question` is asked because the saved secret was tried and not accepted: the
/// field then starts with that secret.
pub fn saved_secret_was_rejected(question: &Question) -> bool {
    question.prefill.is_some()
}

/// What the user chose in a dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptChoice {
    /// Host key: trust the key from now on.
    AcceptAndRemember,
    /// Host key: trust the key for this connection only.
    AcceptOnce,
    /// A yes-or-no question: yes.
    Yes,
    /// The text typed into the field.
    Submit(String),
    /// Disconnect, Cancel, No, Escape.
    Decline,
}

/// What a choice means for ssh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptAnswer {
    /// The answer handed to ssh; `None` declines the question.
    pub reply: Option<String>,
    /// Save the answer where the question says.
    pub remember: bool,
    /// Take the host key out of the known hosts file again once ssh has recorded it.
    pub forget_host_key: bool,
}

/// The answer `choice` gives to `question`; `remember_ticked` is the state of the
/// dialog's "Remember" box.
pub fn prompt_answer(
    question: &Question,
    choice: &PromptChoice,
    remember_ticked: bool,
) -> PromptAnswer {
    let reply = |text: &str| PromptAnswer {
        reply: Some(text.to_string()),
        remember: false,
        forget_host_key: false,
    };
    let declined = PromptAnswer {
        reply: None,
        remember: false,
        forget_host_key: false,
    };
    match (prompt_input(&question.prompt), choice) {
        (_, PromptChoice::Decline) => declined,
        (PromptInput::None, PromptChoice::AcceptAndRemember | PromptChoice::Yes) => reply("yes"),
        (PromptInput::None, PromptChoice::AcceptOnce) => PromptAnswer {
            // ssh takes only `yes` for an answer, and records the key on it.
            forget_host_key: matches!(question.prompt, SshPrompt::HostKey { .. }),
            ..reply("yes")
        },
        // A dialog without a field has nothing to submit.
        (PromptInput::None, PromptChoice::Submit(_)) => declined,
        (_, PromptChoice::Submit(text)) => PromptAnswer {
            remember: remember_ticked && offers_remember(question),
            ..reply(text)
        },
        // A dialog with a field has no such buttons.
        (_, PromptChoice::AcceptAndRemember | PromptChoice::AcceptOnce | PromptChoice::Yes) => {
            declined
        }
    }
}

/// What the user chose about a host whose key is no longer the one known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangedHostKeyChoice {
    /// Trust the new key from now on.
    AcceptAndRemember,
    /// Trust the new key for the next connection only.
    AcceptOnce,
    /// Leave the known key as it is and stay disconnected. Escape means this too.
    Disconnect,
}

impl ChangedHostKeyChoice {
    /// Whether the key known so far is taken out of the known hosts file: ssh connects to
    /// the host again only without it.
    pub fn forgets_known_key(self) -> bool {
        self != ChangedHostKeyChoice::Disconnect
    }

    /// How the question ssh then asks about the new key, on the connection made next, is
    /// answered for the user, who has decided already; `None` when no connection follows.
    pub fn answer_for_new_key(self) -> Option<PromptChoice> {
        match self {
            ChangedHostKeyChoice::AcceptAndRemember => Some(PromptChoice::AcceptAndRemember),
            ChangedHostKeyChoice::AcceptOnce => Some(PromptChoice::AcceptOnce),
            ChangedHostKeyChoice::Disconnect => None,
        }
    }
}

/// Whether `prompt` is ssh asking about the very key the user accepted for `changed`: the
/// same fingerprint, whatever name ssh gives the host this time.
pub fn asks_about_accepted_key(changed: &ChangedHostKey, prompt: &SshPrompt) -> bool {
    match prompt {
        SshPrompt::HostKey { fingerprint, .. } => {
            !fingerprint.is_empty() && *fingerprint == changed.fingerprint
        }
        _ => false,
    }
}

static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"https?://[^\s<>"']+"#).expect("a valid pattern"));

/// The web addresses in a server's text, in order, each without the punctuation that ends
/// the sentence around it.
pub fn links_in(text: &str) -> Vec<String> {
    LINK.find_iter(text)
        .map(|found| {
            found
                .as_str()
                .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}'])
                .to_string()
        })
        .filter(|link| link.contains("://") && !link.ends_with("://"))
        .collect()
}

#[cfg(test)]
#[path = "dialogs_tests.rs"]
mod tests;
