// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Merges the command allow and ask lists that each execution profile had into the lists that
//! hold for every profile.
//!
//! This runs once for a configuration. Run again, it would bring back entries the user has
//! removed from the global lists since, because the profiles still hold them.

/// A pair of lists. An entry is a regular expression without anchors, as the settings files
/// write it. `None` is a list that is not in the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandLists {
    /// Commands that run without asking.
    pub allow: Option<Vec<String>>,
    /// Commands that are asked about.
    pub ask: Option<Vec<String>>,
}

/// The global lists that hold every entry of `global`, the global lists in the file now, and of
/// `profiles`: no entry twice, those of `global` first, then the profiles' in their order.
///
/// A profile without an ask list in the file has `built_in_ask`, the entries the application
/// gives such a profile. The global ask list has no such stand-in: written nowhere yet, it holds
/// nothing the user chose, and its default entries would come back to a user who had removed
/// them from every profile. A list that is in neither place stays `None`, so that its default
/// goes on applying.
pub fn merge_command_lists(
    global: &CommandLists,
    profiles: &[CommandLists],
    built_in_ask: &[String],
) -> CommandLists {
    CommandLists {
        allow: union(
            global.allow.as_deref(),
            profiles
                .iter()
                .filter_map(|profile| profile.allow.as_deref()),
        ),
        ask: union(
            global.ask.as_deref(),
            profiles
                .iter()
                .map(|profile| profile.ask.as_deref().unwrap_or(built_in_ask)),
        ),
    }
}

fn union<'a>(
    first: Option<&'a [String]>,
    rest: impl Iterator<Item = &'a [String]>,
) -> Option<Vec<String>> {
    let mut union: Option<Vec<String>> = None;
    for entries in first.into_iter().chain(rest) {
        let union = union.get_or_insert_with(Vec::new);
        for entry in entries {
            if !union.contains(entry) {
                union.push(entry.clone());
            }
        }
    }
    union
}

#[cfg(test)]
#[path = "command_lists_tests.rs"]
mod tests;
