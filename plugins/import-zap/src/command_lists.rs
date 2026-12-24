// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Migration 4: the commands the agent may run, asks about and may never run, from the places
//! earlier versions kept them into the lists in `zap-ng.toml` that hold for every profile.
//!
//! The allow list and the ask list were kept in each execution profile, and before the default
//! profile was stored in two settings of their own ([`OLD_LISTS`]). The profiles are in
//! `settings.toml`, or in the database where no version that keeps them in the file has run yet:
//! ZapNG moves them from there by itself, after this step. The deny list had another name.
//!
//! What was merged is taken out of the old place, also out of the profiles in the database that
//! `settings.toml` has replaced: run again after the user has changed the new lists, the step
//! would otherwise bring back what they removed. ZapNG writes a profile's lists again only where
//! they are not the built-in ones.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value as Json};
use toml_edit::{value, Array, DocumentMut, Item, Table, TableLike, Value};

use crate::migrations::{Change, Work};
use crate::ssh_hosts::{first_directory, read_document};
use crate::ssh_profiles::{write_file, CONFIG_DIRECTORIES};

const SETTINGS_FILE: &str = "settings.toml";
const ZAP_NG_FILE: &str = "zap-ng.toml";

/// The profiles in `settings.toml`, by id.
const PROFILES: [&str; 2] = ["agents", "execution_profiles"];
const DEFAULT_PROFILE: &str = "default";
/// The table of `settings.toml` with the lists of a default profile that was never stored.
const OLD_LISTS: [&str; 2] = ["agents", "profiles"];
const OLD_ALLOW: &str = "agent_mode_command_execution_allowlist";
const OLD_ASK: &str = "agent_mode_command_execution_denylist";

/// A profile's lists, in `settings.toml` and in the database.
const PROFILE_ALLOW: &str = "command_allowlist";
const PROFILE_ASK: &str = "command_denylist";

/// The table of `zap-ng.toml` with the lists that hold for every profile.
const AGENT: &str = "agent";
const ALLOW: &str = "command_allow_list";
const ASK: &str = "command_ask_list";
const DENY: &str = "command_deny_list";
const OLD_DENY: &str = "command_blacklist";

/// The table of the database that holds the profiles, among other objects, and the column with
/// what each says.
const OBJECTS: &str = "generic_string_objects";
const DATA: &str = "data";
/// The table that says what each object is, and what it says of a profile.
const METADATA: &str = "object_metadata";
const PROFILE_TYPE: &str = "GENERIC_STRING_JSON_AIEXECUTIONPROFILE";

/// The commands a profile without an ask list of its own asked about, each with any arguments.
const BUILT_IN_ASK: [&str; 18] = [
    "bash", "fish", "pwsh", "sh", "zsh", "curl", "eval", "exec", "source", "wget", "dig",
    "nslookup", "host", "ssh", "scp", "rsync", "telnet", "rm",
];
/// The entries the old allow list started with. The default profile did not take them over.
const OLD_BUILT_IN_ALLOW: [&str; 6] = [
    r"cat(\s.*)?",
    r"echo(\s.*)?",
    "find .*",
    r"grep(\s.*)?",
    r"ls(\s.*)?",
    "which .*",
];

pub fn make_lists_global(work: &mut Work) -> Result<(), String> {
    let config = first_directory(work.machine.home, CONFIG_DIRECTORIES);
    let (settings_path, zap_ng_path) = (config.join(SETTINGS_FILE), config.join(ZAP_NG_FILE));
    let mut settings = read_document(&settings_path, SETTINGS_FILE)?;
    let mut zap_ng = read_document(&zap_ng_path, ZAP_NG_FILE)?;
    let stored = stored_profiles(work);

    let profiles = match take_profiles(&mut settings)? {
        Some(profiles) => profiles,
        None => {
            let mut profiles = Vec::new();
            if !stored.iter().any(|profile| profile.is_default) {
                profiles.push(take_old_lists(&mut settings)?);
            }
            profiles.extend(stored.iter().map(|profile| profile.lists.clone()));
            profiles
        }
    };
    set_lists(&mut zap_ng, &profiles)?;
    rename_deny_list(&mut zap_ng)?;

    // The new lists first: stopped between the two, the next run merges the same again.
    replace_files(&[
        (&zap_ng_path, ZAP_NG_FILE, zap_ng.to_string()),
        (&settings_path, SETTINGS_FILE, settings.to_string()),
    ])?;
    work.changes
        .extend(stored.into_iter().filter_map(StoredProfile::without_lists));
    Ok(())
}

