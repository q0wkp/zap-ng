// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The profiles file: the SSH profiles, their groups, the defaults they inherit and the
//! options of the profile manager, with the operations the interface performs on them.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::settings::{ProfileSettings, ResolvedSettings};

/// The id of the template a new profile can start from.
pub const TEMPLATE_PROFILE_ID: &str = "ssh:template";
/// The id of the group shown for profiles that are in none.
pub const UNGROUPED_ID: &str = "ungrouped";
/// The id of the group the selector shows built-in profiles under.
pub const BUILT_IN_GROUP_ID: &str = "built-in";

/// One SSH profile. What it does not set, it inherits.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// The id of its group; empty when in none. A built-in profile carries the group's name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    /// The name of its icon; empty for the default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    #[serde(flatten)]
    pub settings: ProfileSettings,
    /// Supplied by the program or read from `~/.ssh/config`, not stored and not editable.
    #[serde(skip)]
    pub is_builtin: bool,
    /// Only a starting point for a new profile, never listed to connect to.
    #[serde(skip)]
    pub is_template: bool,
    /// The alias in `~/.ssh/config` a built-in profile was read from: connecting names the
    /// alias, so that ssh applies everything its configuration says.
    #[serde(skip)]
    pub openssh_alias: Option<String>,
    /// The options of an ssh the user typed, given to ssh before the alias: they say the
    /// rest of how to connect. Empty for every profile that is stored.
    #[serde(skip)]
    pub ssh_options: Vec<String>,
}

/// A group of profiles, with the defaults its profiles inherit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileGroup {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// The id of the group it is in; empty at the top.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub parent: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(default, skip_serializing_if = "ProfileSettings::is_empty")]
    pub defaults: ProfileSettings,
}

/// What a shared credential holds besides its secret.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CredentialKind {
    #[default]
    Password,
    Key,
}

/// A user and secret that several profiles share.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedCredential {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub kind: CredentialKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key_path: String,
}

/// The options of the profile manager and of SSH connections as a whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ManagerOptions {
    /// How many recent profiles the selector lists; 0 lists none.
    pub show_recent_profiles: usize,
    /// Whether the selector lists built-in profiles.
    pub show_builtin_profiles: bool,
    /// Ask before closing a tab with a live connection.
    pub warn_on_close: bool,
    /// Check host keys when connecting.
    pub verify_host_keys: bool,
    /// The agent's socket; empty for `SSH_AUTH_SOCK`.
    pub agent_path: String,
    /// The local X11 display; empty for `DISPLAY`.
    pub x11_display: String,
    /// The ids of the profiles hidden from the selector and the tree.
    pub hidden: Vec<String>,
}

impl Default for ManagerOptions {
    fn default() -> Self {
        Self {
            show_recent_profiles: 3,
            show_builtin_profiles: true,
            warn_on_close: false,
            verify_host_keys: true,
            agent_path: String::new(),
            x11_display: String::new(),
            hidden: Vec::new(),
        }
    }
}

/// The whole profiles file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfilesDocument {
    pub options: ManagerOptions,
    /// The defaults of every SSH profile.
    #[serde(skip_serializing_if = "ProfileSettings::is_empty")]
    pub defaults: ProfileSettings,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<ProfileGroup>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub credentials: Vec<SharedCredential>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<Profile>,
}

/// A profile with every setting resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedProfile {
    pub id: String,
    pub name: String,
    pub group: String,
    pub icon: String,
    pub is_builtin: bool,
    pub openssh_alias: Option<String>,
    pub ssh_options: Vec<String>,
    pub settings: ResolvedSettings,
}

/// What a new profile starts from.
pub fn template_profile() -> Profile {
    Profile {
        id: TEMPLATE_PROFILE_ID.into(),
        name: "SSH connection".into(),
        settings: ProfileSettings {
            host: Some(String::new()),
            port: Some(22),
            user: Some("root".into()),
            ..Default::default()
        },
        is_builtin: true,
        is_template: true,
        ..Default::default()
    }
}

/// A group as the lists show it, with its place in the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupNode {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    /// False for the groups the program makes up (ungrouped, built-in, imported).
    pub editable: bool,
    pub profiles: Vec<Profile>,
    pub children: Vec<GroupNode>,
}

