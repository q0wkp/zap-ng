// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The add-on components on this computer as the app knows them: what is stored, what is being
//! downloaded and what went wrong. The store itself, the downloads and what is trusted are in
//! the crate `zap_ng_components`.
//!
//! After an update of the app, what is stored is of no use to it any more: the desktop app
//! then downloads the new version of each stored package by itself, and tries again when that
//! fails. A package that is not stored is only ever downloaded for the user's click, or to be
//! sent to an SSH host that could not download it.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures::channel::mpsc;
use futures::lock::Mutex;
use remote_server::manager::{RemoteServerManager, RemoteServerManagerEvent};
use remote_server::transport::{InstallSource, ReleaseDownloadError};
use warp_core::execution_mode::AppExecutionMode;
use warpui::r#async::{SpawnedFutureHandle, Timer};
use warpui::{Entity, ModelContext, SingletonEntity};
use zap_ng_components::{
    Component, GitHubReleases, OnDisk, Package, Signature, Store, StoredPackage,
};

use crate::network::{NetworkStatus, NetworkStatusEvent, NetworkStatusKind};

/// How long an update that failed waits for its next try while the network seems to be there.
const RETRY_UPDATE_AFTER: Duration = Duration::from_secs(30 * 60);

/// A download is reported each time this much more of it has come.
const PROGRESS_STEP: u64 = 256 * 1024;

/// The add-on components on this computer. Restoring the factory settings removes them with the
/// rest of the data directory.
pub fn store() -> Store {
    Store::new(store_directory())
}

pub(crate) fn store_directory() -> PathBuf {
    warp_core::paths::data_dir().join("components")
}

/// Why a download, an update or a removal failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No release has a file for the platform.
    NotPublished,
    TimedOut,
    /// The server or the way to it. The log has the error's words.
    Network,
    /// Reading or writing this computer's files.
    Disk(String),
    /// What came is not what the release signed.
    Unverified,
}

impl Failure {
    fn of(error: &anyhow::Error) -> Self {
        for cause in error.chain() {
            match cause.downcast_ref::<ReleaseDownloadError>() {
                Some(ReleaseDownloadError::NotPublished { .. }) => return Self::NotPublished,
                Some(ReleaseDownloadError::TimedOut { .. }) => return Self::TimedOut,
                Some(ReleaseDownloadError::Failed { .. }) => return Self::Network,
                None => {}
            }
            if let Some(error) = cause.downcast_ref::<io::Error>() {
                return Self::Disk(error.to_string());
            }
        }
        Self::Unverified
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Before the store was looked at.
    Unknown,
    NotDownloaded,
    Downloading {
        received: u64,
        total: Option<u64>,
    },
    Downloaded {
        version: String,
        size: u64,
    },
    /// Stored, but damaged or of another version than the app's.
    Outdated,
    Failed(Failure),
}

/// A package with its state.
pub struct Entry {
    pub package: Package,
    pub state: State,
    /// Whether any version of it is stored, also one that is of no use to the app.
    pub is_stored: bool,
    download: Option<SpawnedFutureHandle>,
    /// Counts what was begun for the package, so that what an earlier step finds out is told
    /// from the latest.
    step: u64,
    /// Held by whatever reads or changes the package in the store, one after another: a
    /// cancelled download still holds it until it has gone.
    in_use: Arc<Mutex<()>>,
}

impl Entry {
    fn new(package: Package) -> Self {
        Self {
            package,
            state: State::Unknown,
            is_stored: false,
            download: None,
            step: 0,
            in_use: Arc::default(),
        }
    }

    /// Ends the download that is running, if one is, and begins a new step.
    fn begin(&mut self) -> u64 {
        if let Some(download) = self.download.take() {
            download.abort();
        }
        self.step += 1;
        self.step
    }

    /// Takes what the store holds. Returns whether it is to be downloaded again.
    fn found(&mut self, on_disk: OnDisk) -> bool {
        match on_disk {
            OnDisk::Nothing => {
                self.is_stored = false;
                // What went wrong with a first download stays to be read.
                if !matches!(self.state, State::Failed(_)) {
                    self.state = State::NotDownloaded;
                }
                false
            }
            OnDisk::Usable(stored) => {
                self.stored(&stored);
                false
            }
            OnDisk::Outdated => {
                self.is_stored = true;
                // An update the user cancelled is not begun again on its own.
                let was_cancelled = self.state == State::Outdated;
                self.state = State::Outdated;
                !was_cancelled
            }
        }
    }

