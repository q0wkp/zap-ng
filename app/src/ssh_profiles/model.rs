// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The application's SSH profiles: read at start, changed through this model, which writes
//! every change to disk and tells the views, and read again when their files change under
//! it (a hand edit, a download of the settings sync).

use std::collections::BTreeMap;
use std::path::PathBuf;

use warpui::{Entity, ModelContext, ModelHandle, SingletonEntity};
use zap_ng_ssh_manager::profiles::sync::delete_profile_secrets;
use zap_ng_ssh_manager::profiles::{
    LegacyHosts, ManagerState, MemoryOwner, Profile, ProfileStore, ProfilesDocument,
    SSH_DIRECTORY_NAME, STATE_FILE_NAME, UnreadableProfile, import_openssh_profiles, load_state,
    migrate_legacy_hosts, read_legacy_hosts, read_memory, save_state, template_profile,
};
use zap_ng_ssh_manager::{KeychainSecretStore, SshSecretStore};

use crate::warp_managed_paths_watcher::{
    WarpManagedPathsWatcher, WarpManagedPathsWatcherEvent, repository_update_touches_prefix,
};

pub struct SshProfiles {
    document: ProfilesDocument,
    state: ManagerState,
    /// The template and the hosts of `~/.ssh/config`.
    builtins: Vec<Profile>,
    /// The profiles directory, and what was last read from or written to each file in it.
    store: ProfileStore,
    state_path: PathBuf,
    /// Why the profiles are not there. While it is set nothing is written, so that a file
    /// the user damaged by hand is not replaced by an empty one.
    load_error: Option<LoadError>,
    /// Why the profiles as an earlier version kept them could not be converted, on this
    /// start.
    not_converted: Option<String>,
    /// Where the profiles' secrets are kept: the keychain.
    secrets: Box<dyn SshSecretStore>,
    /// The memory files as they were last read, by which a change to one is told.
    memories: BTreeMap<MemoryOwner, String>,
}

/// Why the profiles are not there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// `manager.toml` could not be read.
    Unreadable(String),
    /// There is no profiles directory, and what an earlier version kept them in could not be
    /// converted into one. A directory made now would be taken for the converted one.
    NotConverted(String),
}

#[derive(Clone, Debug)]
pub enum SshProfilesEvent {
    /// The profiles, the groups, the options or the built-in profiles changed.
    Changed,
    /// The recent profiles or the folded groups changed.
    StateChanged,
    /// A host's memory file changed, and nothing else.
    MemoryChanged,
}

impl Entity for SshProfiles {
    type Event = SshProfilesEvent;
}

impl SingletonEntity for SshProfiles {}

/// The login ssh uses where nothing names one.
fn local_user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_default()
}

fn read_builtins() -> Vec<Profile> {
    let mut builtins = vec![template_profile()];
    if let Some(home) = dirs::home_dir() {
        builtins.extend(import_openssh_profiles(
            &home.join(".ssh").join("config"),
            &home,
            &local_user(),
        ));
    }
    builtins
}

/// The hosts, folders and shared credentials that the earlier SSH manager, or an imported Zap
/// install, left in the application's database. `None` when the database cannot be read.
pub(crate) fn legacy_hosts_in_database() -> Option<LegacyHosts> {
    use diesel::Connection as _;

    let path = crate::persistence::database_file_path();
    if !path.is_file() {
        return None;
    }
    diesel::sqlite::SqliteConnection::establish(&path.to_string_lossy())
        .map_err(anyhow::Error::from)
        .and_then(|mut conn| Ok(read_legacy_hosts(&mut conn)?))
        .inspect_err(|error| {
            log::warn!("ssh profiles: could not read the earlier hosts: {error:#}")
        })
        .ok()
}

/// The error of a profiles directory `root` that is not there because the profiles of an
/// earlier version could not be converted, for the reason `not_converted`. Once it is there,
/// from a download of the settings sync, it is what counts.
fn not_converted_error(root: &std::path::Path, not_converted: Option<&str>) -> Option<LoadError> {
    let reason = not_converted.filter(|_| !root.exists())?;
    Some(LoadError::NotConverted(reason.to_owned()))
}

