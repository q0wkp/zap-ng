// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The group tree as the rows a list shows: each group followed by its profiles and the
//! groups inside it, with the filter, the hidden profiles and the folded groups applied.

use super::document::{GroupNode, Profile, ProfilesDocument};
use super::state::ManagerState;

/// Where a listed profile comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileOrigin {
    /// One of the user's own, in the profiles file.
    Stored,
    /// Read from `~/.ssh/config`.
    Imported,
    /// Supplied by the program.
    BuiltIn,
}

/// A group's row.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupRow {
    pub id: String,
    /// Empty for the group of the profiles that are in none.
    pub name: String,
    pub icon: String,
    pub color: String,
    /// False for the groups the program makes up.
    pub editable: bool,
    /// How many groups it is inside.
    pub depth: usize,
    /// Whether its rows are left out. While a filter is typed every group is shown open,
    /// whatever its folded state.
    pub collapsed: bool,
    /// How many profiles it holds, by [`ProfilesDocument::group_count`]: neither the filter
    /// nor the hidden profiles the list shows change it.
    pub count: usize,
}

/// A profile's row.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileRow {
    pub profile: Profile,
    /// The muted text beside the name, as every list of profiles shows it.
    pub description: String,
    /// The profile's colour with what it inherits; empty for none.
    pub color: String,
    /// How many groups it is inside.
    pub depth: usize,
    pub hidden: bool,
    pub origin: ProfileOrigin,
}

#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "Keep the existing by-value variant types."
)]
pub enum ListRow {
    Group(GroupRow),
    Profile(ProfileRow),
}

/// What a list leaves out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListOptions<'a> {
    /// The text typed into the list's filter; empty for none.
    pub filter: &'a str,
    /// Whether hidden profiles are listed, as the settings do and the tree does not.
    pub show_hidden: bool,
    /// Whether a group none of whose profiles is listed, at any depth, still gets its row, as
    /// in the settings, where an empty group must stay within reach to be edited or deleted.
    pub keep_empty_groups: bool,
}

/// The rows of the group tree, top to bottom.
pub fn list_rows(
    document: &ProfilesDocument,
    builtins: &[Profile],
    state: &ManagerState,
    options: ListOptions<'_>,
) -> Vec<ListRow> {
    let mut rows = Vec::new();
    for node in document.group_tree(builtins) {
        push_group(document, state, options, &node, 0, &mut rows);
    }
    rows
}

fn origin(profile: &Profile) -> ProfileOrigin {
    if profile.openssh_alias.is_some() {
        ProfileOrigin::Imported
    } else if profile.is_builtin {
        ProfileOrigin::BuiltIn
    } else {
        ProfileOrigin::Stored
    }
}

/// Adds the rows of `node` and of what is inside it. Returns whether any profile was listed.
fn push_group(
    document: &ProfilesDocument,
    state: &ManagerState,
    options: ListOptions<'_>,
    node: &GroupNode,
    depth: usize,
    rows: &mut Vec<ListRow>,
) -> bool {
    let profiles: Vec<ProfileRow> = node
        .profiles
        .iter()
        .filter_map(|profile| {
            let hidden = document.is_hidden(&profile.id);
            if hidden && !options.show_hidden {
                return None;
            }
            let resolved = document.resolve(profile);
            let description = resolved.description().to_string();
            if !options.filter.is_empty()
                && !ProfilesDocument::matches_filter(profile, &description, options.filter)
            {
                return None;
            }
            Some(ProfileRow {
                profile: profile.clone(),
                description,
                color: resolved.settings.color,
                depth: depth + 1,
                hidden,
                origin: origin(profile),
            })
        })
        .collect();

    let collapsed = options.filter.is_empty() && state.is_collapsed(&node.id);
    let header = rows.len();
    rows.push(ListRow::Group(GroupRow {
        id: node.id.clone(),
        name: node.name.clone(),
        icon: node.icon.clone(),
        color: node.color.clone(),
        editable: node.editable,
        depth,
        collapsed,
        count: document.group_count(node),
    }));
    let mut any = !profiles.is_empty();
    // The rows of a folded group are built all the same, to learn whether it holds any.
    let mut inside = Vec::new();
    inside.extend(profiles.into_iter().map(ListRow::Profile));
    for child in &node.children {
        any |= push_group(document, state, options, child, depth + 1, &mut inside);
    }
    // A filter leaves only the groups that hold a match, whatever is kept without one.
    if !any && (!options.keep_empty_groups || !options.filter.is_empty()) {
        rows.truncate(header);
        return false;
    }
    if !collapsed {
        rows.extend(inside);
    }
    any
}

/// A profile a new one can start from.
#[derive(Clone, Debug, PartialEq)]
pub struct BaseChoice {
    pub profile: Profile,
    /// The names of the groups it is in, from the top down; for a built-in profile, the name
    /// of its made-up group.
    pub group_path: Vec<String>,
    /// The muted text beside the name, as every list of profiles shows it.
    pub description: String,
}

/// What a new profile can start from: the templates, then every other profile that is not
/// hidden, the stored ones before the built-in ones.
pub fn base_profile_choices(
    document: &ProfilesDocument,
    builtins: &[Profile],
) -> (Vec<BaseChoice>, Vec<BaseChoice>) {
    let choice = |profile: Profile| {
        let group_path = if document.group(&profile.group).is_some() {
            document.group_path(&profile.group)
        } else if profile.is_builtin && !profile.group.is_empty() {
            vec![profile.group.clone()]
        } else {
            Vec::new()
        };
        let description = document.resolve(&profile).description().to_string();
        BaseChoice {
            profile,
            group_path,
            description,
        }
    };
    let (templates, others): (Vec<Profile>, Vec<Profile>) = document
        .all_profiles(builtins)
        .into_iter()
        .filter(|profile| !document.is_hidden(&profile.id))
        .partition(|profile| profile.is_template);
    (
        templates.into_iter().map(choice).collect(),
        others.into_iter().map(choice).collect(),
    )
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
