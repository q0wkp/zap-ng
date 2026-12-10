// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The rows of the profile selector: what it lists, in which order, and what the text typed
//! into it leaves.

use super::document::{BUILT_IN_GROUP_ID, Profile, ProfilesDocument};
use super::quick_connect::quick_connect_string;

/// The arrow between the names of a group's path.
pub const GROUP_PATH_SEPARATOR: &str = " \u{1F852} ";

/// What choosing a row does.
#[derive(Clone, Debug, PartialEq)]
pub enum SelectorAction {
    /// Connect to a profile used recently: the stored one of that id when it still exists,
    /// otherwise the copy kept with the list.
    Recent(Profile),
    ClearRecent,
    /// Connect to the profile.
    Launch(Profile),
    /// Connect to every profile of the group and of the groups in it.
    OpenGroup {
        group: String,
        count: usize,
    },
    ManageProfiles,
    /// Connect to the address typed.
    QuickConnect,
}

/// The group a row is listed under.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SelectorGroup {
    None,
    Recent,
    BuiltIn,
    /// A group of the user's, by the names on its path.
    Path(String),
}

/// One row of the selector.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectorOption {
    pub action: SelectorAction,
    /// Empty for the rows the interface names itself (clear, open group, manage, quick connect).
    pub name: String,
    pub description: String,
    pub group: SelectorGroup,
    pub icon: String,
    pub color: String,
    pub weight: i64,
    /// The address that quick connect would read as this row's host: backspace on an empty
    /// filter puts it into the filter to be edited.
    pub free_input_equivalent: Option<String>,
}

impl SelectorOption {
    pub fn is_quick_connect(&self) -> bool {
        self.action == SelectorAction::QuickConnect
    }
}

fn profile_option(
    document: &ProfilesDocument,
    profile: &Profile,
    action: SelectorAction,
    group: SelectorGroup,
    weight: i64,
) -> SelectorOption {
    let resolved = document.resolve(profile);
    SelectorOption {
        action,
        name: profile.name.clone(),
        description: resolved.description().to_string(),
        group,
        icon: profile.icon.clone(),
        color: resolved.settings.color.clone(),
        weight,
        free_input_equivalent: Some(quick_connect_string(&resolved)),
    }
}

/// Every row of the selector, before ordering and filtering.
pub fn selector_options(
    document: &ProfilesDocument,
    builtins: &[Profile],
    recent: &[Profile],
) -> Vec<SelectorOption> {
    let mut options = Vec::new();

    let shown = document.options.show_recent_profiles;
    let recent: Vec<&Profile> = recent.iter().take(shown).collect();
    let count = recent.len() as i64;
    for (index, profile) in recent.iter().enumerate() {
        let live = document
            .profile(&profile.id)
            .or_else(|| {
                builtins
                    .iter()
                    .find(|builtin| !profile.id.is_empty() && builtin.id == profile.id)
            })
            .unwrap_or(profile);
        options.push(profile_option(
            document,
            live,
            SelectorAction::Recent(live.clone()),
            SelectorGroup::Recent,
            index as i64 - (count + 1),
        ));
    }
    if !recent.is_empty() {
        options.push(SelectorOption {
            action: SelectorAction::ClearRecent,
            name: String::new(),
            description: String::new(),
            group: SelectorGroup::Recent,
            icon: String::new(),
            color: String::new(),
            weight: -1,
            free_input_equivalent: None,
        });
    }

    let path = |group: &str| document.group_path(group).join(GROUP_PATH_SEPARATOR);
    for profile in document.all_profiles(builtins) {
        if profile.is_template || profile.id.is_empty() || document.is_hidden(&profile.id) {
            continue;
        }
        if profile.is_builtin {
            if !document.options.show_builtin_profiles {
                continue;
            }
            options.push(profile_option(
                document,
                &profile,
                SelectorAction::Launch(profile.clone()),
                SelectorGroup::BuiltIn,
                2,
            ));
        } else {
            let group = match path(&profile.group) {
                name if name.is_empty() => SelectorGroup::None,
                name => SelectorGroup::Path(name),
            };
            options.push(profile_option(
                document,
                &profile,
                SelectorAction::Launch(profile.clone()),
                group,
                1,
            ));
        }
    }

    fn visit(
        document: &ProfilesDocument,
        nodes: &[super::document::GroupNode],
        options: &mut Vec<SelectorOption>,
    ) {
        for node in nodes {
            if node.editable {
                let count = document.group_count(node);
                if count > 1 {
                    options.push(SelectorOption {
                        action: SelectorAction::OpenGroup {
                            group: node.id.clone(),
                            count,
                        },
                        name: String::new(),
                        description: String::new(),
                        group: SelectorGroup::Path(
                            document.group_path(&node.id).join(GROUP_PATH_SEPARATOR),
                        ),
                        icon: String::new(),
                        color: String::new(),
                        weight: 1,
                        free_input_equivalent: None,
                    });
                }
            }
            visit(document, &node.children, options);
        }
    }
    let tree = document.group_tree(&[]);
    debug_assert!(tree.iter().all(|node| node.id != BUILT_IN_GROUP_ID));
    visit(document, &tree, &mut options);

    for (action, weight) in [
        (SelectorAction::ManageProfiles, 10),
        (SelectorAction::QuickConnect, 0),
    ] {
        options.push(SelectorOption {
            action,
            name: String::new(),
            description: String::new(),
            group: SelectorGroup::None,
            icon: String::new(),
            color: String::new(),
            weight,
            free_input_equivalent: None,
        });
    }
    options
}

