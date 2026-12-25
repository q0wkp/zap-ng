// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Migration 2: the SSH hosts, folders and shared credentials that an earlier SSH manager, or
//! Zap in an imported install, kept in the database, into profiles, groups and shared
//! credentials in the directory `ssh/`.
//!
//! Each keeps its id, so that the secrets saved under it stay its own. The rows are left in the
//! database: nothing reads them but this step, which notes in the profile manager's state file
//! what it took from them (`migrated`), so that what the user deleted since does not come back.
//! After an import, the secrets Zap saved for the hosts are copied too, each under its id. Only
//! the passphrase of a private key is not: ZapNG keeps it for the key, whichever hosts use it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use toml_edit::{value, Array, ArrayOfTables, DocumentMut, Item, Table, TableLike, Value};

use crate::directory_names::{create_free_directory, directory_name, free_name};
use crate::migrations::{ConfigFile, ConfigFiles, Row, Work};
use crate::ssh_profiles::{
    has_single_file, parse_error, write_file, CONFIG_DIRECTORIES, DIRECTORY, SINGLE_FILE,
    UNFINISHED_DIRECTORY,
};

/// The directories that hold ZapNG's state: Linux's, and macOS's.
const STATE_DIRECTORIES: &[&str] = &[
    ".local/state/zap-ng",
    "Library/Application Support/dev.q0wkp.zapng",
];

const MANAGER_FILE: &str = "manager.toml";
const PROFILE_FILE: &str = "profile.toml";
const STATE_FILE: &str = "ssh-profiles-state.toml";
/// The key of the state file that lists the ids taken from the database.
const MIGRATED: &str = "migrated";

/// The file, in the plugin's working directory, that says an import has run and the secrets of
/// the imported hosts are still to be copied.
const SECRETS_PENDING_FILE: &str = "ssh-secrets-pending";
/// The keychain service Zap saved the secrets of its SSH hosts under.
const ZAP_SSH_SERVICE: &str = "zap.ssh";
/// The secrets that ZapNG keeps as Zap does, under `<id>:<kind>` of a host or a shared
/// credential.
const SECRET_KINDS: &[&str] = &["password", "root_password", "onekey_password"];

/// Notes that an import brings a database, for the secrets of its hosts to be copied.
pub fn note_import(work_dir: &Path) -> std::io::Result<()> {
    std::fs::write(work_dir.join(SECRETS_PENDING_FILE), "")
}

pub fn add_database_hosts(work: &mut Work) -> Result<(), String> {
    let machine = work.machine;
    let config = first_directory(machine.home, CONFIG_DIRECTORIES);
    let mut hosts = Hosts::read(work);
    let ids: Vec<String> = hosts.ids().map(str::to_owned).collect();
    let keys = hosts.keys();
    // Each server is written and each id has secrets to copy.
    let parts = hosts.servers.len() + ids.len();
    let servers = hosts.servers.len();

    if !ids.is_empty() {
        let state_path = first_directory(machine.home, STATE_DIRECTORIES).join(STATE_FILE);
        let mut state = read_document(&state_path, STATE_FILE)?;
        let mut migrated = migrated_ids(&state)?;
        hosts.leave_out(&migrated);
        if hosts.ids().next().is_some() {
            let written = |count| work.reach(count, parts);
            add(
                &config,
                machine.config_files,
                &hosts,
                machine.user,
                &written,
            )?;
            // Only now: whatever stops the step before this has it add what is still missing.
            migrated.extend(ids.iter().cloned());
            state[MIGRATED] = value(migrated.into_iter().collect::<Array>());
            replace_file(&state_path, &state.to_string())
                .map_err(|error| format!("{STATE_FILE}: {error}"))?;
        }
    }

    let pending = machine.work_dir.join(SECRETS_PENDING_FILE);
    if pending.exists() {
        let kept = Kept::read(machine.home, machine.config_files)?;
        let failed = |error| format!("the passwords saved in Zap can't be copied: {error}");
        for (index, id) in ids.iter().enumerate() {
            if kept.ids.contains(id) {
                for kind in SECRET_KINDS {
                    (machine.copy_ssh_secret)(ZAP_SSH_SERVICE, &format!("{id}:{kind}"))
                        .map_err(failed)?;
                }
            }
            work.reach(servers + index + 1, parts);
        }
        // A key has one passphrase, so the first that was saved for it does, and Zap's others
        // are not even read: the system may ask the user about each.
        let mut done = BTreeSet::new();
        for (id, key) in &keys {
            if kept.ids.contains(id)
                && kept.keys.contains(key)
                && !done.contains(key)
                && (machine.copy_ssh_passphrase)(ZAP_SSH_SERVICE, id, key).map_err(failed)?
            {
                done.insert(key);
            }
        }
        std::fs::remove_file(&pending)
            .map_err(|error| format!("{SECRETS_PENDING_FILE}: {error}"))?;
    }
    Ok(())
}

