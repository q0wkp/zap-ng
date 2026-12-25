// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Running a plugin's component.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use tokio::io::AsyncWrite;
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Config, Engine, ResourceLimiter, Store, Trap};
use wasmtime_wasi::cli::{IsTerminal, StdoutStream};
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

use crate::config_files::ConfigPaths;
use crate::manifest::{MIGRATE_HOOK, Origin, Plugin};
use crate::run::{OverMemoryLimit, Run, Stopped};

mod bindings {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "plugin",
        imports: { default: async },
        exports: { default: async },
    });
}

pub(crate) use bindings::zap_ng::plugin::host::ConfigFile;
use bindings::zap_ng::plugin::host::{Host, LogLevel};

/// The directory a plugin's own working directory appears at, inside the plugin.
pub const GUEST_WORK_DIR: &str = "/work";
/// The directory the user's home directory appears at, inside the plugin. Only the directories
/// the plugin was granted exist under it.
pub const GUEST_HOME_DIR: &str = "/home";

/// How often a plugin that computes without calling the host gives way, so that it can be
/// stopped.
const EPOCH: Duration = Duration::from_millis(50);

/// How long a call that ended waits for a file operation the plugin had begun.
const FILE_OPERATION_LIMIT: Duration = Duration::from_secs(2);

/// What the application does for plugins that this crate can't do itself.
pub trait HostServices: Send + Sync {
    /// Reads a secret another application stored in the system keychain.
    fn read_secret(&self, service: &str, key: &str) -> Result<Option<String>, String>;
    /// Stores a secret in the application's own keychain entry.
    fn write_secret(&self, key: &str, value: &str) -> Result<(), String>;
    /// Copies the secret another application stored for an SSH host, under `key` in its
    /// keychain service, to where the application keeps those of its SSH profiles, under the
    /// same key. Returns whether there was one.
    fn copy_ssh_secret(&self, service: &str, key: &str) -> Result<bool, String>;
    /// Copies the passphrase another application stored for the SSH host `id` in its keychain
    /// service to where the application keeps that of the private key at `key_path`, unless
    /// there is one already. Returns whether there is one now.
    fn copy_ssh_passphrase(&self, service: &str, id: &str, key_path: &str) -> Result<bool, String>;
    /// Deletes the passphrases that earlier versions of the application kept under the ids of
    /// SSH profiles and shared credentials, without asking the user for anything.
    fn delete_ssh_passphrases(&self, ids: &[String]) -> Result<(), String>;
}

/// Where a plugin's directories are on this machine.
#[derive(Clone, Debug)]
pub struct HostDirs {
    /// The user's home directory, which a manifest's directory grants are relative to.
    pub home: PathBuf,
    /// The directory holding one working directory per plugin.
    pub work: PathBuf,
    /// Where the application keeps, on this machine, what a manifest names by its usual place:
    /// a directory granted for writing, relative to the home directory, and the directory that
    /// stands for it; `None` for one this system has no use for, which is then not offered.
    pub placed: BTreeMap<String, Option<PathBuf>>,
    /// The configuration files the application reads and writes for a plugin that asks for them.
    pub config_files: ConfigPaths,
}

pub struct PluginHost {
    engine: Engine,
    linker: Linker<State>,
    components: Arc<Components>,
    dirs: HostDirs,
    services: Arc<dyn HostServices>,
}

/// The components compiled so far, by their files.
#[derive(Default)]
struct Components(Mutex<BTreeMap<PathBuf, Compiled>>);

/// A component, and the content of its file that it was compiled from.
struct Compiled {
    wasm: Vec<u8>,
    component: Component,
}

impl Components {
    /// The component in the file at `path`. It is compiled unless that very content was before,
    /// so a file that was replaced is noticed whatever its size and times are.
    fn load(&self, engine: &Engine, path: &Path) -> Result<Component> {
        let wasm = std::fs::read(path)?;
        if let Some(compiled) = self.compiled().get(path)
            && compiled.wasm == wasm
        {
            return Ok(compiled.component.clone());
        }
        let component = Component::new(engine, &wasm).map_err(runtime_error)?;
        let compiled = Compiled {
            wasm,
            component: component.clone(),
        };
        self.compiled().insert(path.to_owned(), compiled);
        Ok(component)
    }

