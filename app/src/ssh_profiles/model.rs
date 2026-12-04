// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The application's SSH profiles: read once at start, changed only through this model, which
//! writes every change to disk and tells the views.

use std::path::PathBuf;

use warpui::{Entity, ModelContext, SingletonEntity};
use zap_ng_ssh_manager::profiles::sync::delete_profile_secrets;
use zap_ng_ssh_manager::profiles::{
    LegacyHosts, ManagerState, PROFILES_FILE_NAME, Profile, ProfilesDocument, STATE_FILE_NAME,
    import_openssh_profiles, load_profiles, load_state, migrate_legacy_hosts, save_profiles,
    save_state, template_profile,
};
use zap_ng_ssh_manager::{KeychainSecretStore, SshRepository, SshSecretStore};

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

/// What the earlier SSH manager stored in the database.
fn read_legacy_hosts() -> Option<LegacyHosts> {
    zap_ng_ssh_manager::with_conn(|conn| {
        let nodes = SshRepository::list_nodes(conn)?;
        let mut servers = Vec::new();
        for node in &nodes {
            if let Some(server) = SshRepository::get_server(conn, &node.id)? {
                servers.push(server);
            }
        }
        let credentials = SshRepository::list_onekey_credentials(conn)?;
        Ok(LegacyHosts {
            nodes,
            servers,
            credentials,
        })
    })
    .inspect_err(|error| log::warn!("ssh profiles: could not read the earlier hosts: {error}"))
    .ok()
}

impl SshProfiles {
    /// Reads the profiles and the state from the configuration and state directories. The
    /// hosts of the earlier SSH manager are added as profiles the first time.
    pub fn new() -> Self {
        Self::load(
            warp_core::paths::config_local_dir().join(PROFILES_FILE_NAME),
            warp_core::paths::state_dir().join(STATE_FILE_NAME),
            read_legacy_hosts(),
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
        let (mut document, load_error) = match load_profiles(&profiles_path) {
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
        if model.load_error.is_none() {
            // Only what was not turned into profiles before: a profile deleted since stays so.
            let legacy = legacy
                .map(|legacy| legacy.without(&model.state.migrated))
                .filter(|legacy| legacy.ids().next().is_some());
            if let Some(legacy) = legacy {
                migrate_legacy_hosts(&mut document, &legacy, &local_user());
                model.document = document.clone();
                model.save();
                model
                    .state
                    .migrated
                    .extend(legacy.ids().map(str::to_string));
                if let Err(error) = save_state(&model.state_path, &model.state) {
                    log::warn!("ssh profiles: {error}");
                }
            }
        }
        model.document = document;
        model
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
