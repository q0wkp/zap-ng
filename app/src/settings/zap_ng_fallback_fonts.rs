// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The terminal's fallback fonts: the list of font families, in order, that draw the characters
//! the terminal font lacks before the system's own fallback does
//! ([`super::MonospaceFallbackFontNames`]). These functions edit that list and turn it into the
//! families the terminal renderer tries.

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
            log::warn!("Terminal fallback font {name:?} is not installed; skipping it");
            continue;
        };
        if !families.contains(&family) {
            families.push(family);
        }
    }
    families
}

#[cfg(test)]
#[path = "zap_ng_fallback_fonts_tests.rs"]
mod tests;