    fn compiled(&self) -> MutexGuard<'_, BTreeMap<PathBuf, Compiled>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    plugin_id: String,
    config: String,
    may_use_secrets: bool,
    /// `None` where the plugin did not ask for them in this hook.
    config_files: Option<ConfigPaths>,
    services: Arc<dyn HostServices>,
    run: Run,
    memory: Memory,
}

/// The memory of a plugin: all its linear memories and tables together, in bytes.
struct Memory {
    now: usize,
    /// What the last growth added, taken back when it failed.
    last_growth: usize,
    run: Run,
}

impl Memory {
    fn grow(&mut self, by: usize) -> wasmtime::Result<bool> {
        self.run
            .note_memory(self.now.saturating_add(by))
            .map_err(wasmtime::Error::new)?;
        self.now += by;
        self.last_growth = by;
        Ok(true)
    }

    fn undo_growth(&mut self) {
        self.now -= std::mem::take(&mut self.last_growth);
    }
}

impl ResourceLimiter for Memory {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        self.grow(desired.saturating_sub(current))
    }

    fn memory_grow_failed(&mut self, _error: wasmtime::Error) -> wasmtime::Result<()> {
        self.undo_growth();
        Ok(())
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        // An element is a pointer.
        let elements = desired.saturating_sub(current);
        self.grow(elements.saturating_mul(size_of::<usize>()))
    }

    fn table_grow_failed(&mut self, _error: wasmtime::Error) -> wasmtime::Result<()> {
        self.undo_growth();
        Ok(())
    }
}

impl WasiView for State {
    /// Asked for by every WASI function the plugin calls.
    fn ctx(&mut self) -> WasiCtxView<'_> {
        self.run.note_sign();
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl Host for State {
    async fn log(&mut self, level: LogLevel, message: String) {
        self.run.note_sign();
        let name = match level {
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        };
        self.run.keep_line(name, &message);
        let level = match level {
            LogLevel::Debug => log::Level::Debug,
            LogLevel::Info => log::Level::Info,
            LogLevel::Warn => log::Level::Warn,
            LogLevel::Error => log::Level::Error,
        };
        log::log!(level, "[plugin {}] {message}", self.plugin_id);
    }

    async fn plugin_config(&mut self) -> String {
        self.run.note_sign();
        self.config.clone()
    }

    async fn read_secret(
        &mut self,
        service: String,
        key: String,
    ) -> Result<Option<String>, String> {
        let secret = self
            .with_secrets(move |services| services.read_secret(&service, &key))
            .await?;
        if let Some(secret) = &secret {
            self.run.keep_out(secret);
        }
        Ok(secret)
    }

    async fn write_secret(&mut self, key: String, value: String) -> Result<(), String> {
        self.run.keep_out(&value);
        self.with_secrets(move |services| services.write_secret(&key, &value))
            .await
    }

    async fn copy_ssh_secret(&mut self, service: String, key: String) -> Result<bool, String> {
        self.with_secrets(move |services| services.copy_ssh_secret(&service, &key))
            .await
    }

    async fn copy_ssh_passphrase(
        &mut self,
        service: String,
        id: String,
        key_path: String,
    ) -> Result<bool, String> {
        self.with_secrets(move |services| services.copy_ssh_passphrase(&service, &id, &key_path))
            .await
    }

    async fn delete_ssh_passphrases(&mut self, ids: Vec<String>) -> Result<(), String> {
        self.with_secrets(move |services| services.delete_ssh_passphrases(&ids))
            .await
    }

    // The configuration files are read and written right here, with no point at which a stop
    // could leave them half done.

    async fn read_config_file(&mut self, file: ConfigFile) -> Result<Option<String>, String> {
        self.config_files()?.read(file)
    }

    async fn config_file_modified(&mut self, file: ConfigFile) -> Result<Option<u64>, String> {
        Ok(self.config_files()?.modified(file))
    }

    async fn replace_config_files(
        &mut self,
        files: Vec<(ConfigFile, String)>,
    ) -> Result<(), String> {
        self.config_files()?.replace(&files)
    }

    async fn hold_stop(&mut self, held: bool) {
        self.run.note_sign();
        if self.config_files.is_some() {
            self.run.hold(held);
        }
    }

    async fn progress(&mut self, done: u64, total: u64, step: String) {
        self.run.note_progress(done, total, &step);
    }
}

impl State {
    /// Has the application do something with the keychain, which may ask the user first. That
    /// happens on a thread of its own, so that a stop need not wait for the answer.
    async fn with_secrets<T: Send + 'static>(
        &mut self,
        action: impl FnOnce(&dyn HostServices) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        self.run.note_sign();
        if !self.may_use_secrets {
            return Err("the plugin's manifest doesn't ask for the secrets capability".to_owned());
        }
        let _waiting = self.run.wait();
        let services = self.services.clone();
        on_a_thread(move || action(&*services))
            .await
            .unwrap_or_else(|| Err("the keychain could not be used".to_owned()))
    }

