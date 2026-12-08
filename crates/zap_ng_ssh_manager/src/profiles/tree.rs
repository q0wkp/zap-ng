// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The profile tree of the side panel: the groups and their profiles as the rows shown, with
//! the filter and the folded groups applied, and how the selection moves through them.

use super::document::{GroupNode, Profile, ProfilesDocument, UNGROUPED_ID};
use super::state::ManagerState;

/// What a row of the tree stands for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TreeRowId {
    Group(String),
    Profile(String),
}

/// A group's row.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeGroupRow {
    pub id: String,
    /// Empty for the group of the profiles that are in none.
    pub name: String,
    pub icon: String,
    pub color: String,
    /// False for the groups the program makes up (ungrouped, built-in, imported).
    pub editable: bool,
    pub depth: usize,
    /// Whether the rows below it are left out.
    pub collapsed: bool,
    /// How many profiles it holds, by [`ProfilesDocument::group_count`]: the filter does not
    /// change it.
    pub count: usize,
}

/// A profile's row.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeProfileRow {
    pub profile: Profile,
    /// The muted text beside the name.
    pub description: String,
    /// The profile's colour with what it inherits; empty for none.
    pub color: String,
    pub depth: usize,
    /// The id of the group row it stands under.
    pub group: String,
}

#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "Keep the existing by-value variant types."
)]
pub enum TreeRow {
    Group(TreeGroupRow),
    Profile(TreeProfileRow),
}

impl TreeRow {
    pub fn id(&self) -> TreeRowId {
        match self {
            TreeRow::Group(group) => TreeRowId::Group(group.id.clone()),
            TreeRow::Profile(row) => TreeRowId::Profile(row.profile.id.clone()),
        }
    }
}

/// A group with the profiles the tree shows, before folding.
struct Shown<'a> {
    node: &'a GroupNode,
    profiles: Vec<(&'a Profile, String, String)>,
    children: Vec<Shown<'a>>,
    /// How many profiles the tree lists in it and in the groups below it.
    listed: usize,
    /// The count its row shows.
    count: usize,
}

fn shown<'a>(document: &ProfilesDocument, node: &'a GroupNode, filter: &str) -> Shown<'a> {
    let profiles: Vec<(&Profile, String, String)> = node
        .profiles
        .iter()
        .filter(|profile| !profile.is_template && !document.is_hidden(&profile.id))
        .filter_map(|profile| {
            let resolved = document.resolve(profile);
            let description = resolved.description().to_string();
            (filter.is_empty() || ProfilesDocument::matches_filter(profile, &description, filter))
                .then(|| (profile, description, resolved.settings.color.clone()))
        })
        .collect();
    let children: Vec<Shown> = node
        .children
        .iter()
        .map(|child| shown(document, child, filter))
        .collect();
    let listed = profiles.len() + children.iter().map(|child| child.listed).sum::<usize>();
    Shown {
        node,
        profiles,
        children,
        listed,
        count: document.group_count(node),
    }
}

fn push_rows(
    group: Shown,
    depth: usize,
    state: &ManagerState,
    filtering: bool,
    rows: &mut Vec<TreeRow>,
) {
    // While a filter is typed, only the groups holding a match are listed, and they are
    // listed open whatever their folded state, which stays as it is.
    if filtering && group.listed == 0 {
        return;
    }
    // A made-up group exists only for its profiles; the group of the profiles that are in
    // none stays, as the place a profile is dragged to in order to leave its group.
    if !group.node.editable && group.listed == 0 && group.node.id != UNGROUPED_ID {
        return;
    }
    let collapsed = !filtering && state.is_collapsed(&group.node.id);
    rows.push(TreeRow::Group(TreeGroupRow {
        id: group.node.id.clone(),
        name: group.node.name.clone(),
        icon: group.node.icon.clone(),
        color: group.node.color.clone(),
        editable: group.node.editable,
        depth,
        collapsed,
        count: group.count,
    }));
    if collapsed {
        return;
    }
    for (profile, description, color) in group.profiles {
        rows.push(TreeRow::Profile(TreeProfileRow {
            profile: profile.clone(),
            description,
            color,
            depth: depth + 1,
            group: group.node.id.clone(),
        }));
    }
    for child in group.children {
        push_rows(child, depth + 1, state, filtering, rows);
    }
}

/// The rows of the tree, top to bottom: each group, then its profiles, then the groups
/// inside it. Templates and hidden profiles are left out, and so are the built-in profiles
/// when the options say not to list them. A folded group keeps its row and loses those below
/// it. With a filter, only the matching profiles and the groups they are in remain.
pub fn tree_rows(
    document: &ProfilesDocument,
    builtins: &[Profile],
    state: &ManagerState,
    filter: &str,
) -> Vec<TreeRow> {
    let filter = filter.trim();
    let builtins: &[Profile] = if document.options.show_builtin_profiles {
        builtins
    } else {
        &[]
    };
    let mut rows = Vec::new();
    for node in &document.group_tree(builtins) {
        push_rows(
            shown(document, node, filter),
            0,
            state,
            !filter.is_empty(),
            &mut rows,
        );
    }
    rows
}

/// Whether the tree has nothing to list at all: no profile and no group of the user's.
pub fn tree_is_empty(rows: &[TreeRow]) -> bool {
    rows.iter().all(|row| match row {
        TreeRow::Group(group) => !group.editable && group.count == 0,
        TreeRow::Profile(_) => false,
    })
}

/// The row the selection moves to from `selected` by `delta` rows, stopping at the ends.
/// With nothing selected, or a selection that is no longer listed, it starts from the first
/// row going down and from the last going up.
pub fn move_tree_selection(
    rows: &[TreeRow],
    selected: Option<&TreeRowId>,
    delta: isize,
) -> Option<TreeRowId> {
    if rows.is_empty() {
        return None;
    }
    let last = rows.len() - 1;
    let current = selected.and_then(|id| rows.iter().position(|row| row.id() == *id));
    let index = match current {
        Some(index) => index.saturating_add_signed(delta).min(last),
        None if delta < 0 => last,
        None => 0,
    };
    Some(rows[index].id())
}

/// The group row a row stands under: for a profile its group, for a group the nearest row
/// above it that is less deep.
pub fn parent_row(rows: &[TreeRow], id: &TreeRowId) -> Option<TreeRowId> {
    let index = rows.iter().position(|row| row.id() == *id)?;
    match &rows[index] {
        TreeRow::Profile(row) => Some(TreeRowId::Group(row.group.clone())),
        TreeRow::Group(group) => rows[..index].iter().rev().find_map(|row| match row {
            TreeRow::Group(above) if above.depth < group.depth => Some(row.id()),
            _ => None,
        }),
    }
}

/// The groups a profile can be moved to: each group of the user's with the names on its
/// path, from the top down, ordered by that path.
pub fn move_targets(document: &ProfilesDocument) -> Vec<(String, Vec<String>)> {
    let mut targets: Vec<(String, Vec<String>)> = document
        .groups
        .iter()
        .map(|group| (group.id.clone(), document.group_path(&group.id)))
        .collect();
    targets.sort_by(|a, b| {
        let key = |path: &[String]| {
            path.iter()
                .map(|name| name.to_lowercase())
                .collect::<Vec<_>>()
        };
        key(&a.1).cmp(&key(&b.1)).then_with(|| a.0.cmp(&b.0))
    });
    targets
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