impl SshProfiles {
    /// Reads the profiles and the state from the configuration and state directories. The
    /// hosts of the earlier SSH manager are added as profiles the first time.
    pub fn new(ctx: &mut ModelContext<Self>) -> Self {
        ctx.subscribe_to_model(
            &WarpManagedPathsWatcher::handle(ctx),
            Self::handle_files_changed,
        );
        Self::load(
            warp_core::paths::config_local_dir().join(SSH_DIRECTORY_NAME),
            warp_core::paths::state_dir().join(STATE_FILE_NAME),
            legacy_hosts_in_database(),
            read_builtins(),
            crate::plugins::migration_error("ssh").map(str::to_owned),
        )
    }

    /// Reads the profiles again when a file under their directory changed. The model's own
    /// writes come back here too, and read as what it holds.
    fn handle_files_changed(
        &mut self,
        _: ModelHandle<WarpManagedPathsWatcher>,
        event: &WarpManagedPathsWatcherEvent,
        ctx: &mut ModelContext<Self>,
    ) {
        let WarpManagedPathsWatcherEvent::FilesChanged(update) = event;
        let root = self.store.root();
        let canonical = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        if repository_update_touches_prefix(update, root)
            || repository_update_touches_prefix(update, &canonical)
        {
            self.reload(ctx);
        }
    }

    /// The profiles kept under `directory`, with no built-in ones: for the tests of the views.
    #[cfg(test)]
    pub(crate) fn in_directory(directory: &std::path::Path) -> Self {
        Self::load(
            directory.join(SSH_DIRECTORY_NAME),
            directory.join(STATE_FILE_NAME),
            None,
            Vec::new(),
            None,
        )
    }

    /// The model on the profiles directory `root`. `not_converted` is why the profiles of an
    /// earlier version could not be converted into it, if they could not.
    pub(super) fn load(
        root: PathBuf,
        state_path: PathBuf,
        legacy: Option<LegacyHosts>,
        builtins: Vec<Profile>,
        not_converted: Option<String>,
    ) -> Self {
        let (store, document) = ProfileStore::open(&root);
        let (document, load_error) = match document {
            Ok(document) => (
                document,
                not_converted_error(&root, not_converted.as_deref()),
            ),
            Err(error) => {
                log::error!("ssh profiles: {}", error.for_log());
                (
                    ProfilesDocument::default(),
                    Some(LoadError::Unreadable(error.to_string())),
                )
            }
        };
        let state = load_state(&state_path)
            .inspect_err(|error| log::warn!("ssh profiles: {}", error.for_log()))
            .unwrap_or_default();
        let mut model = Self {
            document: ProfilesDocument::default(),
            state,
            builtins,
            store,
            state_path,
            load_error,
            not_converted,
            secrets: Box::new(KeychainSecretStore),
            memories: BTreeMap::new(),
        };
        model.document = document;
        model.memories = model.read_memories();
        if let Some(legacy) = legacy {
            model.add_legacy_hosts(legacy);
        }
        model
    }

    /// Turns the hosts, folders and shared credentials of `legacy` into profiles and groups
    /// of the same ids, so that the secrets saved for them stay theirs, and returns how many
    /// were added. What was turned into profiles before is left out: a profile deleted
    /// since stays so. Nothing is added while the profiles file could not be read.
    fn add_legacy_hosts(&mut self, legacy: LegacyHosts) -> usize {
        if self.load_error.is_some() {
            return 0;
        }
        let legacy = legacy.without(&self.state.migrated);
        let added = legacy.ids().count();
        if added == 0 {
            return 0;
        }
        migrate_legacy_hosts(&mut self.document, &legacy, &local_user());
        self.save();
        self.state.migrated.extend(legacy.ids().map(str::to_string));
        if let Err(error) = save_state(&self.state_path, &self.state) {
            log::warn!("ssh profiles: {}", error.for_log());
        }
        added
    }