fn table_at<'a>(document: &'a mut DocumentMut, path: [&str; 2]) -> Option<&'a mut dyn TableLike> {
    document
        .get_mut(path[0])?
        .as_table_like_mut()?
        .get_mut(path[1])?
        .as_table_like_mut()
}

/// The texts of the list `item`, which errors name `name`.
fn texts(item: &Item, name: &str) -> Result<Vec<String>, String> {
    item.as_array()
        .and_then(|list| {
            list.iter()
                .map(|entry| entry.as_str().map(str::to_owned))
                .collect()
        })
        .ok_or_else(|| format!("{name} is not a list of texts"))
}

/// Takes the list `key` out of `table`, which errors name `name`. `None` where there is none.
fn take_list(
    table: &mut dyn TableLike,
    key: &str,
    name: &str,
) -> Result<Option<Vec<String>>, String> {
    table
        .remove(key)
        .map(|item| texts(&item, &format!("{name}.{key}")))
        .transpose()
}

/// Takes the lists out of the profiles in `settings.toml`. `None` where the file has none.
fn take_profiles(settings: &mut DocumentMut) -> Result<Option<Vec<CommandLists>>, String> {
    let name = format!("{SETTINGS_FILE}: {}", PROFILES.join("."));
    let there = settings
        .get(PROFILES[0])
        .and_then(|agents| agents.get(PROFILES[1]))
        .is_some();
    if !there {
        return Ok(None);
    }
    let profiles = table_at(settings, PROFILES).ok_or_else(|| format!("{name} is not a table"))?;
    if !profiles.contains_key(DEFAULT_PROFILE) {
        // ZapNG takes no profile of such a table, so it is no answer to which there are.
        return Err(format!("{name} has no profile {DEFAULT_PROFILE}"));
    }
    profiles
        .iter_mut()
        .map(|(id, profile)| {
            let name = format!("{name}.{}", id.get());
            let profile = profile
                .as_table_like_mut()
                .ok_or_else(|| format!("{name} is not a table"))?;
            Ok(CommandLists {
                allow: take_list(profile, PROFILE_ALLOW, &name)?,
                ask: take_list(profile, PROFILE_ASK, &name)?,
            })
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

/// Takes out of `settings.toml` the lists of a default profile that was never stored.
fn take_old_lists(settings: &mut DocumentMut) -> Result<CommandLists, String> {
    let name = format!("{SETTINGS_FILE}: {}", OLD_LISTS.join("."));
    let Some(table) = table_at(settings, OLD_LISTS) else {
        return Ok(CommandLists::default());
    };
    let mut lists = CommandLists {
        allow: take_list(table, OLD_ALLOW, &name)?,
        ask: take_list(table, OLD_ASK, &name)?,
    };
    if let Some(allow) = &mut lists.allow {
        allow.retain(|entry| !OLD_BUILT_IN_ALLOW.contains(&entry.as_str()));
    }
    Ok(lists)
}

/// A profile in the database.
struct StoredProfile {
    rowid: i64,
    /// What the row holds, as it stands and read.
    data: String,
    object: Map<String, Json>,
    is_default: bool,
    lists: CommandLists,
}

/// The profiles in the database. One that is not in a form ZapNG wrote is left out, as ZapNG
/// itself does.
fn stored_profiles(work: &Work) -> Vec<StoredProfile> {
    let ids: BTreeSet<i64> = work
        .rows(METADATA)
        .iter()
        .filter(|row| row.get("object_type").and_then(Json::as_str) == Some(PROFILE_TYPE))
        .filter_map(|row| row.get("shareable_object_id")?.as_i64())
        .collect();
    work.rows(OBJECTS)
        .iter()
        .filter(|row| {
            row.get("id")
                .and_then(Json::as_i64)
                .is_some_and(|id| ids.contains(&id))
        })
        .filter_map(|row| {
            let data = row.get(DATA)?.as_str()?;
            let object: Map<String, Json> = serde_json::from_str(data).ok()?;
            Some(StoredProfile {
                rowid: row.get("rowid")?.as_i64()?,
                data: data.to_owned(),
                is_default: object.get("is_default_profile").and_then(Json::as_bool) == Some(true),
                lists: CommandLists {
                    allow: stored_list(&object, PROFILE_ALLOW)?,
                    ask: stored_list(&object, PROFILE_ASK)?,
                },
                object,
            })
        })
        .collect()
}

/// The list `key` of a profile in the database, `Some(None)` where it has none. An entry is kept
/// there as `{"AnchoredRegex": "^<entry>$"}`; `None` where one is anything else.
fn stored_list(profile: &Map<String, Json>, key: &str) -> Option<Option<Vec<String>>> {
    let Some(list) = profile.get(key) else {
        return Some(None);
    };
    list.as_array()?
        .iter()
        .map(|entry| {
            let anchored = entry.get("AnchoredRegex")?.as_str()?;
            Some(anchored.strip_prefix('^')?.strip_suffix('$')?.to_owned())
        })
        .collect::<Option<_>>()
        .map(Some)
}

impl StoredProfile {
    /// What takes the lists out of the row, if it has any.
    fn without_lists(mut self) -> Option<Change> {
        if self.lists == CommandLists::default() {
            return None;
        }
        self.object.remove(PROFILE_ALLOW);
        self.object.remove(PROFILE_ASK);
        Some(Change {
            table: OBJECTS,
            rowid: self.rowid,
            column: DATA,
            from: self.data.into(),
            to: Json::Object(self.object).to_string().into(),
        })
    }
}

/// Merges the lists of `profiles` into those in `zap-ng.toml`. A list that is not there yet and
/// would be the one ZapNG starts with is not written, so that ZapNG's goes on applying.
fn set_lists(zap_ng: &mut DocumentMut, profiles: &[CommandLists]) -> Result<(), String> {
    let built_in_ask = BUILT_IN_ASK.map(|command| format!(r"{command}(\s.*)?"));
    let global = CommandLists {
        allow: global_list(zap_ng, ALLOW)?,
        ask: global_list(zap_ng, ASK)?,
    };
    let mut merged = merge_command_lists(&global, profiles, &built_in_ask);
    if profiles.iter().all(|profile| profile.ask.is_none()) {
        // The built-in entries stand for a list a profile left out beside others that have one.
        // Here nobody changed any, or an earlier run took them all.
        merged.ask.clone_from(&global.ask);
    }
    for (key, old, new, built_in) in [
        (ALLOW, global.allow, merged.allow, &[][..]),
        (ASK, global.ask, merged.ask, &built_in_ask[..]),
    ] {
        let Some(new) = new else { continue };
        if old.as_ref() == Some(&new) || (old.is_none() && is_same_set(&new, built_in)) {
            continue;
        }
        set_list(zap_ng, key, &new)?;
    }
    Ok(())
}

fn is_same_set(a: &[String], b: &[String]) -> bool {
    a.iter().collect::<BTreeSet<_>>() == b.iter().collect::<BTreeSet<_>>()
}

/// Gives the deny list its present name. An empty one is what every user had before adding a
/// command, and gives way to the entries ZapNG starts with.
fn rename_deny_list(zap_ng: &mut DocumentMut) -> Result<(), String> {
    let Some(agent) = zap_ng.get_mut(AGENT).and_then(Item::as_table_like_mut) else {
        return Ok(());
    };
    let old = take_list(agent, OLD_DENY, &format!("{ZAP_NG_FILE}: {AGENT}"))?;
    let Some(old) = old.filter(|old| !old.is_empty()) else {
        return Ok(());
    };
    let deny = global_list(zap_ng, DENY)?;
    if let Some(deny) = union(deny.as_deref(), [old.as_slice()].into_iter()) {
        set_list(zap_ng, DENY, &deny)?;
    }
    Ok(())
}

/// The list `key` that holds for every profile. `None` where `zap-ng.toml` has none.
fn global_list(zap_ng: &DocumentMut, key: &str) -> Result<Option<Vec<String>>, String> {
    zap_ng
        .get(AGENT)
        .and_then(|agent| agent.get(key))
        .map(|list| texts(list, &format!("{ZAP_NG_FILE}: {AGENT}.{key}")))
        .transpose()
}

fn set_list(zap_ng: &mut DocumentMut, key: &str, entries: &[String]) -> Result<(), String> {
    let mut list = Array::new();
    for entry in entries {
        let mut entry = Value::from(entry);
        entry.decor_mut().set_prefix("\n  ");
        list.push_formatted(entry);
    }
    if !list.is_empty() {
        list.set_trailing_comma(true);
        list.set_trailing("\n");
    }
    let agent = zap_ng
        .entry(AGENT)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or_else(|| format!("{ZAP_NG_FILE}: {AGENT} is not a table"))?;
    match agent.get_mut(key) {
        // A comment above the key stays.
        Some(there) => *there = value(list),
        None => {
            agent.insert(key, value(list));
        }
    }
    Ok(())
}

/// Replaces each of `files` whose text is another now, in this order, once all of them are
/// written under other names.
fn replace_files(files: &[(&Path, &str, String)]) -> Result<(), String> {
    let mut unfinished = Vec::new();
    let mut result = Ok(());
    for (path, name, text) in files {
        if std::fs::read_to_string(path).is_ok_and(|there| there == *text)
            || (text.is_empty() && !path.exists())
        {
            continue;
        }
        let target = linked_file(path);
        let mut new = target.clone().into_os_string();
        new.push(".migrating");
        let new = PathBuf::from(new);
        result = write_file(&new, text).map_err(|error| format!("{name}: {error}"));
        unfinished.push((new, target, *name));
        if result.is_err() {
            break;
        }
    }
    for (new, target, name) in &unfinished {
        if result.is_ok() {
            result = std::fs::rename(new, target).map_err(|error| format!("{name}: {error}"));
        }
    }
    if result.is_err() {
        for (new, ..) in &unfinished {
            let _ = std::fs::remove_file(new);
        }
    }
    result
}

/// The file that stands at `path`: what it links to, where it is a link, which so stays one.
fn linked_file(path: &Path) -> PathBuf {
    match (std::fs::read_link(path), path.parent()) {
        (Ok(target), Some(directory)) => directory.join(target),
        _ => path.to_owned(),
    }
}

/// A pair of lists. An entry is a regular expression without anchors, as the settings files
/// write it. `None` is a list that is not in the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct CommandLists {
    /// Commands that run without asking.
    allow: Option<Vec<String>>,
    /// Commands that are asked about.
    ask: Option<Vec<String>>,
}

/// The global lists that hold every entry of `global`, the global lists in the file now, and of
/// `profiles`: no entry twice, those of `global` first, then the profiles' in their order.
///
/// A profile without an ask list in the file has `built_in_ask`, the entries the application
/// gives such a profile. The global ask list has no such stand-in: written nowhere yet, it holds
/// nothing the user chose, and its default entries would come back to a user who had removed
/// them from every profile. A list that is in neither place stays `None`, so that its default
/// goes on applying.
fn merge_command_lists(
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