    fn config_files(&self) -> Result<&ConfigPaths, String> {
        self.run.note_sign();
        self.config_files.as_ref().ok_or_else(|| {
            "the plugin's manifest doesn't ask for the configuration files in this hook".to_owned()
        })
    }
}

/// The standard error of a plugin, whose lines are kept with the call's others.
struct GuestStderr(Run);

impl IsTerminal for GuestStderr {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl StdoutStream for GuestStderr {
    fn async_stream(&self) -> Box<dyn AsyncWrite + Send + Sync> {
        Box::new(StderrLines {
            run: self.0.clone(),
            unfinished: Vec::new(),
        })
    }
}

struct StderrLines {
    run: Run,
    unfinished: Vec<u8>,
}

impl StderrLines {
    /// A line longer than this is kept in pieces.
    const MOST: usize = 4096;

    fn keep(&mut self) {
        let line = std::mem::take(&mut self.unfinished);
        if !line.is_empty() {
            self.run
                .keep_line("STDERR", &String::from_utf8_lossy(&line));
        }
    }
}

impl AsyncWrite for StderrLines {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        for byte in bytes {
            if *byte == b'\n' || self.unfinished.len() == Self::MOST {
                self.keep();
            }
            if *byte != b'\n' {
                self.unfinished.push(*byte);
            }
        }
        Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

impl Drop for StderrLines {
    fn drop(&mut self) {
        self.keep();
    }
}

/// Runs `work` on a thread of its own, which is left alone when nobody waits for it any more.
/// `None` when it panicked.
async fn on_a_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    receiver.await.ok()
}

/// Moves the engine's epoch on for as long as it lives, at which a plugin that is computing gives
/// way for a moment.
struct EpochClock(Arc<AtomicBool>);

impl EpochClock {
    fn start(engine: &Engine) -> Self {
        let runs = Arc::new(AtomicBool::new(true));
        let engine = engine.clone();
        std::thread::spawn({
            let runs = runs.clone();
            move || {
                while runs.load(Ordering::Relaxed) {
                    std::thread::sleep(EPOCH);
                    engine.increment_epoch();
                }
            }
        });
        Self(runs)
    }
}

impl Drop for EpochClock {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

impl PluginHost {
    pub fn new(dirs: HostDirs, services: Arc<dyn HostServices>) -> Result<Self> {
        let mut config = Config::new();
        config.wasm_component_model(true);
        // Lets a call be stopped while the plugin computes.
        config.epoch_interruption(true);
        // A trap of a plugin is caught as a Unix signal on the thread it happened on. Wasmtime's
        // default on macOS is a thread of its own that listens on a Mach port and aborts the
        // whole process when that port gives it anything it does not expect, which it did in
        // the signed app on a Mac with System Integrity Protection.
        config.macos_use_mach_ports(false);
        let engine = Engine::new(&config).map_err(runtime_error)?;
        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p2::add_to_linker_async(&mut linker).map_err(runtime_error)?;
        bindings::Plugin::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)
            .map_err(runtime_error)?;
        Ok(Self {
            engine,
            linker,
            components: Arc::default(),
            dirs,
            services,
        })
    }