impl GroupNode {
    /// The profiles of the group and of every group below it.
    pub fn all_profiles(&self) -> Vec<&Profile> {
        let mut out: Vec<&Profile> = self.profiles.iter().collect();
        for child in &self.children {
            out.extend(child.all_profiles());
        }
        out
    }
}

impl ProfilesDocument {
    /// How many profiles a group is said to hold, wherever its count is shown (the tree,
    /// the settings, the selector): the profiles in it and in the groups below it that can
    /// be connected to, so neither the hidden ones nor templates. It is the number of tabs
    /// "Open all in group" opens for a group of the user's.
    pub fn group_count(&self, node: &GroupNode) -> usize {
        node.all_profiles()
            .into_iter()
            .filter(|profile| !profile.is_template && !self.is_hidden(&profile.id))
            .count()
    }
}

fn lowercase_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| a.cmp(b))
}

/// A name turned into an id, as the made-up groups of built-in profiles get.
fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_alphanumeric() {
            slug.extend(ch.to_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_string()
}

impl ProfilesDocument {
    pub fn group(&self, id: &str) -> Option<&ProfileGroup> {
        if id.is_empty() {
            return None;
        }
        self.groups.iter().find(|group| group.id == id)
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        if id.is_empty() {
            return None;
        }
        self.profiles.iter().find(|profile| profile.id == id)
    }

    pub fn credential(&self, id: &str) -> Option<&SharedCredential> {
        if id.is_empty() {
            return None;
        }
        self.credentials
            .iter()
            .find(|credential| credential.id == id)
    }

    /// What a profile in `group` inherits: the built-in defaults, under the global ones, under
    /// those of its own group. The groups above its group give it nothing.
    pub fn inherited(&self, group: &str, skip_global: bool, skip_group: bool) -> ResolvedSettings {
        let mut resolved = ResolvedSettings::default();
        if skip_global {
            return resolved;
        }
        resolved = self.defaults.over(&resolved);
        if skip_group {
            return resolved;
        }
        if let Some(group) = self.group(group) {
            resolved = group.defaults.over(&resolved);
        }
        resolved
    }

    /// The profile with what it inherits filled in.
    pub fn resolve(&self, profile: &Profile) -> ResolvedProfile {
        let mut settings = profile
            .settings
            .over(&self.inherited(&profile.group, false, false));
        if profile.openssh_alias.is_some() && profile.settings.user.is_none() {
            // ssh's own configuration says who logs in there: the default user of the
            // profiles, which its command never names, is not who does.
            settings.user.clear();
        }
        ResolvedProfile {
            id: profile.id.clone(),
            name: profile.name.clone(),
            group: profile.group.clone(),
            icon: profile.icon.clone(),
            is_builtin: profile.is_builtin,
            openssh_alias: profile.openssh_alias.clone(),
            ssh_options: profile.ssh_options.clone(),
            settings,
        }
    }

    /// The stored profiles followed by `builtins`, the stored ones ordered by group and name.
    pub fn all_profiles(&self, builtins: &[Profile]) -> Vec<Profile> {
        let mut profiles = self.profiles.clone();
        profiles.sort_by(|a, b| {
            let key = |profile: &Profile| {
                let group = self.group(&profile.group).map(|group| group.name.clone());
                format!("{}{}", group.unwrap_or_default(), profile.name)
            };
            lowercase_cmp(&key(a), &key(b))
        });
        profiles.extend(builtins.iter().cloned());
        profiles
    }

    /// Stores `profile`: in place of the one with its id, or as a new one, which gets an id.
    /// Returns the id.
    pub fn write_profile(&mut self, mut profile: Profile) -> String {
        if profile.id.is_empty() {
            profile.id = Uuid::new_v4().to_string();
        }
        profile.is_builtin = false;
        profile.is_template = false;
        profile.openssh_alias = None;
        let id = profile.id.clone();
        match self.profiles.iter_mut().find(|stored| stored.id == id) {
            Some(stored) => *stored = profile,
            None => self.profiles.push(profile),
        }
        id
    }

    /// Removes the profile and its id from the hidden ones. Returns it when it was stored.
    pub fn delete_profile(&mut self, id: &str) -> Option<Profile> {
        let index = self.profiles.iter().position(|profile| profile.id == id)?;
        let removed = self.profiles.remove(index);
        self.options.hidden.retain(|hidden| hidden != id);
        Some(removed)
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.options.hidden.iter().any(|hidden| hidden == id)
    }

    pub fn set_hidden(&mut self, id: &str, hidden: bool) {
        self.options.hidden.retain(|entry| entry != id);
        if hidden {
            self.options.hidden.push(id.to_string());
        }
    }

    /// The copy of `base` that the editor opens for a new profile. A copy of the template has
    /// no name yet, a copy of a stored profile is named after it, and a copy of another
    /// built-in profile keeps its name.
    pub fn new_profile_from(&self, base: &Profile) -> Profile {
        let mut profile = base.clone();
        profile.id = String::new();
        if base.is_template {
            profile.name = String::new();
        } else if !base.is_builtin {
            profile.name = format!("{} copy", base.name);
        }
        if base.is_builtin {
            // The group of a built-in profile is a made-up one.
            profile.group = String::new();
        }
        profile.is_builtin = false;
        profile.is_template = false;
        profile.openssh_alias = None;
        profile
    }

    /// Stores `group`, as a new one when its id is not there yet. Returns the id.
    pub fn write_group(&mut self, mut group: ProfileGroup) -> String {
        if group.id.is_empty() || group.id == "new" {
            group.id = Uuid::new_v4().to_string();
        }
        if !self
            .valid_parents(&group.id)
            .iter()
            .any(|parent| parent.id == group.parent)
        {
            group.parent = String::new();
        }
        let id = group.id.clone();
        match self.groups.iter_mut().find(|stored| stored.id == id) {
            Some(stored) => *stored = group,
            None => self.groups.push(group),
        }
        id
    }

    /// Removes the group. Its own profiles are deleted with it or left without a group, and the
    /// groups inside it move to the top. Returns the profiles deleted.
    pub fn delete_group(&mut self, id: &str, delete_profiles: bool) -> Vec<Profile> {
        if self.group(id).is_none() {
            return Vec::new();
        }
        let mut deleted = Vec::new();
        if delete_profiles {
            let ids: Vec<String> = self
                .profiles
                .iter()
                .filter(|profile| profile.group == id)
                .map(|profile| profile.id.clone())
                .collect();
            for profile_id in ids {
                deleted.extend(self.delete_profile(&profile_id));
            }
        } else {
            for profile in self
                .profiles
                .iter_mut()
                .filter(|profile| profile.group == id)
            {
                profile.group = String::new();
            }
        }
        for group in self.groups.iter_mut().filter(|group| group.parent == id) {
            group.parent = String::new();
        }
        self.groups.retain(|group| group.id != id);
        deleted
    }

    /// The ids of the groups below `id`, at any depth.
    fn descendants(&self, id: &str) -> HashSet<String> {
        let mut found = HashSet::new();
        let mut pending = vec![id.to_string()];
        while let Some(current) = pending.pop() {
            for group in self.groups.iter().filter(|group| group.parent == current) {
                if found.insert(group.id.clone()) {
                    pending.push(group.id.clone());
                }
            }
        }
        found
    }

    /// The groups `id` may be put into: every group but itself and those below it.
    pub fn valid_parents(&self, id: &str) -> Vec<&ProfileGroup> {
        let below = self.descendants(id);
        self.groups
            .iter()
            .filter(|group| group.id != id && !below.contains(&group.id))
            .collect()
    }

    /// The names of the groups from the top down to `id`.
    pub fn group_path(&self, id: &str) -> Vec<String> {
        let mut path = Vec::new();
        let mut seen = HashSet::new();
        let mut current = self.group(id);
        while let Some(group) = current {
            if !seen.insert(group.id.clone()) {
                break;
            }
            path.push(group.name.clone());
            current = self.group(&group.parent);
        }
        path.reverse();
        path
    }

    /// The groups as a tree with their profiles: the profiles in no group first, then the
    /// user's groups by name, then the groups made up for built-in profiles by name. A group
    /// whose parent is gone stands at the top. Templates are left out.
    pub fn group_tree(&self, builtins: &[Profile]) -> Vec<GroupNode> {
        let profiles = self.all_profiles(builtins);
        let mut by_group: BTreeMap<String, Vec<Profile>> = BTreeMap::new();
        let mut made_up: BTreeMap<String, (String, Vec<Profile>)> = BTreeMap::new();
        let mut ungrouped = Vec::new();
        for profile in profiles.into_iter().filter(|profile| !profile.is_template) {
            if self.group(&profile.group).is_some() {
                by_group
                    .entry(profile.group.clone())
                    .or_default()
                    .push(profile);
            } else if profile.is_builtin {
                let name = if profile.group.is_empty() {
                    "Built-in".to_string()
                } else {
                    profile.group.clone()
                };
                let id = if profile.group.is_empty() {
                    BUILT_IN_GROUP_ID.to_string()
                } else {
                    slugify(&name)
                };
                made_up
                    .entry(id)
                    .or_insert_with(|| (name, Vec::new()))
                    .1
                    .push(profile);
            } else {
                ungrouped.push(profile);
            }
        }

        fn build(
            document: &ProfilesDocument,
            parent: &str,
            by_group: &mut BTreeMap<String, Vec<Profile>>,
            seen: &mut HashSet<String>,
        ) -> Vec<GroupNode> {
            let mut groups: Vec<&ProfileGroup> = document
                .groups
                .iter()
                .filter(|group| {
                    if parent.is_empty() {
                        document.group(&group.parent).is_none()
                    } else {
                        group.parent == parent
                    }
                })
                .collect();
            groups.sort_by(|a, b| lowercase_cmp(&a.name, &b.name));
            let mut nodes = Vec::new();
            for group in groups {
                if !seen.insert(group.id.clone()) {
                    continue;
                }
                nodes.push(GroupNode {
                    id: group.id.clone(),
                    name: group.name.clone(),
                    icon: group.icon.clone(),
                    color: group.color.clone(),
                    editable: true,
                    profiles: by_group.remove(&group.id).unwrap_or_default(),
                    children: build(document, &group.id, by_group, seen),
                });
            }
            nodes
        }

        let mut tree = vec![GroupNode {
            id: UNGROUPED_ID.into(),
            name: String::new(),
            icon: String::new(),
            color: String::new(),
            editable: false,
            profiles: ungrouped,
            children: Vec::new(),
        }];
        tree.extend(build(self, "", &mut by_group, &mut HashSet::new()));
        let mut made_up: Vec<GroupNode> = made_up
            .into_iter()
            .map(|(id, (name, profiles))| GroupNode {
                id,
                name,
                icon: String::new(),
                color: String::new(),
                editable: false,
                profiles,
                children: Vec::new(),
            })
            .collect();
        made_up.sort_by(|a, b| lowercase_cmp(&a.name, &b.name));
        tree.extend(made_up);
        tree
    }

    /// The profiles another profile may connect through: the stored ones, each with the label
    /// the list shows, by label.
    pub fn jump_host_choices(&self) -> Vec<(String, String)> {
        let mut choices: Vec<(String, String)> = self
            .profiles
            .iter()
            .map(|profile| {
                let label = match self.group(&profile.group) {
                    Some(group) => format!("{} / {}", group.name, profile.name),
                    None => profile.name.clone(),
                };
                (profile.id.clone(), label)
            })
            .collect();
        choices.sort_by(|a, b| lowercase_cmp(&a.1, &b.1));
        choices
    }

    /// Whether a profile's row matches the text typed into a list's filter.
    pub fn matches_filter(profile: &Profile, description: &str, filter: &str) -> bool {
        format!("{}${}", profile.name, description)
            .to_lowercase()
            .contains(&filter.to_lowercase())
    }
}

impl ResolvedProfile {
    /// The muted text beside the profile's name in every list (the selector, the tree, the
    /// settings, the profiles a new one starts from): the host, as in Tabby.
    pub fn description(&self) -> &str {
        &self.settings.host
    }

    /// The name given to a profile saved without one.
    pub fn suggested_name(&self) -> String {
        format!(
            "{}@{}:{}",
            self.settings.user, self.settings.host, self.settings.port
        )
    }
}

#[cfg(test)]
#[path = "document_tests.rs"]
mod tests;
