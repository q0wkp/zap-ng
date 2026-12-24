// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! How much memory the user lets a plugin have, `[plugins.<id>] memory_limit` in `zap-ng.toml`,
//! and telling the user of a plugin that went over it.

use std::sync::{Mutex, PoisonError};

use warpui::{SingletonEntity as _, ViewContext, WindowId};

use crate::view_components::{DismissibleToast, ToastLink};
use crate::workspace::{ToastStack, Workspace, WorkspaceAction};

/// The sandbox gives no plugin more than this.
const MOST_MEGABYTES: u64 = 4 * 1024;

/// An amount of memory, written as `512 MB` or `1.5 GB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryLimit {
    megabytes: u64,
}

/// Why a text is no limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadMemoryLimit {
    NoAmount,
    TooMuch,
}

impl MemoryLimit {
    /// What turning the limit on starts with.
    pub const DEFAULT: Self = Self { megabytes: 512 };

    pub fn bytes(self) -> usize {
        // 4 GB is more than a 32-bit system can count, and more than it has.
        usize::try_from(self.megabytes << 20).unwrap_or(usize::MAX)
    }
}

impl std::str::FromStr for MemoryLimit {
    type Err = BadMemoryLimit;

    /// A number alone is one of megabytes.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim().to_ascii_uppercase();
        let (number, in_a_unit) = if let Some(number) = text.strip_suffix("GB") {
            (number, 1024.)
        } else {
            (text.strip_suffix("MB").unwrap_or(&text), 1.)
        };
        let number = number.trim_end();
        // Not everything a float can be written as: no `1e3`, no `inf`.
        if !number.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Err(BadMemoryLimit::NoAmount);
        }
        let number: f64 = number.parse().map_err(|_| BadMemoryLimit::NoAmount)?;
        let megabytes = (number * in_a_unit).round();
        if megabytes < 1. {
            Err(BadMemoryLimit::NoAmount)
        } else if megabytes > MOST_MEGABYTES as f64 {
            Err(BadMemoryLimit::TooMuch)
        } else {
            Ok(Self {
                megabytes: megabytes as u64,
            })
        }
    }
}

impl std::fmt::Display for MemoryLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.megabytes >= 1024 && self.megabytes.is_multiple_of(256) {
            write!(f, "{} GB", self.megabytes as f64 / 1024.)
        } else {
            write!(f, "{} MB", self.megabytes)
        }
    }
}

/// The plugins that went over their limit before the main window opened.
static BEFORE_THE_WINDOW: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Has the user told of `plugin` once there is a window.
pub(super) fn tell_later(plugin: &str) {
    let mut plugins = BEFORE_THE_WINDOW
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if !plugins.iter().any(|told| told == plugin) {
        plugins.push(plugin.to_owned());
    }
}

/// Tells the user of the plugins that went over their limit before this window, the first one,
/// opened.
pub fn tell_of_memory_limits(ctx: &mut ViewContext<Workspace>) {
    let plugins = std::mem::take(
        &mut *BEFORE_THE_WINDOW
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
    );
    if plugins.is_empty() {
        return;
    }
    // The window can't show anything while it is being made.
    ctx.spawn(async {}, move |_, (), ctx| {
        let window = ctx.window_id();
        for plugin in &plugins {
            tell(plugin, window, ctx);
        }
    });
}

/// The notice that `plugin` went over its limit, for whoever takes it away.
pub fn memory_limit_toast_id(plugin: &str) -> String {
    format!("plugin-memory-limit-{plugin}")
}

/// Tells the user that `plugin` was stopped at its memory limit, with a way to change that.
pub(super) fn tell(plugin: &str, window: WindowId, ctx: &mut warpui::AppContext) {
    let toast = DismissibleToast::error(crate::t!(
        "plugins-over-memory-limit",
        plugin = super::name_of(plugin)
    ))
    .with_object_id(memory_limit_toast_id(plugin))
    .with_link(
        ToastLink::new(crate::t!("plugins-change-memory-limit"))
            .with_onclick_action(WorkspaceAction::OpenPluginSettings(plugin.to_owned())),
    );
    ToastStack::handle(ctx).update(ctx, |toasts, ctx| {
        toasts.add_persistent_toast(toast, window, ctx);
    });
}

#[cfg(test)]
#[path = "memory_limit_tests.rs"]
mod tests;