    /// Adds the hosts of an imported install as profiles and groups, as
    /// [`Self::add_legacy_hosts`] does, and tells the views.
    pub fn import_legacy_hosts(
        &mut self,
        legacy: LegacyHosts,
        ctx: &mut ModelContext<Self>,
    ) -> usize {
        let added = self.add_legacy_hosts(legacy);
        if added > 0 {
            ctx.emit(SshProfilesEvent::Changed);
        }
        added
    }

    /// A model on files of its own in `directory`, with these built-in profiles and its
    /// secrets in `secrets`.
    #[cfg(test)]
    pub fn for_test(
        directory: &std::path::Path,
        builtins: Vec<Profile>,
        secrets: Box<dyn SshSecretStore>,
    ) -> Self {
        let mut model = Self::load(
            directory.join(SSH_DIRECTORY_NAME),
            directory.join(STATE_FILE_NAME),
            None,
            builtins,
            None,
        );
        model.secrets = secrets;
        model
    }

    /// A model on the files in `directory` holding `document`, for tests.
    #[cfg(test)]
    pub fn for_test_with(
        directory: &std::path::Path,
        document: ProfilesDocument,
        builtins: Vec<Profile>,
    ) -> Self {
        let root = directory.join(SSH_DIRECTORY_NAME);
        zap_ng_ssh_manager::profiles::save_profiles(&root, &document)
            .expect("the profiles can be written");
        Self::load(root, directory.join(STATE_FILE_NAME), None, builtins, None)
    }

    /// A model without profiles, for tests of views that only need one to exist. Its files,
    /// written when something changes it, go to a directory of its own.
    #[cfg(test)]
    pub fn mock() -> Self {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-ssh-profiles-test-{}", uuid::Uuid::new_v4()));
        Self::load(
            directory.join(SSH_DIRECTORY_NAME),
            directory.join(STATE_FILE_NAME),
            None,
            vec![zap_ng_ssh_manager::profiles::template_profile()],
            None,
        )
    }