/// The first of `directories` there is under `home`: the host offers the ones of its own
/// system alone.
pub(crate) fn first_directory(home: &Path, directories: &[&str]) -> PathBuf {
    directories
        .iter()
        .map(|directory| home.join(directory))
        .find(|path| path.is_dir())
        .unwrap_or_else(|| home.join(directories[0]))
}

struct Folder {
    id: String,
    name: String,
    /// The id of the folder it is in; empty at the top.
    parent: String,
}

enum Login {
    Password,
    /// With the key at a path; empty for the keys ssh tries by itself.
    Key(String),
    /// With the shared credential of an id.
    Shared(String),
}

struct Server {
    id: String,
    name: String,
    folder: String,
    host: String,
    port: u16,
    /// Empty for the login name on this computer.
    user: String,
    login: Login,
    /// Typed once the shell is open.
    startup_command: String,
    zmx_session: String,
    notes: String,
}

struct Credential {
    id: String,
    label: String,
    username: String,
    kind: &'static str,
    key_path: String,
}

/// What the tables hold. A row with a value no version wrote is left out, and so is a server
/// that has nothing to connect to.
#[derive(Default)]
struct Hosts {
    folders: Vec<Folder>,
    servers: Vec<Server>,
    credentials: Vec<Credential>,
}

/// A text of a row; empty where the column is null or the table of that version has no such
/// column.
fn text(row: &Row, column: &str) -> String {
    row.get(column)
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_owned()
}

impl Hosts {
    fn read(work: &Work) -> Self {
        let mut hosts = Self::default();
        let mut nodes: Vec<&Row> = work.rows("ssh_nodes").iter().collect();
        nodes.sort_by_key(|node| {
            (
                text(node, "parent_id"),
                node.get("sort_order").and_then(|order| order.as_i64()),
            )
        });
        for node in nodes {
            let (id, name, parent) = (
                text(node, "id"),
                text(node, "name"),
                text(node, "parent_id"),
            );
            if id.is_empty() {
                continue;
            }
            match text(node, "kind").as_str() {
                "folder" => hosts.folders.push(Folder { id, name, parent }),
                "server" => {
                    let row = work
                        .rows("ssh_servers")
                        .iter()
                        .find(|row| text(row, "node_id") == id);
                    hosts
                        .servers
                        .extend(row.and_then(|row| Server::read(id, name, parent, row)));
                }
                _ => {}
            }
        }
        for row in work.rows("ssh_onekey_credentials") {
            let kind = match row.get("kind").map(|kind| kind.as_str()) {
                // The first version of the table had no other kind.
                None | Some(Some("password")) => "password",
                Some(Some("key")) => "key",
                Some(_) => continue,
            };
            hosts.credentials.push(Credential {
                id: text(row, "id"),
                label: text(row, "label"),
                username: text(row, "username"),
                kind,
                key_path: text(row, "key_path"),
            });
        }
        hosts
    }

