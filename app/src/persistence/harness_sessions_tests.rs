//! Tests for harness session record persistence.

use std::path::PathBuf;

use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;
use diesel_migrations::MigrationHarness;
use persistence::MIGRATIONS;
use tempfile::TempDir;
use warp_cli::agent::Harness;

use super::{
    delete_harness_session, read_harness_session_for_harness_with_connection,
    read_harness_session_with_connection, upsert_harness_session,
};
use crate::ai::agent::conversation::AIConversationId;
use crate::persistence::{HarnessSessionRecord, establish_ro_connection};

fn migrated_connection(path: &std::path::Path) -> SqliteConnection {
    let url = path.to_str().expect("temporary path is utf-8");
    let mut conn = SqliteConnection::establish(url).expect("open sqlite database");
    conn.batch_execute("PRAGMA foreign_keys = ON; PRAGMA journal_mode=WAL;")
        .expect("configure the database");
    conn.run_pending_migrations(MIGRATIONS)
        .expect("run migrations");
    conn
}

fn record(conversation_id: AIConversationId, session_id: &str) -> HarnessSessionRecord {
    HarnessSessionRecord {
        conversation_id,
        harness: Harness::Claude,
        session_id: session_id.to_owned(),
        working_directory: PathBuf::from("/tmp/project"),
        last_seen_exchange_count: 0,
    }
}

#[test]
fn record_round_trips_after_a_restart() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("zapng.sqlite");
    let conversation_id = AIConversationId::new();
    {
        let mut conn = migrated_connection(&path);
        upsert_harness_session(&mut conn, &record(conversation_id, "sess_first"))
            .expect("write record");
    }

    // A new process (and so a new connection) reads the record back.
    let url = path.to_str().expect("temporary path is utf-8");
    let mut conn = establish_ro_connection(url).expect("open read-only connection");
    let stored = read_harness_session_with_connection(&mut conn, conversation_id)
        .expect("record survives the restart");
    assert_eq!(stored, record(conversation_id, "sess_first"));
}

#[test]
fn each_agent_keeps_its_own_session_record() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("zapng.sqlite");
    let mut conn = migrated_connection(&path);
    let conversation_id = AIConversationId::new();
    upsert_harness_session(&mut conn, &record(conversation_id, "sess_first"))
        .expect("write first record");
    let mut second = record(conversation_id, "sess_second");
    second.harness = Harness::Codex;
    second.working_directory = PathBuf::from("/tmp/other");
    upsert_harness_session(&mut conn, &second).expect("replace record");

    // One record per agent: the two agents keep their own sessions in the same conversation.
    let stored =
        read_harness_session_with_connection(&mut conn, conversation_id).expect("record exists");
    assert_eq!(stored, second);
    assert_eq!(
        read_harness_session_for_harness_with_connection(
            &mut conn,
            conversation_id,
            Harness::Claude
        ),
        Some(record(conversation_id, "sess_first"))
    );
    let count: i64 = subquery_count(&mut conn);
    assert_eq!(count, 2, "one record per agent in a conversation");
}

fn subquery_count(conn: &mut SqliteConnection) -> i64 {
    use crate::persistence::schema::harness_sessions;
    harness_sessions::table
        .count()
        .get_result(conn)
        .expect("count")
}

#[test]
fn deleting_a_conversation_drops_its_record() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("zapng.sqlite");
    let mut conn = migrated_connection(&path);
    let conversation_id = AIConversationId::new();
    upsert_harness_session(&mut conn, &record(conversation_id, "sess_first"))
        .expect("write record");
    delete_harness_session(&mut conn, &conversation_id.to_string()).expect("delete record");
    assert!(
        read_harness_session_with_connection(&mut conn, conversation_id).is_none(),
        "no record after deletion"
    );
}

#[test]
fn a_record_with_an_unknown_harness_is_ignored() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("zapng.sqlite");
    let mut conn = migrated_connection(&path);
    let conversation_id = AIConversationId::new();
    conn.batch_execute(&format!(
        "INSERT INTO harness_sessions (conversation_id, harness, session_id, working_directory) \
         VALUES ('{conversation_id}', 'not-a-harness', 'sess_x', '/tmp/project')"
    ))
    .expect("insert raw record");
    assert!(
        read_harness_session_with_connection(&mut conn, conversation_id).is_none(),
        "a record this build cannot understand must not be resumed"
    );
}
