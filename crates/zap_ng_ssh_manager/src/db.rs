// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG; described the connection as the gist sync's.

//! One connection to the application's database, shared by the whole process, for the gist
//! sync's records (`sync_meta`).
//!
//! The application's main writes go through its own writer thread. SQLite's WAL mode allows a
//! second writing connection (writes exclude one another, and `busy_timeout` retries), so this
//! crate opens one of its own; its writes happen only when a sync runs.
//!
//! The application passes the database's path once at start (`set_database_path`), so that
//! this crate does not depend on the application; before that, `with_conn` fails.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use anyhow::{Result, anyhow};
use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

static DB_PATH: OnceLock<PathBuf> = OnceLock::new();
static CONN: OnceLock<Mutex<SqliteConnection>> = OnceLock::new();

/// Called once when the application starts, with the path of its SQLite database. Later
/// calls are ignored.
pub fn set_database_path(path: PathBuf) {
    let _ = DB_PATH.set(path);
}

fn open() -> Result<SqliteConnection> {
    let path = DB_PATH
        .get()
        .ok_or_else(|| anyhow!("zap_ng_ssh_manager::db: database path not initialized"))?;
    let url = path.to_string_lossy();
    let mut conn = SqliteConnection::establish(&url)?;
    conn.batch_execute(
        "PRAGMA foreign_keys = ON; \
         PRAGMA busy_timeout = 2000; \
         PRAGMA journal_mode = WAL;",
    )?;
    Ok(conn)
}

/// Runs `f` with the connection, which the first call opens.
pub fn with_conn<R>(f: impl FnOnce(&mut SqliteConnection) -> Result<R>) -> Result<R> {
    let mtx = CONN.get_or_init(|| Mutex::new(open().expect("zap_ng_ssh_manager db open")));
    let mut guard = mtx
        .lock()
        .map_err(|_| anyhow!("zap_ng_ssh_manager db mutex poisoned"))?;
    f(&mut guard)
}
