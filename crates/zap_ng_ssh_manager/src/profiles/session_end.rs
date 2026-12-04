// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! What becomes of a tab when its SSH session ends.

use super::settings::SessionEndBehavior;

const INPUT_TAIL_CHARS: usize = 32;

/// The last characters the user typed into the session, kept to tell whether the session
/// was ended on purpose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputTail {
    tail: String,
}

impl InputTail {
    pub fn push(&mut self, input: &str) {
        self.tail.push_str(input);
        let excess = self.tail.chars().count().saturating_sub(INPUT_TAIL_CHARS);
        if excess > 0 {
            self.tail = self.tail.chars().skip(excess).collect();
        }
    }

    /// Whether the last thing typed was ctrl-d or `exit` and return.
    pub fn ended_on_purpose(&self) -> bool {
        self.tail.ends_with('\x04') || self.tail.ends_with("exit\r")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEndAction {
    CloseTab,
    Reconnect,
    /// Keep the tab and connect again at the next key.
    OfferReconnect,
}

/// Decides it from the profile's setting, whether the user disconnected by the command for
/// it, and whether the session was ended on purpose from inside.
pub fn on_session_end(
    behavior: SessionEndBehavior,
    disconnected_by_hand: bool,
    ended_on_purpose: bool,
) -> SessionEndAction {
    if disconnected_by_hand {
        return SessionEndAction::OfferReconnect;
    }
    match behavior {
        SessionEndBehavior::Close => SessionEndAction::CloseTab,
        SessionEndBehavior::Reconnect => SessionEndAction::Reconnect,
        SessionEndBehavior::Keep => SessionEndAction::OfferReconnect,
        SessionEndBehavior::Auto if ended_on_purpose => SessionEndAction::CloseTab,
        SessionEndBehavior::Auto => SessionEndAction::OfferReconnect,
    }
}

/// What becomes of the tab when its ssh ends. A connection that never opened was refused or
/// failed: the tab stays with what ssh said and offers to connect again, whatever the
/// profile's setting, so that a host out of reach is not tried over and over and the reason
/// stays readable.
pub fn on_ssh_exit(
    was_open: bool,
    behavior: SessionEndBehavior,
    disconnected_by_hand: bool,
    ended_on_purpose: bool,
) -> SessionEndAction {
    if !was_open {
        return SessionEndAction::OfferReconnect;
    }
    on_session_end(behavior, disconnected_by_hand, ended_on_purpose)
}

#[cfg(test)]
#[path = "session_end_tests.rs"]
mod tests;