    fn stored(&mut self, stored: &StoredPackage) {
        self.is_stored = true;
        self.state = State::Downloaded {
            version: zap_ng_components::version_of(&stored.tag).to_owned(),
            size: stored.size,
        };
    }

    /// Whether this is an update that failed, which is tried again without being asked for.
    fn is_failed_update(&self) -> bool {
        self.is_stored && matches!(self.state, State::Failed(_))
    }
}

pub struct AddOnComponents {
    store: Store,
    entries: Vec<Entry>,
    /// Whether outdated packages are updated without being asked for.
    updates_itself: bool,
    retry_is_due: bool,
}

impl Entity for AddOnComponents {
    type Event = ();
}

impl SingletonEntity for AddOnComponents {}

impl AddOnComponents {
    pub fn new(ctx: &mut ModelContext<Self>) -> Self {
        // A command line run neither shows the components nor lives long enough to update them.
        let updates_itself = AppExecutionMode::as_ref(ctx).can_autoupdate();
        let mut model = Self::with_store(store(), updates_itself);
        if !updates_itself {
            return model;
        }
        ctx.subscribe_to_model(&NetworkStatus::handle(ctx), |model, _, event, ctx| {
            let NetworkStatusEvent::NetworkStatusChanged { new_status } = event;
            if *new_status == NetworkStatusKind::Online {
                model.retry_failed_updates(ctx);
            }
        });
        // Sending the SSH extension to a host may have stored it here.
        ctx.subscribe_to_model(&RemoteServerManager::handle(ctx), |model, _, event, ctx| {
            if matches!(
                event,
                RemoteServerManagerEvent::BinaryInstallComplete {
                    install_source: Some(InstallSource::Client),
                    ..
                }
            ) {
                model.refresh(ctx);
            }
        });
        let store = model.store.clone();
        ctx.spawn(
            async move { store.remove_abandoned_downloads() },
            |_, (), _| {},
        );
        model.refresh(ctx);
        model
    }

    fn with_store(store: Store, updates_itself: bool) -> Self {
        Self {
            store,
            entries: Component::ALL
                .into_iter()
                .flat_map(Component::packages)
                .map(Entry::new)
                .collect(),
            updates_itself,
            retry_is_due: false,
        }
    }

    /// With an empty store in `directory`, which is left alone until a test asks for something.
    #[cfg(test)]
    pub(crate) fn for_test(directory: PathBuf) -> Self {
        Self::with_store(Store::new(directory), false)
    }

    /// The packages, a component's after one another.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn entry_mut(&mut self, package: &Package) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|entry| entry.package == *package)
    }

    /// Looks at the store again: files may have come and gone without this model.
    pub fn refresh(&mut self, ctx: &mut ModelContext<Self>) {
        let packages: Vec<Package> = self
            .entries
            .iter()
            .filter(|entry| !matches!(entry.state, State::Downloading { .. }))
            .map(|entry| entry.package.clone())
            .collect();
        for package in packages {
            self.look(package, self.updates_itself, ctx);
        }
    }

    /// Finds out what the store has of `package` and, with `update`, downloads it again if it
    /// is outdated.
    fn look(&mut self, package: Package, update: bool, ctx: &mut ModelContext<Self>) {
        let store = self.store.clone();
        let Some(entry) = self.entry_mut(&package) else {
            return;
        };
        let step = entry.begin();
        let in_use = entry.in_use.clone();
        let looked_at = package.clone();
        ctx.spawn(
            async move {
                let _in_use = in_use.lock().await;
                store.on_disk(&looked_at, looked_at.wanted_tag())
            },
            move |model, on_disk, ctx| {
                let Some(entry) = model.entry_mut(&package).filter(|entry| entry.step == step)
                else {
                    return;
                };
                if entry.found(on_disk) && update {
                    model.download(&package, ctx);
                }
                ctx.notify();
            },
        );
    }