    fn ids(&self) -> impl Iterator<Item = &str> {
        let folders = self.folders.iter().map(|folder| folder.id.as_str());
        let servers = self.servers.iter().map(|server| server.id.as_str());
        let credentials = self
            .credentials
            .iter()
            .map(|credential| credential.id.as_str());
        folders.chain(servers).chain(credentials)
    }

    /// The shared credentials and servers that log in with a private key of their own, by id,
    /// each with the key's path. The credentials come first: they are meant for several hosts.
    fn keys(&self) -> Vec<(String, String)> {
        let credentials = self
            .credentials
            .iter()
            .filter(|credential| credential.kind == "key")
            .map(|credential| (&credential.id, &credential.key_path));
        let servers = self
            .servers
            .iter()
            .filter_map(|server| match &server.login {
                Login::Key(path) => Some((&server.id, path)),
                Login::Password | Login::Shared(_) => None,
            });
        credentials
            .chain(servers)
            .filter(|(_, path)| !path.is_empty())
            .map(|(id, path)| (id.clone(), path.clone()))
            .collect()
    }

    fn leave_out(&mut self, ids: &BTreeSet<String>) {
        self.folders.retain(|folder| !ids.contains(&folder.id));
        self.servers.retain(|server| !ids.contains(&server.id));
        self.credentials
            .retain(|credential| !ids.contains(&credential.id));
    }
}

impl Server {
    fn read(id: String, name: String, folder: String, row: &Row) -> Option<Self> {
        Some(Self {
            id,
            name,
            folder,
            host: text(row, "host"),
            port: row.get("port")?.as_u64()?.try_into().ok()?,
            user: text(row, "username"),
            login: match text(row, "auth_type").as_str() {
                "password" => Login::Password,
                "key" => Login::Key(text(row, "key_path")),
                "onekey" => Login::Shared(text(row, "credential_id")),
                _ => return None,
            },
            startup_command: text(row, "startup_command"),
            zmx_session: text(row, "zmx_session"),
            notes: text(row, "notes"),
        })
    }
}

/// The TOML file at `path`, which errors name `name`; empty where there is none. A link that
/// leads to no file is an error: the file may be on a disk that is not there now.
fn read_document(path: &Path, name: &str) -> Result<DocumentMut, String> {
    let text = match std::fs::read(path) {
        Ok(bytes) => {
            String::from_utf8(bytes).map_err(|_| format!("{name} is not valid UTF-8 text"))?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if path.is_symlink() {
                return Err(format!("{name} is a link to a file that does not exist"));
            }
            String::new()
        }
        Err(error) => return Err(format!("{name}: {error}")),
    };
    parse_document(&text, name)
}

/// The text of `manager.toml`, which may be a link to a file elsewhere; empty where there is none.
fn read_manager(files: &dyn ConfigFiles) -> Result<String, String> {
    Ok(files.read(ConfigFile::SshManager)?.unwrap_or_default())
}

/// The TOML document `text`, the file `name` in errors.
pub(crate) fn parse_document(text: &str, name: &str) -> Result<DocumentMut, String> {
    text.parse()
        .map_err(|error| parse_error(name, text, &error))
}

/// Writes the file at `path` whole: under another name first, then moved into place.
fn replace_file(path: &Path, text: &str) -> std::io::Result<()> {
    let mut unfinished = path.as_os_str().to_owned();
    unfinished.push(".migrating");
    let unfinished = PathBuf::from(unfinished);
    let written = write_file(&unfinished, text).and_then(|()| std::fs::rename(&unfinished, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&unfinished);
    }
    written
}

fn migrated_ids(state: &DocumentMut) -> Result<BTreeSet<String>, String> {
    match state.get(MIGRATED) {
        None => Ok(BTreeSet::new()),
        Some(Item::Value(Value::Array(ids))) => Ok(ids
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()),
        Some(_) => Err(format!("{STATE_FILE}: {MIGRATED} is not a list")),
    }
}

