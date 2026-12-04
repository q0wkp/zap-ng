// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Deciding which of the plugins found are loaded, and in which order.

use std::collections::{HashMap, HashSet};

use crate::manifest::{Origin, Plugin};

/// A plugin that is not loaded, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub id: String,
    pub reason: SkipReason,
}

/// Why a plugin is not loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// Another plugin, found before it, has the same id.
    SameId,
    /// Turned off, by the user or by its manifest.
    Disabled,
    /// It was put in place by the user and asks for directories or the keychain.
    AsksForCapabilities,
    /// No enabled plugin provides these names it requires.
    Missing(Vec<String>),
}

impl std::fmt::Display for SkipReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SameId => write!(f, "another plugin has the same id"),
            Self::Disabled => write!(f, "disabled"),
            Self::AsksForCapabilities => write!(
                f,
                "asks for directories or the keychain, which only bundled plugins may have"
            ),
            Self::Missing(names) => {
                write!(f, "no enabled plugin provides {}", names.join(", "))
            }
        }
    }
}

/// Orders the plugins so that each comes after the ones providing what it requires, leaving out
/// the ones that can't be loaded.
///
/// `enabled` is what the user set for a plugin, by id; a plugin not in it follows its manifest.
/// A plugin the user put in place is refused anything beyond its own working directory: there is
/// no way yet for the user to approve such a request.
pub fn load_order(
    plugins: Vec<Plugin>,
    enabled: &HashMap<String, bool>,
) -> (Vec<Plugin>, Vec<Skipped>) {
    let mut skipped = Vec::new();
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for plugin in plugins {
        let id = plugin.manifest.id.clone();
        let reason = if !seen.insert(id.clone()) {
            // The first one found wins, so list bundled plugins before the user's.
            Some(SkipReason::SameId)
        } else if !enabled
            .get(&id)
            .copied()
            .unwrap_or(plugin.manifest.enabled_by_default)
        {
            Some(SkipReason::Disabled)
        } else if plugin.origin == Origin::User && !plugin.manifest.capabilities.is_empty() {
            Some(SkipReason::AsksForCapabilities)
        } else {
            None
        };
        match reason {
            Some(reason) => skipped.push(Skipped { id, reason }),
            None => candidates.push(plugin),
        }
    }

    // Repeatedly take the plugins whose requirements the ones already taken provide.
    let mut ordered: Vec<Plugin> = Vec::new();
    let mut provided: HashSet<String> = HashSet::new();
    loop {
        let (ready, waiting): (Vec<Plugin>, Vec<Plugin>) =
            candidates.into_iter().partition(|plugin| {
                plugin
                    .manifest
                    .requires
                    .iter()
                    .all(|name| provided.contains(name))
            });
        candidates = waiting;
        if ready.is_empty() {
            break;
        }
        for plugin in ready {
            provided.extend(plugin.manifest.provides.iter().cloned());
            ordered.push(plugin);
        }
    }
    for plugin in candidates {
        let missing: Vec<String> = plugin
            .manifest
            .requires
            .iter()
            .filter(|name| !provided.contains(*name))
            .cloned()
            .collect();
        skipped.push(Skipped {
            id: plugin.manifest.id.clone(),
            reason: SkipReason::Missing(missing),
        });
    }
    (ordered, skipped)
}

#[cfg(test)]
#[path = "load_order_tests.rs"]
mod tests;
