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
//!
//! What is stored is compared with what its release publishes after a download and whenever the
//! settings page is opened. A file that is not the release's is of no use from then on, and
//! only the user has it downloaded again.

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
    Component, GitHubReleases, Package, Refusal, Signature, Store, StoredFile, Unknown,
    Verification,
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
    Downloaded,
    /// Stored, but not what the release published: it is not used.
    Refused(Refusal),
    /// Stored, but of another version than the app's.
    Outdated,
    Failed(Failure),
}

/// How far the comparison of a stored file with its release is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// Not begun: nobody has looked yet.
    NotBegun,
    Running,
    Done(Verification),
}

/// The file that is stored of a package, of use or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileOnDisk {
    /// The release it comes from.
    pub tag: String,
    pub size: u64,
    /// Of the bytes on disk, unless they can't be read.
    pub sha256: Option<String>,
    /// Whether it is of the app's version.
    pub is_wanted: bool,
    pub check: Check,
}

impl FileOnDisk {
    fn new(file: &StoredFile) -> Self {
        Self {
            tag: file.tag.clone(),
            size: file.size,
            sha256: file.sha256.clone(),
            is_wanted: file.is_wanted,
            check: match file.refusal {
                Some(refusal) => Check::Done(Verification::Refused(refusal)),
                None => Check::NotBegun,
            },
        }
    }

    pub fn version(&self) -> &str {
        zap_ng_components::version_of(&self.tag)
    }
}

/// A package with its state.
pub struct Entry {
    pub package: Package,
    pub state: State,
    /// What is stored of it, also what is of no use to the app.
    pub file: Option<FileOnDisk>,
    /// The download or the check that is running.
    running: Option<SpawnedFutureHandle>,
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
            file: None,
            running: None,
            step: 0,
            in_use: Arc::default(),
        }
    }

    /// Ends the download or the check that is running, if one is, and begins a new step.
    fn begin(&mut self) -> u64 {
        if let Some(running) = self.running.take() {
            running.abort();
        }
        self.step += 1;
        self.step
    }

    /// Takes what the store holds. Returns whether it is to be updated.
    fn found(&mut self, on_disk: Option<StoredFile>) -> bool {
        let Some(file) = on_disk else {
            self.file = None;
            // What went wrong with a first download stays to be read.
            if !matches!(self.state, State::Failed(_)) {
                self.state = State::NotDownloaded;
            }
            return false;
        };
        self.file = Some(FileOnDisk::new(&file));
        if file.is_wanted {
            self.state = match file.refusal {
                Some(refusal) => State::Refused(refusal),
                None => State::Downloaded,
            };
            return false;
        }
        // An update the user cancelled is not begun again on its own.
        let was_cancelled = self.state == State::Outdated;
        self.state = State::Outdated;
        !was_cancelled
    }

    /// Takes what the comparison of the stored file with its release came to.
    fn compared(&mut self, file: &StoredFile, verification: Verification) {
        let is_wanted = self.file.as_ref().is_some_and(|file| file.is_wanted);
        self.file = Some(FileOnDisk {
            check: Check::Done(verification),
            is_wanted,
            ..FileOnDisk::new(file)
        });
        if !is_wanted {
            return;
        }
        match verification {
            Verification::Verified | Verification::Unknown(_) => self.state = State::Downloaded,
            // Why a new copy could not be had stays to be read.
            Verification::Refused(_) if matches!(self.state, State::Failed(_)) => {}
            Verification::Refused(refusal) => self.state = State::Refused(refusal),
        }
    }

    /// Whether its file can still turn out to be the release's: one that does not even match
    /// what is stored with it can't.
    fn is_worth_a_check(&self) -> bool {
        let damaged = Check::Done(Verification::Refused(Refusal::Damaged));
        self.file.as_ref().is_some_and(|file| file.check != damaged)
    }

    /// Whether its file could not be compared for want of an answer.
    fn lacks_an_answer(&self) -> bool {
        let no_answer = Check::Done(Verification::Unknown(Unknown::NoAnswer));
        self.file
            .as_ref()
            .is_some_and(|file| file.check == no_answer)
    }

    /// Whether this is an update that failed, which is tried again without being asked for.
    fn is_failed_update(&self) -> bool {
        self.file.is_some() && matches!(self.state, State::Failed(_))
    }
}