/// The tables of the list `key`, however it is written.
fn tables<'a>(document: &'a DocumentMut, key: &str) -> Vec<&'a dyn TableLike> {
    match document.get(key) {
        Some(Item::ArrayOfTables(tables)) => {
            tables.iter().map(|table| table as &dyn TableLike).collect()
        }
        Some(Item::Value(Value::Array(tables))) => tables
            .iter()
            .filter_map(Value::as_inline_table)
            .map(|table| table as &dyn TableLike)
            .collect(),
        _ => Vec::new(),
    }
}

fn id_of(table: &dyn TableLike) -> Option<&str> {
    table.get("id")?.as_str()
}

fn has(document: &DocumentMut, key: &str, id: &str) -> bool {
    tables(document, key)
        .into_iter()
        .any(|table| id_of(table) == Some(id))
}

/// Adds `table` to the list `key`, the way the list is written.
fn push(document: &mut DocumentMut, key: &str, table: Table) -> Result<(), String> {
    match document
        .entry(key)
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()))
    {
        Item::ArrayOfTables(tables) => tables.push(table),
        Item::Value(Value::Array(tables)) => tables.push(table.into_inline_table()),
        _ => return Err(format!("{MANAGER_FILE}: {key} is not a list of tables")),
    }
    Ok(())
}

/// What the directory `ssh/` holds.
#[derive(Default)]
pub(crate) struct Kept {
    /// The names, in lower case, of the profiles' directories.
    names: BTreeSet<String>,
    /// The ids of the profiles.
    profiles: BTreeSet<String>,
    /// The ids that secrets can be saved for: the profiles' and the shared credentials'.
    pub ids: BTreeSet<String>,
    /// The paths of the private keys that the profiles and the credentials name.
    keys: BTreeSet<String>,
    /// What is wrong with a profile that can't be read, such as a link out of the directories the
    /// plugin is given. It stays as it is, and its id is not known.
    pub unreadable: Option<String>,
}

impl Kept {
    /// What there is in the `ssh/` of the home directory `home`.
    pub fn read(home: &Path, files: &dyn ConfigFiles) -> Result<Self, String> {
        let directory = first_directory(home, CONFIG_DIRECTORIES).join(DIRECTORY);
        Self::read_directory(&directory, files)
    }

    fn read_directory(directory: &Path, files: &dyn ConfigFiles) -> Result<Self, String> {
        let mut kept = Self::default();
        let manager = parse_document(&read_manager(files)?, MANAGER_FILE)?;
        for credential in tables(&manager, "credentials") {
            kept.ids.extend(id_of(credential).map(str::to_owned));
            let key = credential.get("key_path").and_then(Item::as_str);
            kept.keys.extend(key.map(str::to_owned));
        }

        let failed = |error: std::io::Error| format!("{DIRECTORY}/profiles: {error}");
        let profiles = directory.join("profiles");
        let entries = match std::fs::read_dir(&profiles) {
            Ok(entries) => entries,
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && !directory.is_symlink()
                    && !profiles.is_symlink() =>
            {
                return Ok(kept);
            }
            Err(error) => return Err(failed(error)),
        };
        for entry in entries {
            let entry = entry.map_err(failed)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            kept.names.insert(name.to_lowercase());
            match entry.path().metadata() {
                Ok(metadata) if metadata.is_dir() => {}
                Ok(_) => continue,
                Err(error) => {
                    kept.unreadable = Some(format!("{DIRECTORY}/profiles/{name}: {error}"));
                    continue;
                }
            }
            let shown = format!("{DIRECTORY}/profiles/{name}/{PROFILE_FILE}");
            match read_document(&entry.path().join(PROFILE_FILE), &shown) {
                Ok(profile) => {
                    if let Some(id) = id_of(profile.as_table()) {
                        kept.profiles.insert(id.to_owned());
                        kept.ids.insert(id.to_owned());
                    }
                    let keys = profile.get("private_keys").and_then(Item::as_array);
                    let keys = keys.into_iter().flatten().filter_map(Value::as_str);
                    kept.keys.extend(keys.map(str::to_owned));
                }
                Err(error) => kept.unreadable = Some(error),
            }
        }
        Ok(kept)
    }
}

