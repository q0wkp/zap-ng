// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

const ROWS: &str = r#"
CREATE TABLE things (id TEXT PRIMARY KEY NOT NULL, "o'dd ""name" TEXT, count INTEGER, size REAL,
    bytes BLOB);
INSERT INTO things VALUES
    ('a', 'it''s "quoted"', 3, 1.5, x'00ff'),
    ('b', NULL, -9007199254740993, NULL, NULL);
CREATE TABLE secret (value TEXT);
INSERT INTO secret VALUES ('hunter2');
"#;

fn migration(tables: &[&str]) -> Migration {
    Migration {
        step: 1,
        part: "a".to_owned(),
        tables: tables.iter().map(|table| (*table).to_owned()).collect(),
    }
}

fn database(directory: &tempfile::TempDir) -> Database {
    let path = directory.path().join("db.sqlite");
    let mut conn = open(&path).unwrap();
    conn.batch_execute(&format!("PRAGMA journal_mode = WAL; {ROWS}"))
        .unwrap();
    Database::at(path)
}

fn things(database: &Database) -> Value {
    database.given(&migration(&["things"])).unwrap().unwrap()["tables"]["things"].take()
}

#[test]
fn a_step_is_given_the_rows_of_the_tables_it_names_and_no_others() {
    let directory = tempfile::tempdir().unwrap();
    let database = database(&directory);
    assert_eq!(database.given(&migration(&[])), Ok(None));
    assert_eq!(
        database.given(&migration(&["things", "never_made"])),
        Ok(Some(json!({"tables": {"things": [
            {"rowid": 1, "id": "a", "o'dd \"name": "it's \"quoted\"", "count": 3, "size": 1.5,
             "bytes": null},
            {"rowid": 2, "id": "b", "o'dd \"name": null, "count": -9007199254740993i64,
             "size": null, "bytes": null},
        ]}})))
    );
}

#[test]
fn no_database_holds_no_tables_and_is_not_made() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("db.sqlite");
    let database = Database::at(path.clone());
    assert_eq!(
        database.given(&migration(&["things"])),
        Ok(Some(json!({"tables": {}})))
    );
    assert!(!path.exists());
}

#[test]
fn a_database_that_cannot_be_read_is_an_error_and_not_an_empty_one() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("db.sqlite");
    std::fs::write(
        &path,
        "this is no database, whatever its name says".repeat(20),
    )
    .unwrap();
    let error = Database::at(path)
        .given(&migration(&["things"]))
        .unwrap_err();
    assert!(error.starts_with("the database can't be read: "), "{error}");
}

fn change(table: &str, column: &str, from: Value, to: Value) -> Value {
    json!({"table": table, "rowid": 1, "column": column, "from": from, "to": to})
}

#[test]
fn values_are_changed_together() {
    let directory = tempfile::tempdir().unwrap();
    let database = database(&directory);
    let given = migration(&["things"]);
    database
        .take(
            &given,
            json!({"changes": [
                change("things", "o'dd \"name", json!("it's \"quoted\""), json!("{\"a\": [1]}")),
                change("things", "count", json!(3), json!(null)),
                {"table": "things", "rowid": 2, "column": "o'dd \"name", "from": null, "to": "new"},
            ]}),
        )
        .unwrap();
    let rows = things(&database);
    assert_eq!(rows[0]["o'dd \"name"], "{\"a\": [1]}");
    assert_eq!(rows[0]["count"], Value::Null);
    assert_eq!(rows[1]["o'dd \"name"], "new");
}

#[test]
fn a_change_that_cannot_be_made_leaves_every_value_as_it_was() {
    let directory = tempfile::tempdir().unwrap();
    let database = database(&directory);
    let given = migration(&["things"]);
    let before = things(&database);
    let good = change("things", "count", json!(3), json!(4));
    for (bad, expected) in [
        (
            change("things", "size", json!(2.5), json!(1)),
            "changed the table",
        ),
        (
            change("secret", "value", json!("hunter2"), json!("")),
            "not given the table",
        ),
        (
            change("things", "color", json!("color"), json!("")),
            "has no column",
        ),
        (json!({"table": "things"}), "can't be read"),
    ] {
        let error = database
            .take(&given, json!({"changes": [good.clone(), bad]}))
            .unwrap_err();
        assert!(error.contains(expected), "{error}");
        assert_eq!(things(&database), before);
    }
}

#[test]
fn a_database_another_process_writes_to_is_read_as_last_committed() {
    let directory = tempfile::tempdir().unwrap();
    let database = database(&directory);
    let mut writer = open(&database.path).unwrap();
    writer
        .batch_execute("BEGIN IMMEDIATE; UPDATE things SET count = 7;")
        .unwrap();
    assert_eq!(things(&database)[0]["count"], 3);
    writer.batch_execute("COMMIT;").unwrap();
    assert_eq!(things(&database)[0]["count"], 7);
}
