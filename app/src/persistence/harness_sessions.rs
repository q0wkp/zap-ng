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
    };
    conn.transaction::<_, Error, _>(|conn| {
        diesel::insert_into(harness_sessions::table)
            .values(&new_record)
            .on_conflict(harness_sessions::conversation_id)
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

/// Reads the record for a conversation over an existing connection.
pub(crate) fn read_harness_session_with_connection(
    conn: &mut SqliteConnection,
    conversation_id_param: AIConversationId,
) -> Option<HarnessSessionRecord> {
    let row = harness_sessions::table
        .filter(harness_sessions::conversation_id.eq(conversation_id_param.to_string()))
        .select((
            harness_sessions::conversation_id,
            harness_sessions::harness,
            harness_sessions::session_id,
            harness_sessions::working_directory,
        ))
        .first::<(String, String, String, String)>(conn)
        .optional()
        .ok()
        .flatten()?;

    let (conversation_id, harness, session_id, working_directory) = row;
    let conversation_id = AIConversationId::try_from(conversation_id).ok()?;
    let harness = Harness::from_config_name(&harness)?;
    Some(HarnessSessionRecord {
        conversation_id,
        harness,
        session_id,
        working_directory: PathBuf::from(working_directory),
    })
}

/// The recorded CLI session for `conversation_id`, if one was written and the local database is
/// readable. This is the function a follow-up run calls to decide what to reopen.
pub fn read_harness_session(conversation_id: AIConversationId) -> Option<HarnessSessionRecord> {
    let database_path = database_file_path();
    let database_url = database_path.to_str()?;
    let mut conn = establish_ro_connection(database_url).ok()?;
    read_harness_session_with_connection(&mut conn, conversation_id)
}

#[cfg(test)]
#[path = "harness_sessions_tests.rs"]
mod tests;