    /// Calls the plugin for one hook and returns what it answered. Each call runs a fresh
    /// instance, so a plugin keeps nothing in memory between calls; what it wants to keep goes
    /// into its working directory. Its compiled code is kept for as long as this host lives.
    ///
    /// `config` is the plugin's own table of `zap-ng.toml` as TOML text. The call takes as long
    /// as it needs; `run` tells how it is going and stops it, and the call then fails with
    /// [`Stopped`], or with [`OverMemoryLimit`] when it took more memory than `run` gives it.
    pub fn call(
        &self,
        plugin: &Plugin,
        hook: &str,
        payload: &str,
        config: &str,
        run: &Run,
    ) -> Result<String> {
        // The call runs on a thread of its own: its Tokio runtime can't be entered on a thread
        // that is already inside one, as the application's background executor's threads are.
        run.keep_line("HOST", &format!("called for {hook}"));
        let result = std::thread::scope(|scope| {
            scope
                .spawn(|| self.call_on_this_thread(plugin, hook, payload, config, run))
                .join()
                .unwrap_or_else(|_| {
                    Err(anyhow!(
                        "the plugin {} panicked on {hook}",
                        plugin.manifest.id
                    ))
                })
        });
        run.end();
        match &result {
            Ok(_) => run.keep_line("HOST", "done"),
            Err(error) => run.keep_line("HOST", &format!("{error:#}")),
        }
        result
    }

    fn call_on_this_thread(
        &self,
        plugin: &Plugin,
        hook: &str,
        payload: &str,
        config: &str,
        run: &Run,
    ) -> Result<String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .context("can't start the plugin's runtime")?;
        let result = runtime.block_on(async {
            tokio::select! {
                // Asked first at every turn, so that a plugin that is always ready is stopped.
                biased;
                () = run.stopped() => Err(Stopped.into()),
                // Dropping this ends the plugin wherever it is, in a sleep too.
                result = self.call_in_runtime(plugin, hook, payload, config, run) => result,
            }
        });
        // A file operation runs on another thread: whoever reads the files next is not to meet
        // it.
        runtime.shutdown_timeout(FILE_OPERATION_LIMIT);
        if result.is_err() && run.is_stop_requested() {
            let id = &plugin.manifest.id;
            return Err(if run.is_over_memory_limit() {
                log::warn!("Plugin {id} went over its memory limit on {hook}");
                OverMemoryLimit.into()
            } else {
                log::info!("Plugin {id} was stopped on {hook}");
                run.note_stopped();
                Stopped.into()
            });
        }
        run.succeeded();
        result
    }