/// Every id that the database has for a folder, a server or a shared credential, whether or not
/// it could be taken, and every one that was taken from it.
pub(crate) fn every_id(work: &Work) -> Result<BTreeSet<String>, String> {
    let state = first_directory(work.machine.home, STATE_DIRECTORIES).join(STATE_FILE);
    let mut ids = migrated_ids(&read_document(&state, STATE_FILE)?)?;
    for table in ["ssh_nodes", "ssh_onekey_credentials"] {
        ids.extend(work.rows(table).iter().map(|row| text(row, "id")));
    }
    Ok(ids)
}

/// Adds `hosts` to the directory `ssh/` in the configuration directory `config`, which is made
/// where there is none. What is there under an id already stays as it is.
///
/// Everything is written in a directory beside it first. A new `ssh/` is moved into place whole;
/// into one that is there, `manager.toml` is replaced before the profiles are moved, each of which
/// is whole, and the next run adds those a crash kept out.
///
/// `written` is told how many profiles were written.
fn add(
    config: &Path,
    files: &dyn ConfigFiles,
    hosts: &Hosts,
    local_user: &str,
    written: &dyn Fn(usize),
) -> Result<(), String> {
    let directory = config.join(DIRECTORY);
    let unfinished = config.join(UNFINISHED_DIRECTORY);
    let failed = |error: std::io::Error| format!("{DIRECTORY}: {error}");
    if unfinished.exists() {
        std::fs::remove_dir_all(&unfinished)
            .map_err(|error| format!("{UNFINISHED_DIRECTORY}: {error}"))?;
    }
    let is_new = !directory.exists();
    if is_new && has_single_file(config) {
        // Migration 1 would take a directory made now for its own work.
        return Err(format!("{SINGLE_FILE} has to be converted first"));
    }

    let old_manager = read_manager(files)?;
    let mut manager = parse_document(&old_manager, MANAGER_FILE)?;
    for credential in &hosts.credentials {
        if !has(&manager, "credentials", &credential.id) {
            push(&mut manager, "credentials", credential.table())?;
        }
    }
    let is_group = |manager: &DocumentMut, id: &str| {
        has(manager, "groups", id) || hosts.folders.iter().any(|folder| folder.id == id)
    };
    for folder in &hosts.folders {
        if !has(&manager, "groups", &folder.id) {
            let table = folder.table(is_group(&manager, &folder.parent));
            push(&mut manager, "groups", table)?;
        }
    }
    let Kept {
        names: mut taken,
        profiles: kept,
        ..
    } = Kept::read_directory(&directory, files)?;
    let mut profiles = Vec::new();
    for server in hosts
        .servers
        .iter()
        .filter(|server| !kept.contains(&server.id))
    {
        let name = directory_name(&server.name);
        profiles.push((name, server.table(&manager, local_user)));
    }

    let put_in_place = || -> std::io::Result<()> {
        std::fs::create_dir_all(&unfinished)?;
        let manager = manager.to_string();
        let staged = unfinished.join("profiles");
        let mut names = Vec::new();
        for (name, profile) in profiles {
            let name = create_free_directory(&staged, &name, &mut taken)?;
            write_file(
                &staged.join(&name).join(PROFILE_FILE),
                &DocumentMut::from(profile).to_string(),
            )?;
            names.push(name);
            written(names.len());
        }
        if is_new {
            write_file(&unfinished.join(MANAGER_FILE), &manager)?;
            return std::fs::rename(&unfinished, &directory);
        }
        // What refers to one another is all put into place before a stop.
        files.hold_stop(true);
        if manager != old_manager {
            files
                .replace(&[(ConfigFile::SshManager, manager)])
                .map_err(std::io::Error::other)?;
        }
        let kept = directory.join("profiles");
        std::fs::create_dir_all(&kept)?;
        for name in names {
            let mut free = name.clone();
            // A file system that takes two spellings for one name knows it is there.
            while kept.join(&free).exists() {
                taken.insert(free.to_lowercase());
                free = free_name(&name, &taken);
            }
            std::fs::rename(staged.join(&name), kept.join(&free))?;
        }
        std::fs::remove_dir_all(&unfinished)
    };
    let put = put_in_place();
    files.hold_stop(false);
    put.map_err(|error| {
        let _ = std::fs::remove_dir_all(&unfinished);
        failed(error)
    })
}

