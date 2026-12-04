// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The application's SSH profiles: read once at start, changed only through this model, which
//! writes every change to disk and tells the views.

use std::path::PathBuf;

use warpui::{Entity, ModelContext, SingletonEntity};
use zap_ng_ssh_manager::profiles::sync::delete_profile_secrets;
use zap_ng_ssh_manager::profiles::{
    import_openssh_profiles, load_profiles, load_state, migrate_legacy_hosts, read_legacy_hosts,
    save_profiles, save_state, template_profile, LegacyHosts, ManagerState, Profile,
    ProfilesDocument, PROFILES_FILE_NAME, STATE_FILE_NAME,
};
use zap_ng_ssh_manager::{KeychainSecretStore, SshSecretStore};

pub struct SshProfiles {
    document: ProfilesDocument,
    state: ManagerState,
    /// The template and the hosts of `~/.ssh/config`.
    builtins: Vec<Profile>,
    profiles_path: PathBuf,
    state_path: PathBuf,
    /// Why the profiles file could not be read. While it is set nothing is written, so that a
    /// file the user damaged by hand is not replaced by an empty one.
    load_error: Option<String>,
    /// Where the profiles' secrets are kept: the keychain.
    secrets: Box<dyn SshSecretStore>,
}

#[derive(Clone, Debug)]
pub enum SshProfilesEvent {
    /// The profiles, the groups, the options or the built-in profiles changed.
    Changed,
    /// The recent profiles or the folded groups changed.
    StateChanged,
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

impl SshProfiles {
    /// Reads the profiles and the state from the configuration and state directories. The
    /// hosts of the earlier SSH manager are added as profiles the first time.
    pub fn new() -> Self {
        Self::load(
            warp_core::paths::config_local_dir().join(PROFILES_FILE_NAME),
            warp_core::paths::state_dir().join(STATE_FILE_NAME),
            legacy_hosts_in_database(),
            read_builtins(),
        )
    }

    /// The profiles kept under `directory`, with no built-in ones: for the tests of the views.
    #[cfg(test)]
    pub(crate) fn in_directory(directory: &std::path::Path) -> Self {
        Self::load(
            directory.join(PROFILES_FILE_NAME),
            directory.join(STATE_FILE_NAME),
            None,
            Vec::new(),
        )
    }

    pub(super) fn load(
        profiles_path: PathBuf,
        state_path: PathBuf,
        legacy: Option<LegacyHosts>,
        builtins: Vec<Profile>,
    ) -> Self {
        let (document, load_error) = match load_profiles(&profiles_path) {
            Ok(document) => (document, None),
            Err(error) => {
                log::error!("ssh profiles: {error}");
                (ProfilesDocument::default(), Some(error.to_string()))
            }
        };
        let state = load_state(&state_path)
            .inspect_err(|error| log::warn!("ssh profiles: {error}"))
            .unwrap_or_default();
        let mut model = Self {
            document: ProfilesDocument::default(),
            state,
            builtins,
            profiles_path,
            state_path,
            load_error,
            secrets: Box::new(KeychainSecretStore),
        };
        model.document = document;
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
            log::warn!("ssh profiles: {error}");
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
            directory.join(PROFILES_FILE_NAME),
            directory.join(STATE_FILE_NAME),
            None,
            builtins,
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
        let profiles_path = directory.join(PROFILES_FILE_NAME);
        save_profiles(&profiles_path, &document).expect("the profiles file can be written");
        Self::load(
            profiles_path,
            directory.join(STATE_FILE_NAME),
            None,
            builtins,
        )
    }

    /// A model without profiles, for tests of views that only need one to exist. Its files,
    /// written when something changes it, go to a directory of its own.
    #[cfg(test)]
    pub fn mock() -> Self {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-ssh-profiles-test-{}", uuid::Uuid::new_v4()));
        Self::load(
            directory.join(PROFILES_FILE_NAME),
            directory.join(STATE_FILE_NAME),
            None,
            vec![zap_ng_ssh_manager::profiles::template_profile()],
        )
    }

    /// Keeps the profiles' secrets in `secrets` and not in the keychain.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn set_secret_store(&mut self, secrets: Box<dyn SshSecretStore>) {
        self.secrets = secrets;
    }

    fn save(&self) {
        if self.load_error.is_some() {
            return;
        }
        if let Err(error) = save_profiles(&self.profiles_path, &self.document) {
            log::error!("ssh profiles: {error}");
        }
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

    /// Why the profiles file could not be read, if it could not.
    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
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
            log::warn!("ssh profiles: {error}");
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

    /// Reads the profiles file again, after something else wrote it (a download of the
    /// settings sync), and tells the views.
    pub fn reload(&mut self, ctx: &mut ModelContext<Self>) {
        match load_profiles(&self.profiles_path) {
            Ok(document) => {
                self.document = document;
                self.load_error = None;
            }
            Err(error) => {
                log::error!("ssh profiles: {error}");
                self.load_error = Some(error.to_string());
            }
        }
        ctx.emit(SshProfilesEvent::Changed);
    }

    /// Where the profiles are stored.
    pub fn profiles_path(&self) -> &std::path::Path {
        &self.profiles_path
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
