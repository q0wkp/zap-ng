// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn sync_meta_get_version_default() {
    let mut conn = setup_in_memory();
    let version = SyncMetaRepository::get_sync_version(&mut conn).unwrap();
    assert_eq!(version, 0, "无数据时 sync_version 应为 0");
}

#[test]
fn sync_meta_set_and_get_version() {
    let mut conn = setup_in_memory();
    SyncMetaRepository::set_sync_version(&mut conn, 42).unwrap();
    assert_eq!(SyncMetaRepository::get_sync_version(&mut conn).unwrap(), 42);
}

#[test]
fn sync_meta_keeps_the_fingerprint_of_the_last_sync() {
    let mut conn = setup_in_memory();
    let read = |conn: &mut _| SyncMetaRepository::get_synced_fingerprint(conn).unwrap();
    assert_eq!(read(&mut conn), None);
    SyncMetaRepository::set_synced_fingerprint(&mut conn, "a").unwrap();
    SyncMetaRepository::set_synced_fingerprint(&mut conn, "b").unwrap();
    assert_eq!(read(&mut conn).as_deref(), Some("b"));
}

#[test]
fn sync_meta_last_sync_time_default_empty() {
    let mut conn = setup_in_memory();
    let time = SyncMetaRepository::get_last_sync_time(&mut conn).unwrap();
    assert_eq!(time, "");
}

#[test]
fn sync_meta_last_sync_platform_default_empty() {
    let mut conn = setup_in_memory();
    let platform = SyncMetaRepository::get_last_sync_platform(&mut conn).unwrap();
    assert_eq!(platform, "");
}

#[test]
fn sync_meta_update_and_read() {
    let mut conn = setup_in_memory();
    SyncMetaRepository::update_sync_meta(&mut conn, "2026-05-26T10:00:00Z", "github").unwrap();
    assert_eq!(
        SyncMetaRepository::get_last_sync_time(&mut conn).unwrap(),
        "2026-05-26T10:00:00Z"
    );
    assert_eq!(
        SyncMetaRepository::get_last_sync_platform(&mut conn).unwrap(),
        "github"
    );
}

#[test]
fn sync_meta_update_overwrites_previous() {
    let mut conn = setup_in_memory();
    SyncMetaRepository::update_sync_meta(&mut conn, "t1", "gitee").unwrap();
    SyncMetaRepository::update_sync_meta(&mut conn, "t2", "github").unwrap();
    assert_eq!(
        SyncMetaRepository::get_last_sync_time(&mut conn).unwrap(),
        "t2"
    );
    assert_eq!(
        SyncMetaRepository::get_last_sync_platform(&mut conn).unwrap(),
        "github"
    );
}

#[test]
fn sync_meta_version_independent_of_meta() {
    let mut conn = setup_in_memory();
    SyncMetaRepository::set_sync_version(&mut conn, 10).unwrap();
    SyncMetaRepository::update_sync_meta(&mut conn, "t1", "gitee").unwrap();
    assert_eq!(SyncMetaRepository::get_sync_version(&mut conn).unwrap(), 10);
}