impl Folder {
    fn table(&self, has_parent: bool) -> Table {
        let mut table = Table::new();
        table.insert("id", value(&self.id));
        table.insert("name", value(&self.name));
        if has_parent {
            table.insert("parent", value(&self.parent));
        }
        table
    }
}

impl Credential {
    fn table(&self) -> Table {
        let mut table = Table::new();
        table.insert("id", value(&self.id));
        table.insert("label", value(&self.label));
        table.insert("username", value(&self.username));
        table.insert("kind", value(self.kind));
        if !self.key_path.is_empty() {
            table.insert("key_path", value(&self.key_path));
        }
        table
    }
}

impl Server {
    /// The profile's file, in the group that `manager` has for the server's folder, if any.
    /// What the profile would inherit anyway is not written, so that a later change to the
    /// defaults reaches it.
    fn table(&self, manager: &DocumentMut, local_user: &str) -> Table {
        let group = tables(manager, "groups")
            .into_iter()
            .find(|group| id_of(*group) == Some(&self.folder) && !self.folder.is_empty());
        let inherited = |key: &str| {
            let of = |defaults: Option<&Item>| {
                let value = defaults?.as_table_like()?.get(key)?.as_value()?;
                Some(value.clone())
            };
            of(group.and_then(|group| group.get("defaults")))
                .or_else(|| of(manager.get("defaults")))
        };

        let mut table = Table::new();
        table.insert("id", value(&self.id));
        table.insert("name", value(&self.name));
        if group.is_some() {
            table.insert("group", value(&self.folder));
        }
        // Each with the value a profile has where nothing sets it.
        let mut set = |key: &str, setting: Value, otherwise: Value| {
            if !is_same(&inherited(key).unwrap_or(otherwise), &setting) {
                table.insert(key, value(setting));
            }
        };
        set("host", self.host.as_str().into(), "".into());
        set("port", i64::from(self.port).into(), 22.into());
        let user = if self.user.is_empty() {
            local_user
        } else {
            &self.user
        };
        set("user", user.into(), "root".into());
        match &self.login {
            Login::Password => set("auth", "password".into(), "auto".into()),
            Login::Key(path) => {
                set("auth", "public-key".into(), "auto".into());
                if !path.is_empty() {
                    let keys: Array = [path.as_str()].into_iter().collect();
                    set("private_keys", keys.into(), Array::new().into());
                }
            }
            Login::Shared(credential) => set("credential", credential.as_str().into(), "".into()),
        }
        if !self.zmx_session.is_empty() {
            set("zmx_session", self.zmx_session.as_str().into(), "".into());
        }
        if !self.notes.is_empty() {
            set("notes", self.notes.as_str().into(), "".into());
        }
        if !self.startup_command.trim().is_empty() {
            // A script that expects nothing is typed as soon as the shell is open.
            let mut script = Table::new();
            script.insert("expect", value(""));
            script.insert("send", value(&self.startup_command));
            let mut scripts = ArrayOfTables::new();
            scripts.push(script);
            table.insert("scripts", Item::ArrayOfTables(scripts));
        }
        table
    }
}

/// Whether two values of a setting are the same, however they are written. Lists count as
/// different, and are written out.
fn is_same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::String(a), Value::String(b)) => a.value() == b.value(),
        (Value::Integer(a), Value::Integer(b)) => a.value() == b.value(),
        _ => false,
    }
}

#[cfg(test)]
#[path = "ssh_hosts_tests.rs"]
mod tests;
