// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! What the profile manager remembers about its use, apart from the profiles themselves: the
//! profiles used recently and which groups are folded.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::document::Profile;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ManagerState {
    /// The profiles connected to from the selector or the tree, newest first, each a copy as
    /// it was then.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<Profile>,
    /// The folded groups, by id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub collapsed: BTreeMap<String, bool>,
    /// The ids of the earlier SSH manager's folders, servers and credentials already turned
    /// into groups, profiles and shared credentials, so that one deleted since is not added
    /// again.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub migrated: BTreeSet<String>,
}

impl ManagerState {
    /// Puts `profile` at the head of the recent ones, in place of an entry of the same group
    /// and name, and keeps `limit` of them. A limit of 0 forgets them all.
    pub fn note_launch(&mut self, profile: &Profile, limit: usize) {
        self.recent
            .retain(|entry| entry.group != profile.group || entry.name != profile.name);
        let mut entry = profile.clone();
        entry.is_builtin = false;
        entry.is_template = false;
        self.recent.insert(0, entry);
        self.recent.truncate(limit);
    }

    pub fn clear_recent(&mut self) {
        self.recent.clear();
    }

    pub fn is_collapsed(&self, group: &str) -> bool {
        self.collapsed.get(group).copied().unwrap_or(false)
    }

    pub fn set_collapsed(&mut self, group: &str, collapsed: bool) {
        if collapsed {
            self.collapsed.insert(group.to_string(), true);
        } else {
            self.collapsed.remove(group);
        }
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
