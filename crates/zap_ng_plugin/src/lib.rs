// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Plugins: WebAssembly components that ZapNG loads at run time and calls at fixed points
//! (hooks).
//!
//! A plugin is a directory holding a manifest, `plugin.toml`, and usually a component built
//! against `wit/plugin.wit`. It runs in a sandbox: it sees its own working directory, the
//! directories its manifest asks for, and the functions of the `host` interface, nothing else.
//! A plugin can also provide a name that other plugins require, such as a language runtime, and
//! is then loaded before them.

mod config_files;
mod database;
mod host;
mod load_order;
mod manifest;
mod migrations;
mod run;
mod run_lines;

pub use config_files::ConfigPaths;
pub use database::Database;
pub use host::{GUEST_HOME_DIR, GUEST_WORK_DIR, HostDirs, HostServices, PluginHost};
pub use load_order::{SkipReason, Skipped, load_order};
pub use manifest::{
    API_VERSION, Action, Capabilities, MANIFEST_FILE_NAME, MIGRATE_HOOK, Manifest, Migration,
    Origin, Plugin, Rejected, Setting, Text, discover,
};
pub use migrations::{
    FailureCause, MigrationData, MigrationFailure, Migrations, PrivateFiles, run_migrations_again,
};
pub use run::{OverMemoryLimit, PATIENCE, Progress, Run, RunState, Stopped};
pub use run_lines::RunLines;
