// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Plugins that failed before the main window opened, for [`super::failure_dialog`] to tell of:
//! one that crashed, and one that was stopped because it did not respond and nothing could show
//! that ([`super::startup`]).

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use warp_core::channel::ChannelState;
use zap_ng_plugin::{Plugin, Run, Text};

use super::startup::Watched;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    NotResponding,
    Crashed,
}

/// What the user is told of one plugin.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Failure {
    id: String,
    name: Text,
    cause: Cause,
    /// For whoever looks for what went wrong, in English like the log. It holds no secret:
    /// [`Run::lines`].
    pub details: String,
}

impl Failure {
    /// What happened, in the interface's language.
    pub fn message(&self) -> String {
        let plugin = self.name.get(&super::languages());
        match self.cause {
            Cause::NotResponding => crate::t!("plugins-failure-not-responding", plugin = plugin),
            Cause::Crashed => crate::t!("plugins-failure-crashed", plugin = plugin),
        }
    }

    /// The name of a file that holds the details.
    pub fn file_name(&self, now: chrono::DateTime<chrono::Local>) -> String {
        // An id may hold what a file's name can't.
        let id = self
            .id
            .replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "-");
        format!("zapng-{id}-{}.txt", now.format("%Y-%m-%d-%H%M%S"))
    }

    #[cfg(any(test, feature = "integration_tests"))]
    pub fn of_test(id: &str, details: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: Text::Same(id.to_owned()),
            cause: Cause::Crashed,
            details: details.to_owned(),
        }
    }
}

static UNTOLD: Mutex<VecDeque<Failure>> = Mutex::new(VecDeque::new());

/// Notes how the call `run` of `plugin` for `hook` ended, if the user is to be told: what the
/// user stopped, or what failed with a message of its own, is not.
pub(super) fn note(plugin: &Plugin, hook: &str, run: &Run, watched: Watched) {
    let Some(failure) = failure(plugin, hook, run, &watched) else {
        return;
    };
    // The window that is to show it may fail too.
    log::warn!(
        "A plugin failed before the main window:\n{}",
        failure.details
    );
    UNTOLD
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push_back(failure);
}

/// Whether there is a failure to tell of.
pub(super) fn is_any() -> bool {
    !UNTOLD
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_empty()
}

/// The failure to tell of next.
pub(super) fn take() -> Option<Failure> {
    UNTOLD
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .pop_front()
}

fn failure(plugin: &Plugin, hook: &str, run: &Run, watched: &Watched) -> Option<Failure> {
    let (cause, reason, ran_for, silent_for) = match (watched.given_up, run.has_crashed()) {
        // It may also have been done just as it was told to stop.
        (Some(given_up), crashed) if run.was_stopped() || crashed => (
            Cause::NotResponding,
            "it did not respond, and no window could show that".to_owned(),
            given_up.after,
            given_up.silent_for,
        ),
        (None, true) => (
            Cause::Crashed,
            "it crashed, as the end of the log says".to_owned(),
            run.elapsed(),
            run.silent_for(),
        ),
        _ => return None,
    };
    let manifest = &plugin.manifest;
    let mut details = String::new();
    let mut line = |name: &str, value: &str| {
        // Writing to a string can't fail.
        let _ = writeln!(details, "{name}: {value}");
    };
    line(
        "ZapNG",
        ChannelState::app_version().unwrap_or("built from source"),
    );
    line(
        "System",
        &format!(
            "{}, {}",
            sysinfo::System::long_os_version().unwrap_or_else(|| std::env::consts::OS.to_owned()),
            std::env::consts::ARCH
        ),
    );
    line(
        "Plugin",
        &format!(
            "{} ({}) {}",
            manifest.name.get(&["en".to_owned()]),
            manifest.id,
            manifest.version
        ),
    );
    line("Call", hook);
    if let Some(progress) = run.progress() {
        if !progress.step.is_empty() {
            line("Step", &progress.step);
        }
        if let Some(fraction) = progress.fraction {
            line("Progress", &format!("{:.1} %", fraction * 100.));
        }
    }
    line("Stopped", &reason);
    line("Ran for", &seconds(ran_for));
    line("Silent for the last", &seconds(silent_for));
    for (index, reason) in watched.failed_windows.iter().enumerate() {
        line(&format!("Window {}", index + 1), reason);
    }
    details.push_str("\nLog\n");
    details.push_str(&run.lines().to_string());
    Some(Failure {
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        cause,
        details: without_home(&details, dirs::home_dir().as_deref()),
    })
}

fn seconds(duration: Duration) -> String {
    format!("{:.1} s", duration.as_secs_f32())
}

/// `text` with the home directory, whose path has the user's name, written as `~`.
fn without_home(text: &str, home: Option<&std::path::Path>) -> String {
    match home.and_then(|home| home.to_str()) {
        Some(home) if home.len() > 1 => text.replace(home.trim_end_matches('/'), "~"),
        _ => text.to_owned(),
    }
}

#[cfg(test)]
#[path = "failure_tests.rs"]
mod tests;