/// The rows to show for the text typed, in order.
///
/// With nothing typed: every row but quick connect, by weight, then group, then name; the
/// row that opens a whole group closes its group, whatever it is named in the interface's
/// language. With
/// text: the rows `score` matches (it gets the row's name, group and description in one
/// string, and the text trimmed and in lower case), best first, then quick connect whether it
/// matched or not. `label` gives the name of a row the interface names itself.
pub fn filter_options(
    options: &[SelectorOption],
    filter: &str,
    label: impl Fn(&SelectorOption) -> String,
    score: impl Fn(&str, &str) -> Option<i64>,
) -> Vec<SelectorOption> {
    let name = |option: &SelectorOption| {
        if option.name.is_empty() {
            label(option)
        } else {
            option.name.clone()
        }
    };
    let group = |option: &SelectorOption| match &option.group {
        SelectorGroup::Path(path) => path.clone(),
        SelectorGroup::Recent => "Recent".to_string(),
        SelectorGroup::BuiltIn => "Built-in".to_string(),
        SelectorGroup::None => String::new(),
    };
    let opens_group =
        |option: &SelectorOption| matches!(option.action, SelectorAction::OpenGroup { .. });
    let query = filter.trim().to_lowercase();
    if query.is_empty() {
        let mut shown: Vec<SelectorOption> = options
            .iter()
            .filter(|option| !option.is_quick_connect())
            .cloned()
            .collect();
        shown.sort_by(|a, b| {
            a.weight
                .cmp(&b.weight)
                .then_with(|| a.group.cmp(&b.group))
                .then_with(|| opens_group(a).cmp(&opens_group(b)))
                .then_with(|| name(a).cmp(&name(b)))
        });
        return shown;
    }
    let mut matched: Vec<(i64, SelectorOption)> = options
        .iter()
        .filter(|option| !option.is_quick_connect())
        .filter_map(|option| {
            let text = format!("{} {} {}", name(option), group(option), option.description);
            score(&text.to_lowercase(), &query).map(|score| (score, option.clone()))
        })
        .collect();
    matched.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut shown: Vec<SelectorOption> = matched.into_iter().map(|(_, option)| option).collect();
    let mut quick: Vec<SelectorOption> = options
        .iter()
        .filter(|option| option.is_quick_connect())
        .cloned()
        .collect();
    quick.sort_by_key(|option| option.weight);
    shown.extend(quick);
    shown
}

/// The profiles that opening a whole group connects to: those of the group and of the groups
/// in it, the hidden ones left out, as the count on its row says.
pub fn group_profiles(document: &ProfilesDocument, group: &str) -> Vec<Profile> {
    fn find<'a>(
        nodes: &'a [super::document::GroupNode],
        group: &str,
    ) -> Option<&'a super::document::GroupNode> {
        nodes.iter().find_map(|node| {
            if node.id == group {
                Some(node)
            } else {
                find(&node.children, group)
            }
        })
    }
    let tree = document.group_tree(&[]);
    find(&tree, group)
        .map(|node| {
            node.all_profiles()
                .into_iter()
                .filter(|profile| !document.is_hidden(&profile.id))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// The red, green and blue of a profile's colour, written `#rrggbb` or `#rgb`. `None` for no
/// colour or one written another way.
pub fn color_rgb(color: &str) -> Option<[u8; 3]> {
    let digits = color.trim().strip_prefix('#')?;
    if !digits.chars().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |text: &str| u8::from_str_radix(text, 16).ok();
    match digits.len() {
        6 => Some([
            channel(&digits[0..2])?,
            channel(&digits[2..4])?,
            channel(&digits[4..6])?,
        ]),
        3 => {
            let mut rgb = [0; 3];
            for (index, digit) in digits.chars().enumerate() {
                rgb[index] = channel(&digit.to_string())? * 17;
            }
            Some(rgb)
        }
        _ => None,
    }
}

/// Where the selection lands after a key, in a list of `len` rows: it wraps around at the
/// ends for a single step and stops at them for a page.
pub fn move_selection(selected: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let len = len as isize;
    let selected = (selected as isize).min(len - 1);
    if delta.abs() == 1 {
        (selected + delta).rem_euclid(len) as usize
    } else {
        (selected + delta).clamp(0, len - 1) as usize
    }
}

#[cfg(test)]
#[path = "selector_tests.rs"]
mod tests;
