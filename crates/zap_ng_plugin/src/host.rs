// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Running a plugin's component.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Config, Engine, Store};
use wasmtime_wasi::{DirPerms, FilePerms, WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

use crate::config_files::ConfigPaths;
use crate::manifest::{MIGRATE_HOOK, Origin, Plugin};

mod bindings {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "plugin",
    });
}

pub(crate) use bindings::zap_ng::plugin::host::ConfigFile;
use bindings::zap_ng::plugin::host::{Host, LogLevel};

/// The directory a plugin's own working directory appears at, inside the plugin.
pub const GUEST_WORK_DIR: &str = "/work";
/// The directory the user's home directory appears at, inside the plugin. Only the directories
/// the plugin was granted exist under it.
pub const GUEST_HOME_DIR: &str = "/home";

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
    dirs: HostDirs,
    services: Arc<dyn HostServices>,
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
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl Host for State {
    fn log(&mut self, level: LogLevel, message: String) {
        let level = match level {
            LogLevel::Debug => log::Level::Debug,
            LogLevel::Info => log::Level::Info,
            LogLevel::Warn => log::Level::Warn,
            LogLevel::Error => log::Level::Error,
        };
        log::log!(level, "[plugin {}] {message}", self.plugin_id);
    }

    fn plugin_config(&mut self) -> String {
        self.config.clone()
    }

    fn read_secret(&mut self, service: String, key: String) -> Result<Option<String>, String> {
        self.check_secrets()?;
        self.services.read_secret(&service, &key)
    }

    fn write_secret(&mut self, key: String, value: String) -> Result<(), String> {
        self.check_secrets()?;
        self.services.write_secret(&key, &value)
    }

    fn copy_ssh_secret(&mut self, service: String, key: String) -> Result<bool, String> {
        self.check_secrets()?;
        self.services.copy_ssh_secret(&service, &key)
    }

    fn copy_ssh_passphrase(
        &mut self,
        service: String,
        id: String,
        key_path: String,
    ) -> Result<bool, String> {
        self.check_secrets()?;
        self.services.copy_ssh_passphrase(&service, &id, &key_path)
    }

    fn delete_ssh_passphrases(&mut self, ids: Vec<String>) -> Result<(), String> {
        self.check_secrets()?;
        self.services.delete_ssh_passphrases(&ids)
    }

    fn read_config_file(&mut self, file: ConfigFile) -> Result<Option<String>, String> {
        self.config_files()?.read(file)
    }

    fn config_file_modified(&mut self, file: ConfigFile) -> Result<Option<u64>, String> {
        Ok(self.config_files()?.modified(file))
    }

    fn replace_config_files(&mut self, files: Vec<(ConfigFile, String)>) -> Result<(), String> {
        self.config_files()?.replace(&files)
    }
}

impl State {
    fn check_secrets(&self) -> Result<(), String> {
        if self.may_use_secrets {
            Ok(())
        } else {
            Err("the plugin's manifest doesn't ask for the secrets capability".to_owned())
        }
    }

    fn config_files(&self) -> Result<&ConfigPaths, String> {
        self.config_files.as_ref().ok_or_else(|| {
            "the plugin's manifest doesn't ask for the configuration files in this hook".to_owned()
        })
    }
}