    async fn call_in_runtime(
        &self,
        plugin: &Plugin,
        hook: &str,
        payload: &str,
        config: &str,
        run: &Run,
    ) -> Result<String> {
        let id = &plugin.manifest.id;
        let component = self.load(plugin, run).await?;
        let mut store = self.store(plugin, hook, config, run)?;
        let _clock = EpochClock::start(&self.engine);
        let answer = async {
            bindings::Plugin::instantiate_async(&mut store, &component, &self.linker)
                .await?
                .call_handle(&mut store, hook, payload)
                .await
        };
        match answer.await {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(message)) => Err(anyhow!("the plugin {id} failed on {hook}: {message}")),
            Err(error) => {
                let crashed = error.is::<Trap>();
                let error = runtime_error(error);
                if crashed {
                    run.note_crash();
                }
                Err(error.context(format!("the plugin {id} stopped on {hook}")))
            }
        }
    }

    /// The plugin's component. Compiling it takes a while and is none of the plugin's doing.
    async fn load(&self, plugin: &Plugin, run: &Run) -> Result<Component> {
        let id = &plugin.manifest.id;
        let wasm_path = plugin
            .wasm_path()
            .ok_or_else(|| anyhow!("the plugin {id} has no component to call"))?;
        let _waiting = run.wait();
        let (engine, components) = (self.engine.clone(), self.components.clone());
        on_a_thread({
            let wasm_path = wasm_path.clone();
            move || components.load(&engine, &wasm_path)
        })
        .await
        .unwrap_or_else(|| Err(anyhow!("compiling it panicked")))
        .with_context(|| format!("can't load {}", wasm_path.display()))
    }

    /// The store a call runs in: everything the plugin has and may use.
    fn store(&self, plugin: &Plugin, hook: &str, config: &str, run: &Run) -> Result<Store<State>> {
        let config_files = plugin
            .manifest
            .capabilities
            .config_files
            .iter()
            .any(|asking| asking == hook)
            .then(|| self.dirs.config_files.clone());
        if hook == MIGRATE_HOOK
            && let Some(config_files) = &config_files
        {
            // One process at a time migrates, and it does so again after it was stopped.
            config_files.remove_unfinished();
        }
        let state = State {
            wasi: self.wasi_ctx(plugin, run)?,
            table: ResourceTable::new(),
            plugin_id: plugin.manifest.id.clone(),
            config: config.to_owned(),
            may_use_secrets: plugin.manifest.capabilities.secrets,
            config_files,
            services: self.services.clone(),
            run: run.clone(),
            memory: Memory {
                now: 0,
                last_growth: 0,
                run: run.clone(),
            },
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|state| &mut state.memory);
        store.set_epoch_deadline(1);
        store.epoch_deadline_async_yield_and_update(1);
        Ok(store)
    }

    fn wasi_ctx(&self, plugin: &Plugin, run: &Run) -> Result<WasiCtx> {
        let work_dir = self.dirs.work.join(&plugin.manifest.id);
        std::fs::create_dir_all(&work_dir)
            .with_context(|| format!("can't create {}", work_dir.display()))?;

        let mut builder = WasiCtxBuilder::new();
        builder.env("HOME", GUEST_HOME_DIR);
        // Where a plugin says why it panics.
        builder.stderr(GuestStderr(run.clone()));
        // Who the user is is no business of a plugin the user installed.
        if plugin.origin == Origin::Bundled
            && let Some(user) = ["USER", "LOGNAME"]
                .iter()
                .find_map(|name| std::env::var(name).ok())
        {
            builder.env("USER", user);
        }
        builder
            .preopened_dir(&work_dir, GUEST_WORK_DIR, FsPerms::ReadWrite)
            .map_err(runtime_error)?;
        let capabilities = &plugin.manifest.capabilities;
        // A directory granted for writing is created; one granted for reading is offered only
        // if it exists.
        for grant in &capabilities.write {
            let host_dir = match self.dirs.placed.get(grant) {
                Some(Some(placed)) => placed.clone(),
                Some(None) => continue,
                None => self.dirs.home.join(grant),
            };
            std::fs::create_dir_all(&host_dir)
                .with_context(|| format!("can't create {}", host_dir.display()))?;
            builder
                .preopened_dir(&host_dir, guest_path(grant), FsPerms::ReadWrite)
                .map_err(runtime_error)?;
        }
        for grant in &capabilities.read {
            let host_dir = self.dirs.home.join(grant);
            if host_dir.is_dir() && !capabilities.write.contains(grant) {
                builder
                    .preopened_dir(&host_dir, guest_path(grant), FsPerms::ReadOnly)
                    .map_err(runtime_error)?;
            }
        }
        Ok(builder.build())
    }
}

/// Where a directory granted relative to the home directory appears inside the plugin.
fn guest_path(grant: &str) -> String {
    Path::new(GUEST_HOME_DIR)
        .join(grant)
        .to_string_lossy()
        .into_owned()
}

/// The runtime has an error type of its own; the rest of the application reads this one.
fn runtime_error(error: wasmtime::Error) -> anyhow::Error {
    anyhow!("{error:#}")
}
