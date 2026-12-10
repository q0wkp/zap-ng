// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The fallback fonts: the lists of font families, in order, that draw the characters the
//! terminal font ([`super::MonospaceFallbackFontNames`]) or the UI font
//! ([`super::UiFallbackFontNames`]) lacks before the system's own fallback does. These functions
//! edit such a list and turn the lists into the families the text layout tries.

use std::collections::HashMap;

use warpui::fonts::FamilyId;

/// The list with `name` added at its end. A blank name, or one already in the list, leaves the
/// list as it is.
pub fn with_font_added(names: &[String], name: &str) -> Vec<String> {
    let mut names = names.to_vec();
    let name = name.trim();
    if !name.is_empty() && !names.iter().any(|existing| existing == name) {
        names.push(name.to_owned());
    }
    names
}

/// The list without the entry at `index`; an index past the end changes nothing.
pub fn with_font_removed(names: &[String], index: usize) -> Vec<String> {
    let mut names = names.to_vec();
    if index < names.len() {
        names.remove(index);
    }
    names
}

/// The list with the entry at `from` moved to `to`, the entries between shifting by one; an
/// index past the end changes nothing.
pub fn with_font_moved(names: &[String], from: usize, to: usize) -> Vec<String> {
    let mut names = names.to_vec();
    if from < names.len() && to < names.len() && from != to {
        let name = names.remove(from);
        names.insert(to, name);
    }
    names
}

/// The families of the named fonts in the list's order, as `load` finds them. A name `load`
/// cannot find (a font that is not installed) is skipped, as are blank names and repeats.
pub fn resolve_fallback_families(
    names: &[String],
    mut load: impl FnMut(&str) -> Option<FamilyId>,
) -> Vec<FamilyId> {
    let mut families = Vec::new();
    for name in names {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let Some(family) = load(name) else {
            log::warn!("Fallback font {name:?} is not installed; skipping it");
            continue;
        };
        if !families.contains(&family) {
            families.push(family);
        }
    }
    families
}

/// The fallback families by the family whose text takes them, from `(family, list)` pairs in
/// order of precedence (the terminal font and the agent font with the terminal's list, then the
/// UI font, in a family of its own, with the interface's). An empty list is left out; a family
/// named twice takes the first list, then the fonts of the later ones not in it.
pub fn fallback_lists_by_family(
    entries: &[(FamilyId, &[FamilyId])],
) -> HashMap<FamilyId, Vec<FamilyId>> {
    let mut lists: HashMap<FamilyId, Vec<FamilyId>> = HashMap::new();
    for &(family, list) in entries {
        let entry = lists.entry(family).or_default();
        for fallback in list {
            if *fallback != family && !entry.contains(fallback) {
                entry.push(*fallback);
            }
        }
    }
    lists.retain(|_, list| !list.is_empty());
    lists
}

#[cfg(test)]
#[path = "zap_ng_fallback_fonts_tests.rs"]
mod tests;