    /// Keeps the profiles' secrets in `secrets` and not in the keychain.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn set_secret_store(&mut self, secrets: Box<dyn SshSecretStore>) {
        self.secrets = secrets;
    }

    /// Writes the files of what changed. Nothing is written while the profiles could not
    /// be read.
    fn save(&mut self) {
        if self.load_error.is_some() {
            return;
        }
        if let Err(error) = self.store.save(&self.document) {
            log::error!("ssh profiles: {}", error.for_log());
        }
        // A deleted profile's memory went with it: that is this change, not one more.
        self.memories = self.read_memories();
    }

    pub fn document(&self) -> &ProfilesDocument {
        &self.document
    }

    pub fn state(&self) -> &ManagerState {
        &self.state
    }

    pub fn builtins(&self) -> &[Profile] {
        &self.builtins
    }

    /// Why the profiles are not there, if they are not.
    pub fn load_error(&self) -> Option<&LoadError> {
        self.load_error.as_ref()
    }

    /// The profiles' directories that could not be read as profiles: each is left out, and
    /// left as it is on disk.
    pub fn unreadable(&self) -> &[UnreadableProfile] {
        self.store.unreadable()
    }

    /// The stored or built-in profile of that id.
    pub fn find(&self, id: &str) -> Option<&Profile> {
        self.document.profile(id).or_else(|| {
            self.builtins
                .iter()
                .find(|profile| !id.is_empty() && profile.id == id)
        })
    }

    /// Changes the profiles, writes them and tells the views.
    pub fn update<R>(
        &mut self,
        ctx: &mut ModelContext<Self>,
        change: impl FnOnce(&mut ProfilesDocument) -> R,
    ) -> R {
        let result = change(&mut self.document);
        self.save();
        ctx.emit(SshProfilesEvent::Changed);
        result
    }

    /// Changes the state, writes it and tells the views.
    pub fn update_state<R>(
        &mut self,
        ctx: &mut ModelContext<Self>,
        change: impl FnOnce(&mut ManagerState) -> R,
    ) -> R {
        let result = change(&mut self.state);
        if let Err(error) = save_state(&self.state_path, &self.state) {
            log::warn!("ssh profiles: {}", error.for_log());
        }
        ctx.emit(SshProfilesEvent::StateChanged);
        result
    }

    /// Deletes the stored profile `id`, and what the keychain holds for it alone.
    pub fn delete_profile(&mut self, id: &str, ctx: &mut ModelContext<Self>) {
        if self
            .update(ctx, |document| document.delete_profile(id))
            .is_none()
        {
            return;
        }
        if let Err(error) = delete_profile_secrets(self.secrets.as_ref(), id) {
            log::warn!("ssh profiles: could not delete the secrets of a deleted profile: {error}");
        }
    }

    /// Deletes the group `id`. Its own profiles are deleted with it, each with what the
    /// keychain holds for it alone, or left without a group.
    pub fn delete_group(&mut self, id: &str, delete_profiles: bool, ctx: &mut ModelContext<Self>) {
        let deleted = self.update(ctx, |document| document.delete_group(id, delete_profiles));
        for profile in deleted {
            if let Err(error) = delete_profile_secrets(self.secrets.as_ref(), &profile.id) {
                log::warn!(
                    "ssh profiles: could not delete the secrets of a deleted profile: {error}"
                );
            }
        }
    }

    /// Puts `profile` at the head of the recent ones.
    pub fn note_launch(&mut self, profile: &Profile, ctx: &mut ModelContext<Self>) {
        let limit = self.document.options.show_recent_profiles;
        self.update_state(ctx, |state| state.note_launch(profile, limit));
    }

    /// Reads the profiles again, after something else wrote them (a hand edit, a download
    /// of the settings sync), and tells the views when they differ from what is held.
    /// Returns whether they did.
    pub fn reload(&mut self, ctx: &mut ModelContext<Self>) -> bool {
        let changed = self.reload_document(ctx);
        let memories = self.read_memories();
        let memories_changed = memories != self.memories;
        self.memories = memories;
        if memories_changed && !changed {
            ctx.emit(SshProfilesEvent::MemoryChanged);
        }
        changed || memories_changed
    }

    /// The memory file of `owner`, there or not; `None` for a profile that is not stored, and
    /// while the profiles of an earlier version are not converted: the file would make the
    /// directory they are to be converted into.
    pub fn memory_path(&self, owner: &MemoryOwner) -> Option<std::path::PathBuf> {
        if matches!(self.load_error, Some(LoadError::NotConverted(_))) {
            return None;
        }
        self.store.memory_path_of(owner)
    }

    /// The memory files that hold something, by owner.
    fn read_memories(&self) -> BTreeMap<MemoryOwner, String> {
        self.store
            .memory_owners()
            .into_iter()
            .filter_map(|owner| {
                let text = read_memory(&self.store.memory_path_of(&owner)?);
                (!text.trim().is_empty()).then_some((owner, text))
            })
            .collect()
    }

    fn reload_document(&mut self, ctx: &mut ModelContext<Self>) -> bool {
        let unreadable = self.store.unreadable().to_vec();
        let (document, load_error) = match self.store.load() {
            Ok(document) => {
                let error = not_converted_error(self.store.root(), self.not_converted.as_deref());
                (document, error)
            }
            Err(error) => {
                log::error!("ssh profiles: {}", error.for_log());
                // The profiles held stay shown; nothing is written until the file reads.
                (
                    self.document.clone(),
                    Some(LoadError::Unreadable(error.to_string())),
                )
            }
        };
        if document == self.document
            && load_error == self.load_error
            && unreadable == self.store.unreadable()
        {
            return false;
        }
        self.document = document;
        self.load_error = load_error;
        ctx.emit(SshProfilesEvent::Changed);
        true
    }

    /// The directory the profiles are stored in.
    pub fn root(&self) -> &std::path::Path {
        self.store.root()
    }

    /// Reads `~/.ssh/config` again.
    pub fn refresh_builtins(&mut self, ctx: &mut ModelContext<Self>) {
        let builtins = read_builtins();
        if builtins != self.builtins {
            self.builtins = builtins;
            ctx.emit(SshProfilesEvent::Changed);
        }
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
