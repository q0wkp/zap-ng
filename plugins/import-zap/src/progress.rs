// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! How far a call of the plugin is, for the user who waits for it.

use std::cell::Cell;

/// What the plugin does at a time, by the names `plugin.toml` has the texts of under `[steps]`.
/// The conversions are named as the part of the configuration they convert.
pub const FILES: &str = "files";
pub const SETTINGS: &str = "settings";
pub const SECRETS: &str = "secrets";

/// How finely what was done is reported.
const FIGURES: u64 = 1000;

/// Counts what was done of all there is to do. It is reported once it makes a difference a user
/// could see, since each report is a call of the host.
pub struct Progress<'a> {
    /// Takes what is done, all there is to do and the step.
    report: &'a dyn Fn(u64, u64, &str),
    total: Cell<u64>,
    done: Cell<u64>,
    step: Cell<&'static str>,
    reported: Cell<Option<(u64, &'static str)>>,
}

impl<'a> Progress<'a> {
    pub fn new(report: &'a dyn Fn(u64, u64, &str)) -> Self {
        Self {
            report,
            total: Cell::new(0),
            done: Cell::new(0),
            step: Cell::new(""),
            reported: Cell::new(None),
        }
    }

    /// Says how much there is to do, in any unit, before any of it is done.
    pub fn plan(&self, total: u64) {
        self.total.set(total);
    }

    /// Says what is done from now on.
    pub fn begin(&self, step: &'static str) {
        self.step.set(step);
        self.tell();
    }

    /// Says that this much more was done.
    pub fn advance(&self, by: u64) {
        self.reach(self.done.get().saturating_add(by));
    }

    /// Says that this much of everything was done, unless more was already.
    pub fn reach(&self, done: u64) {
        self.done
            .set(done.min(self.total.get()).max(self.done.get()));
        self.tell();
    }

    pub fn done(&self) -> u64 {
        self.done.get()
    }

    fn tell(&self) {
        let (done, total, step) = (self.done.get(), self.total.get(), self.step.get());
        if total == 0 {
            return;
        }
        let figure = (u128::from(done) * u128::from(FIGURES) / u128::from(total)) as u64;
        if self.reported.replace(Some((figure, step))) != Some((figure, step)) {
            (self.report)(done, total, step);
        }
    }
}

#[cfg(test)]
#[path = "progress_tests.rs"]
mod tests;
