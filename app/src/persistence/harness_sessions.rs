//! Persistence for third-party harness CLI session records.
//!
//! An ACP run records the session id its adapter announced, so that a follow-up after the agent
//! process has ended can reopen the same CLI session with `session/resume` or `session/load`.
//! The CLI's own history already lives on the local disk; only the id (and where the session was
//! started) has to survive a restart.

use std::path::PathBuf;

use diesel::SqliteConnection;
use diesel::prelude::*;
use diesel::result::Error;
use warp_cli::agent::Harness;

use crate::ai::agent::conversation::AIConversationId;
use crate::persistence::schema::harness_sessions;
use crate::persistence::{HarnessSessionRecord, database_file_path, establish_ro_connection};

#[derive(Debug, Insertable, AsChangeset)]
#[diesel(table_name = harness_sessions)]
struct NewHarnessSession {
    conversation_id: String,
    harness: String,
    session_id: String,
    working_directory: String,
    last_seen_exchange_count: i32,
}

/// Writes the record for a conversation, replacing any record it already had. A new CLI session
/// for the same conversation supersedes the old one.
pub(super) fn upsert_harness_session(
    conn: &mut SqliteConnection,
    record: &HarnessSessionRecord,
) -> Result<(), Error> {
    let new_record = NewHarnessSession {
        conversation_id: record.conversation_id.to_string(),
        harness: record.harness.config_name().to_owned(),
        session_id: record.session_id.clone(),
        working_directory: record.working_directory.display().to_string(),
        last_seen_exchange_count: i32::try_from(record.last_seen_exchange_count)
            .unwrap_or(i32::MAX),
    };
    conn.transaction::<_, Error, _>(|conn| {
        diesel::insert_into(harness_sessions::table)
            .values(&new_record)
            .on_conflict((harness_sessions::conversation_id, harness_sessions::harness))
            .do_update()
            .set(&new_record)
            .execute(conn)?;
        Ok(())
    })
}

pub(super) fn delete_harness_session(
    conn: &mut SqliteConnection,
    conversation_id_param: &str,
) -> Result<(), Error> {
    diesel::delete(
        harness_sessions::table.filter(harness_sessions::conversation_id.eq(conversation_id_param)),
    )
    .execute(conn)?;
    Ok(())
}

/// Reads the most recently written record for a conversation over an existing connection,
/// whichever agent it belongs to.
pub(crate) fn read_harness_session_with_connection(
    conn: &mut SqliteConnection,
    conversation_id_param: AIConversationId,
) -> Option<HarnessSessionRecord> {
    read_harness_session_row(conn, conversation_id_param, None)
}

/// Reads the record for one agent's session in a conversation over an existing connection.
pub(crate) fn read_harness_session_for_harness_with_connection(
    conn: &mut SqliteConnection,
    conversation_id_param: AIConversationId,
    harness_param: Harness,
) -> Option<HarnessSessionRecord> {
    read_harness_session_row(conn, conversation_id_param, Some(harness_param))
}

fn read_harness_session_row(
    conn: &mut SqliteConnection,
    conversation_id_param: AIConversationId,
    harness_param: Option<Harness>,
) -> Option<HarnessSessionRecord> {
    let mut query = harness_sessions::table
        .filter(harness_sessions::conversation_id.eq(conversation_id_param.to_string()))
        .into_boxed();
    if let Some(harness) = harness_param {
        query = query.filter(harness_sessions::harness.eq(harness.config_name()));
    }
    let row = query
        .order((
            harness_sessions::last_modified_at.desc(),
            harness_sessions::id.desc(),
        ))
        .select((
            harness_sessions::conversation_id,
            harness_sessions::harness,
            harness_sessions::session_id,
            harness_sessions::working_directory,
            harness_sessions::last_seen_exchange_count,
        ))
        .first::<(String, String, String, String, i32)>(conn)
        .optional()
        .ok()
        .flatten()?;

    let (conversation_id, harness, session_id, working_directory, last_seen_exchange_count) = row;
    let conversation_id = AIConversationId::try_from(conversation_id).ok()?;
    let harness = Harness::from_config_name(&harness)?;
    Some(HarnessSessionRecord {
        conversation_id,
        harness,
        session_id,
        working_directory: PathBuf::from(working_directory),
        last_seen_exchange_count: usize::try_from(last_seen_exchange_count).ok()?,
    })
}

/// The recorded CLI session for `conversation_id`, if one was written and the local database is
/// readable. The most recently written record wins when a conversation has run more than one
/// agent. This is the function a follow-up run calls to decide what to reopen.
pub fn read_harness_session(conversation_id: AIConversationId) -> Option<HarnessSessionRecord> {
    let database_path = database_file_path();
    let database_url = database_path.to_str()?;
    let mut conn = establish_ro_connection(database_url).ok()?;
    read_harness_session_with_connection(&mut conn, conversation_id)
}

/// The recorded CLI session of `harness` in `conversation_id`, if that agent has run there.
pub fn read_harness_session_for(
    conversation_id: AIConversationId,
    harness: Harness,
) -> Option<HarnessSessionRecord> {
    let database_path = database_file_path();
    let database_url = database_path.to_str()?;
    let mut conn = establish_ro_connection(database_url).ok()?;
    read_harness_session_for_harness_with_connection(&mut conn, conversation_id, harness)
}

#[cfg(test)]
#[path = "harness_sessions_tests.rs"]
mod tests;