    /// Downloads `package` for the app's version, in place of what is stored of it.
    pub fn download(&mut self, package: &Package, ctx: &mut ModelContext<Self>) {
        let store = self.store.clone();
        let Some(entry) = self.entry_mut(package) else {
            return;
        };
        let step = entry.begin();
        entry.state = State::Downloading {
            received: 0,
            total: None,
        };
        let in_use = entry.in_use.clone();

        let (progress, reports) = mpsc::unbounded::<(u64, Option<u64>)>();
        let reported = AtomicU64::new(0);
        let on_progress = move |received: u64, total: Option<u64>| {
            let is_due = received == 0
                || Some(received) == total
                || received >= reported.load(Ordering::Relaxed) + PROGRESS_STEP;
            if is_due {
                reported.store(received, Ordering::Relaxed);
                let _ = progress.unbounded_send((received, total));
            }
        };
        let reported_package = package.clone();
        ctx.spawn_stream_local(
            reports,
            move |model, (received, total), ctx| {
                // A report may arrive after the end of its download.
                if let Some(entry) = model.entry_mut(&reported_package)
                    && entry.step == step
                    && matches!(entry.state, State::Downloading { .. })
                {
                    entry.state = State::Downloading { received, total };
                    ctx.notify();
                }
            },
            |_, _| {},
        );

        let (wanted, finished) = (package.clone(), package.clone());
        let download = ctx.spawn(
            async move {
                let _in_use = in_use.lock().await;
                store
                    .obtain(
                        &wanted,
                        wanted.wanted_tag(),
                        Signature::Required,
                        &GitHubReleases,
                        &on_progress,
                    )
                    .await
                    .map(|obtained| obtained.package)
            },
            move |model, result, ctx| {
                let Some(entry) = model
                    .entry_mut(&finished)
                    .filter(|entry| entry.step == step)
                else {
                    return;
                };
                entry.download = None;
                match result {
                    Ok(stored) => entry.stored(&stored),
                    Err(error) => {
                        log::warn!("Could not download {finished:?}: {error:#}");
                        entry.state = State::Failed(Failure::of(&error));
                        if entry.is_failed_update() {
                            model.retry_failed_updates_later(ctx);
                        }
                    }
                }
                ctx.notify();
            },
        );
        if let Some(entry) = self.entry_mut(package) {
            entry.download = Some(download);
        }
        ctx.notify();
    }

    /// Ends the download of `package` that is running. What was stored before stays.
    pub fn cancel(&mut self, package: &Package, ctx: &mut ModelContext<Self>) {
        self.look(package.clone(), false, ctx);
    }

    /// Removes `package` with all its files.
    pub fn remove(&mut self, package: &Package, ctx: &mut ModelContext<Self>) {
        let store = self.store.clone();
        let Some(entry) = self.entry_mut(package) else {
            return;
        };
        let step = entry.begin();
        let in_use = entry.in_use.clone();
        let (removed, package) = (package.clone(), package.clone());
        ctx.spawn(
            async move {
                let _in_use = in_use.lock().await;
                store.remove(&removed)
            },
            move |model, result, ctx| {
                let Some(entry) = model.entry_mut(&package).filter(|entry| entry.step == step)
                else {
                    return;
                };
                match result {
                    Ok(()) => {
                        entry.is_stored = false;
                        entry.state = State::NotDownloaded;
                    }
                    Err(error) => {
                        log::warn!("Could not remove {package:?}: {error}");
                        entry.state = State::Failed(Failure::Disk(error.to_string()));
                    }
                }
                ctx.notify();
            },
        );
    }

    fn retry_failed_updates(&mut self, ctx: &mut ModelContext<Self>) {
        let packages: Vec<Package> = self
            .entries
            .iter()
            .filter(|entry| entry.is_failed_update())
            .map(|entry| entry.package.clone())
            .collect();
        for package in packages {
            self.look(package, true, ctx);
        }
    }

    fn retry_failed_updates_later(&mut self, ctx: &mut ModelContext<Self>) {
        if !self.updates_itself || self.retry_is_due {
            return;
        }
        self.retry_is_due = true;
        ctx.spawn(Timer::after(RETRY_UPDATE_AFTER), |model, _, ctx| {
            model.retry_is_due = false;
            model.retry_failed_updates(ctx);
        });
    }
}

#[cfg(test)]
#[path = "add_on_components_tests.rs"]
mod tests;