impl PluginHost {
    pub fn new(dirs: HostDirs, services: Arc<dyn HostServices>) -> Result<Self> {
        let mut config = Config::new();
        config.wasm_component_model(true);
        // Lets a call be cut short once its time is up.
        config.epoch_interruption(true);
        // A trap of a plugin is caught as a Unix signal on the thread it happened on. Wasmtime's
        // default on macOS is a thread of its own that listens on a Mach port and aborts the
        // whole process when that port gives it anything it does not expect, which it did in
        // the signed app on a Mac with System Integrity Protection.
        config.macos_use_mach_ports(false);
        let engine = Engine::new(&config).map_err(runtime_error)?;
        let mut linker = Linker::new(&engine);
        // Rust's standard library for wasm32-wasip2 imports `exit-with-code`, which WASI still
        // calls unstable: without it no plugin built with Rust 1.100 can be loaded.
        let mut options = wasmtime_wasi::p2::bindings::sync::LinkOptions::default();
        options.cli_exit_with_code(true);
        wasmtime_wasi::p2::add_to_linker_with_options_sync(&mut linker, &options)
            .map_err(runtime_error)?;
        bindings::Plugin::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)
            .map_err(runtime_error)?;
        Ok(Self {
            engine,
            linker,
            dirs,
            services,
        })
    }

    /// Calls the plugin for one hook and returns what it answered. Each call runs a fresh
    /// instance, so a plugin keeps nothing in memory between calls; what it wants to keep goes
    /// into its working directory.
    ///
    /// `config` is the plugin's own table of `zap-ng.toml` as TOML text. A call still running
    /// after `timeout` is stopped and fails.
    pub fn call(
        &self,
        plugin: &Plugin,
        hook: &str,
        payload: &str,
        config: &str,
        timeout: Duration,
    ) -> Result<String> {
        // The call runs on a thread of its own: WASI's synchronous file system functions block on
        // a Tokio runtime of their own and panic on a thread that is already inside one, as the
        // application's background executor's threads are.
        std::thread::scope(|scope| {
            scope
                .spawn(|| self.call_on_this_thread(plugin, hook, payload, config, timeout))
                .join()
                .unwrap_or_else(|_| {
                    Err(anyhow!(
                        "the plugin {} panicked on {hook}",
                        plugin.manifest.id
                    ))
                })
        })
    }

    fn call_on_this_thread(
        &self,
        plugin: &Plugin,
        hook: &str,
        payload: &str,
        config: &str,
        timeout: Duration,
    ) -> Result<String> {
        let id = &plugin.manifest.id;
        let wasm_path = plugin
            .wasm_path()
            .ok_or_else(|| anyhow!("the plugin {id} has no component to call"))?;
        let component = Component::from_file(&self.engine, &wasm_path)
            .map_err(runtime_error)
            .with_context(|| format!("can't load {}", wasm_path.display()))?;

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
            wasi: self.wasi_ctx(plugin)?,
            table: ResourceTable::new(),
            plugin_id: id.clone(),
            config: config.to_owned(),
            may_use_secrets: plugin.manifest.capabilities.secrets,
            config_files,
            services: self.services.clone(),
        };
        let mut store = Store::new(&self.engine, state);
        store.set_epoch_deadline(1);
        store.epoch_deadline_trap();

        // The call ends, at the latest, when the epoch moves on. Should the call end first, the
        // thread still moves the epoch once it wakes, which stops nothing: every call sets its
        // deadline one epoch ahead of the engine's current one.
        let (done_sender, done_receiver) = std::sync::mpsc::channel::<()>();
        let engine = self.engine.clone();
        std::thread::spawn(move || {
            if done_receiver.recv_timeout(timeout).is_err() {
                engine.increment_epoch();
            }
        });

        let result = bindings::Plugin::instantiate(&mut store, &component, &self.linker)
            .and_then(|instance| instance.call_handle(&mut store, hook, payload));
        drop(done_sender);
        match result {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(message)) => Err(anyhow!("the plugin {id} failed on {hook}: {message}")),
            Err(error) => {
                Err(runtime_error(error).context(format!("the plugin {id} stopped on {hook}")))
            }
        }
    }

    fn wasi_ctx(&self, plugin: &Plugin) -> Result<WasiCtx> {
        let work_dir = self.dirs.work.join(&plugin.manifest.id);
        std::fs::create_dir_all(&work_dir)
            .with_context(|| format!("can't create {}", work_dir.display()))?;

        let mut builder = WasiCtxBuilder::new();
        builder.env("HOME", GUEST_HOME_DIR);
        // Who the user is is no business of a plugin the user installed.
        if plugin.origin == Origin::Bundled
            && let Some(user) = ["USER", "LOGNAME"]
                .iter()
                .find_map(|name| std::env::var(name).ok())
        {
            builder.env("USER", user);
        }
        builder
            .preopened_dir(&work_dir, GUEST_WORK_DIR, DirPerms::all(), FilePerms::all())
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
                .preopened_dir(
                    &host_dir,
                    guest_path(grant),
                    DirPerms::all(),
                    FilePerms::all(),
                )
                .map_err(runtime_error)?;
        }
        for grant in &capabilities.read {
            let host_dir = self.dirs.home.join(grant);
            if host_dir.is_dir() && !capabilities.write.contains(grant) {
                builder
                    .preopened_dir(
                        &host_dir,
                        guest_path(grant),
                        DirPerms::READ,
                        FilePerms::READ,
                    )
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
