// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The application's database as migrations reach it: a step is given the rows of the tables
//! its manifest entry names, and answers with the values to change in them.
//!
//! Nothing here knows what the rows mean. What an earlier version kept in a table is known to
//! the step alone.

// Diesel's derive writes the fields so.
#![allow(clippy::redundant_field_names)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use diesel::connection::SimpleConnection as _;
use diesel::sql_types::{BigInt, Text};
use diesel::{Connection as _, QueryResult, QueryableByName, RunQueryDsl as _, SqliteConnection};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::manifest::Migration;
use crate::migrations::MigrationData;

/// How long another process may hold the database before a step gives up.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Gives steps the rows of the SQLite database at a path, and stores what they change.
///
/// A step whose manifest entry has `tables` is given
/// `{"tables": {"<table>": [{"rowid": 1, "<column>": <value>, ...}, ...]}}`. A table the
/// database does not have, as in one of an earlier version, is not among them, and none is
/// where there is no database. A binary value reads as null.
///
/// It may answer `{"changes": [{"table", "rowid", "column", "from", "to"}, ...]}`. The changes
/// are made together or not at all, and only while each value is still the one in `from`.
pub struct Database {
    path: PathBuf,
}

impl Database {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    changes: Vec<Change>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    table: String,
    rowid: i64,
    column: String,
    /// The value the step was given.
    from: Value,
    to: Value,
}

#[derive(QueryableByName)]
struct Column {
    #[diesel(sql_type = Text)]
    name: String,
}

#[derive(QueryableByName)]
struct Row {
    #[diesel(sql_type = Text)]
    row: String,
}

impl MigrationData for Database {
    fn given(&self, migration: &Migration) -> Result<Option<Value>, String> {
        if migration.tables.is_empty() {
            return Ok(None);
        }
        let mut tables = Map::new();
        if self.path.is_file() {
            // In one transaction, so that the tables are of one moment.
            open(&self.path)
                .and_then(|mut conn| {
                    conn.transaction(|conn| {
                        for table in &migration.tables {
                            if let Some(rows) = rows(conn, table)? {
                                tables.insert(table.clone(), rows);
                            }
                        }
                        Ok(())
                    })
                })
                .map_err(|error: anyhow::Error| format!("the database can't be read: {error:#}"))?;
        }
        Ok(Some(json!({ "tables": tables })))
    }

    fn take(&self, migration: &Migration, data: Value) -> Result<(), String> {
        let answer: Answer = serde_json::from_value(data)
            .map_err(|error| format!("the plugin's changes can't be read: {error}"))?;
        if answer.changes.is_empty() {
            return Ok(());
        }
        if !self.path.is_file() {
            return Err("there is no database to change".to_owned());
        }
        open(&self.path)
            .and_then(|mut conn| {
                conn.immediate_transaction(|conn| {
                    answer
                        .changes
                        .iter()
                        .try_for_each(|change| apply(conn, &migration.tables, change))
                })
            })
            .map_err(|error| format!("the database can't be changed: {error:#}"))
    }
}

fn open(path: &Path) -> anyhow::Result<SqliteConnection> {
    let mut conn = SqliteConnection::establish(&path.to_string_lossy())?;
    conn.batch_execute(&format!(
        "PRAGMA busy_timeout = {};",
        BUSY_TIMEOUT.as_millis()
    ))?;
    Ok(conn)
}

/// The columns of `table`, which is a name of the manifest's; none where there is no such table.
fn columns(conn: &mut SqliteConnection, table: &str) -> QueryResult<Vec<String>> {
    let columns: Vec<Column> =
        diesel::sql_query(format!("SELECT name FROM pragma_table_info('{table}')")).load(conn)?;
    Ok(columns.into_iter().map(|column| column.name).collect())
}

/// `name` as an identifier in a statement.
fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Every row of `table`, whatever columns it has; `None` where there is no such table.
fn rows(conn: &mut SqliteConnection, table: &str) -> anyhow::Result<Option<Value>> {
    let columns = columns(conn, table)?;
    if columns.is_empty() {
        return Ok(None);
    }
    // SQLite writes each row as JSON, since the columns are not known here.
    let mut fields = "'rowid', rowid".to_owned();
    for column in &columns {
        let identifier = quoted(column);
        fields.push_str(&format!(
            ", '{}', CASE typeof({identifier}) WHEN 'blob' THEN NULL ELSE {identifier} END",
            column.replace('\'', "''")
        ));
    }
    let rows: Vec<Row> = diesel::sql_query(format!(
        "SELECT json_object({fields}) AS row FROM {} ORDER BY rowid",
        quoted(table)
    ))
    .load(conn)?;
    let rows = rows
        .iter()
        .map(|row| serde_json::from_str(&row.row))
        .collect::<Result<Vec<Value>, _>>()?;
    Ok(Some(Value::Array(rows)))
}

/// Makes one change, in one of the tables the step was given.
fn apply(conn: &mut SqliteConnection, given: &[String], change: &Change) -> anyhow::Result<()> {
    let (table, column) = (&change.table, &change.column);
    if !given.contains(table) {
        anyhow::bail!("the step was not given the table {table:?}");
    }
    // A name SQLite does not know as a column's it would take for a text.
    if !columns(conn, table)?.contains(column) {
        anyhow::bail!("the table {table:?} has no column {column:?}");
    }
    let column = quoted(column);
    let changed = diesel::sql_query(format!(
        "UPDATE {} SET {column} = json_extract(?, '$') \
         WHERE rowid = ? AND {column} IS json_extract(?, '$')",
        quoted(table)
    ))
    .bind::<Text, _>(change.to.to_string())
    .bind::<BigInt, _>(change.rowid)
    .bind::<Text, _>(change.from.to_string())
    .execute(conn)?;
    if changed != 1 {
        anyhow::bail!("something else changed the table {table:?} meanwhile");
    }
    Ok(())
}

#[cfg(test)]
#[path = "database_tests.rs"]
mod tests;