/// Whether a look at the store goes on to ask the releases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Compare {
    Yes,
    No,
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
                model.ask_again(ctx);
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
        // Nobody sees what a comparison would find: the page makes it when it is opened, and an
        // install before it sends anything.
        model.look_at_all(Compare::No, ctx);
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

    /// Looks at the store again, as files may have come, gone and changed without this model,
    /// and compares what is there with its releases.
    pub fn refresh(&mut self, ctx: &mut ModelContext<Self>) {
        self.look_at_all(Compare::Yes, ctx);
    }

    fn look_at_all(&mut self, compare: Compare, ctx: &mut ModelContext<Self>) {
        let packages: Vec<Package> = self
            .entries
            .iter()
            .filter(|entry| !matches!(entry.state, State::Downloading { .. }))
            .map(|entry| entry.package.clone())
            .collect();
        for package in packages {
            self.look(package, self.updates_itself, compare, ctx);
        }
    }

    /// Finds out what the store has of `package` and, with `update`, downloads it again if it
    /// is outdated.
    fn look(
        &mut self,
        package: Package,
        update: bool,
        compare: Compare,
        ctx: &mut ModelContext<Self>,
    ) {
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
                } else if compare == Compare::Yes {
                    model.compare(&package, ctx);
                }
                ctx.notify();
            },
        );
    }

    /// Compares the stored file of `package` with what its release publishes, as a part of the
    /// step that is under way.
    fn compare(&mut self, package: &Package, ctx: &mut ModelContext<Self>) {
        let store = self.store.clone();
        let Some(entry) = self
            .entry_mut(package)
            .filter(|entry| entry.is_worth_a_check())
        else {
            return;
        };
        let step = entry.step;
        let in_use = entry.in_use.clone();
        let Some(file) = &mut entry.file else {
            return;
        };
        // One that was refused is shown so until the release vouches for it.
        if !matches!(file.check, Check::Done(Verification::Refused(_))) {
            file.check = Check::Running;
        }
        let tag = file.tag.clone();
        let (compared, finished) = (package.clone(), package.clone());
        let running = ctx.spawn(
            async move {
                // The store stays free meanwhile: an answer may take long.
                let published = store.published(&compared, &tag, &GitHubReleases).await;
                let _in_use = in_use.lock().await;
                store.compare(&compared, &tag, &published)
            },
            move |model, compared, ctx| {
                let Some(entry) = model
                    .entry_mut(&finished)
                    .filter(|entry| entry.step == step)
                else {
                    return;
                };
                entry.running = None;
                match compared {
                    Some((file, verification)) => entry.compared(&file, verification),
                    // It went without this model.
                    None => {
                        entry.found(None);
                    }
                }
                ctx.notify();
            },
        );
        if let Some(entry) = self.entry_mut(package) {
            entry.running = Some(running);
        }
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
                entry.running = None;
                match result {
                    Ok(stored) => {
                        entry.found(Some(stored.into()));
                    }
                    Err(error) => {
                        log::warn!("Could not download {finished:?}: {error:#}");
                        entry.state = State::Failed(Failure::of(&error));
                        if entry.is_failed_update() {
                            model.retry_failed_updates_later(ctx);
                        }
                    }
                }
                // What came, or what stays in its place.
                model.compare(&finished, ctx);
                ctx.notify();
            },
        );
        if let Some(entry) = self.entry_mut(package) {
            entry.running = Some(download);
        }
        ctx.notify();
    }

    /// Ends the download of `package` that is running. What was stored before stays.
    pub fn cancel(&mut self, package: &Package, ctx: &mut ModelContext<Self>) {
        self.look(package.clone(), false, Compare::Yes, ctx);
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
                        entry.file = None;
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
            self.look(package, true, Compare::Yes, ctx);
        }
    }

    /// Compares the files again whose releases gave no answer.
    fn ask_again(&mut self, ctx: &mut ModelContext<Self>) {
        let packages: Vec<Package> = self
            .entries
            .iter()
            .filter(|entry| entry.state == State::Downloaded && entry.lacks_an_answer())
            .map(|entry| entry.package.clone())
            .collect();
        for package in packages {
            self.look(package, false, Compare::Yes, ctx);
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
