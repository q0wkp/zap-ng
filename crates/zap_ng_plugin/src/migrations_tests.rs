// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::anyhow;

use super::*;
use crate::manifest::{Manifest, Origin};

/// For steps that only work on files.
struct NothingGiven;

impl MigrationData for NothingGiven {
    fn given(&self, _: &Migration) -> Result<Option<Value>, String> {
        Ok(None)
    }

    fn take(&self, _: &Migration, _: Value) -> Result<(), String> {
        panic!("nothing was given back")
    }
}

const STEPS: &str = "[[migrations]]\nstep = 1\npart = \"a\"\n[[migrations]]\nstep = 2\npart = \
                     \"b\"\n[[migrations]]\nstep = 5\npart = \"c\"\n";

fn plugin(migrations: &str) -> Plugin {
    Plugin {
        manifest: Manifest::parse(&format!(
            "id = \"demo\"\nname = \"Demo\"\nversion = \"1\"\napi = \"0.1\"\nwasm = \"d.wasm\"\n\
             hooks = [\"migrate\"]\n{migrations}"
        ))
        .unwrap(),
        dir: PathBuf::new(),
        origin: Origin::Bundled,
    }
}

fn record(work: &Path) -> String {
    std::fs::read_to_string(work.join("demo/migrated")).unwrap()
}

fn used() -> bool {
    false
}

/// An answer in which the steps of `failed` failed and the others of `steps` went through.
fn answer(steps: &[u32], failed: &[u32]) -> String {
    let steps: Vec<Value> = steps
        .iter()
        .map(|step| {
            if failed.contains(step) {
                serde_json::json!({"step": step, "error": format!("broken {step}")})
            } else {
                serde_json::json!({"step": step})
            }
        })
        .collect();
    serde_json::json!({ "steps": steps }).to_string()
}

#[test]
fn the_steps_not_done_yet_are_run_once() {
    let work = tempfile::tempdir().unwrap();
    let plugin = plugin(STEPS);
    let migrations = Migrations::new(&plugin, work.path());
    assert!(!migrations.are_done());
    let failures = migrations.run(used, &NothingGiven, &Run::default(), |payload| {
        assert_eq!(payload, r#"{"steps":[{"step":1},{"step":2},{"step":5}]}"#);
        Ok(answer(&[1, 2, 5], &[]))
    });
    assert_eq!(failures, []);
    assert_eq!(record(work.path()), "5");
    assert!(migrations.are_done());
    migrations.run(used, &NothingGiven, &Run::default(), |_| {
        panic!("nothing is left to do")
    });
}

#[test]
fn a_new_step_alone_is_run_after_an_update() {
    let work = tempfile::tempdir().unwrap();
    std::fs::create_dir(work.path().join("demo")).unwrap();
    std::fs::write(work.path().join("demo/migrated"), "2\n").unwrap();
    let plugin = plugin(STEPS);
    let migrations = Migrations::new(&plugin, work.path());
    migrations.run(
        // Something was recorded, so this is no new install.
        || panic!("not to be asked"),
        &NothingGiven,
        &Run::default(),
        |payload| {
            assert_eq!(payload, r#"{"steps":[{"step":5}]}"#);
            Ok(answer(&[5], &[]))
        },
    );
    assert_eq!(record(work.path()), "5");
}

#[test]
fn a_new_install_records_the_newest_step_and_runs_nothing() {
    let work = tempfile::tempdir().unwrap();
    let plugin = plugin(STEPS);
    let migrations = Migrations::new(&plugin, work.path());
    let failures = migrations.run(
        || true,
        &NothingGiven,
        &Run::default(),
        |_| panic!("not to be called"),
    );
    assert_eq!(failures, []);
    assert_eq!(record(work.path()), "5");
}

#[test]
fn a_step_that_fails_is_run_again_with_those_after_it() {
    let work = tempfile::tempdir().unwrap();
    let plugin = plugin(STEPS);
    let migrations = Migrations::new(&plugin, work.path());
    let failures = migrations.run(used, &NothingGiven, &Run::default(), |_| {
        Ok(answer(&[1, 2, 5], &[2]))
    });
    assert_eq!(
        failures,
        [MigrationFailure {
            step: 2,
            part: "b".to_owned(),
            error: "broken 2".to_owned(),
            cause: FailureCause::Error,
        }]
    );
    assert_eq!(record(work.path()), "1");
    assert!(!migrations.are_done());
    let failures = migrations.run(used, &NothingGiven, &Run::default(), |payload| {
        assert_eq!(payload, r#"{"steps":[{"step":2},{"step":5}]}"#);
        Ok(answer(&[2, 5], &[]))
    });
    assert_eq!(failures, []);
    assert_eq!(record(work.path()), "5");
}

#[test]
fn a_call_that_fails_fails_every_step() {
    let work = tempfile::tempdir().unwrap();
    let plugin = plugin(STEPS);
    let migrations = Migrations::new(&plugin, work.path());
    for result in [
        Err(anyhow!("the plugin stopped")),
        Ok("not json".to_owned()),
    ] {
        let failures = migrations.run(used, &NothingGiven, &Run::default(), |_| result);
        assert_eq!(failures.len(), 3);
        assert!(!migrations.are_done());
    }
    // A plugin older than its manifest does not have every step.
    let failures = migrations.run(used, &NothingGiven, &Run::default(), |_| {
        Ok(answer(&[1, 2], &[]))
    });
    assert_eq!(failures.len(), 1);
    assert_eq!((failures[0].step, record(work.path()).as_str()), (5, "2"));
}

#[test]
fn an_import_has_every_step_run_again() {
    let work = tempfile::tempdir().unwrap();
    let plugin = plugin(STEPS);
    let migrations = Migrations::new(&plugin, work.path());
    migrations.run(
        || true,
        &NothingGiven,
        &Run::default(),
        |_| panic!("not to be called"),
    );
    run_migrations_again(work.path(), "demo", &Run::default()).unwrap();
    assert!(!migrations.are_done());
    let called = Cell::new(false);
    migrations.run(
        || panic!("not to be asked"),
        &NothingGiven,
        &Run::default(),
        |_| {
            called.set(true);
            Ok(answer(&[1, 2, 5], &[]))
        },
    );
    assert!(called.get());
}

#[test]
fn a_record_that_cannot_be_read_or_is_newer_is_told_apart() {
    let work = tempfile::tempdir().unwrap();
    let plugin = plugin(STEPS);
    let migrations = Migrations::new(&plugin, work.path());
    std::fs::create_dir(work.path().join("demo")).unwrap();
    // What a crash while the record was written leaves, and what no version writes.
    for text in ["", "five"] {
        std::fs::write(work.path().join("demo/migrated"), text).unwrap();
        assert!(!migrations.are_done(), "{text:?}");
    }
    // A later version was here: nothing to do, and its record stays.
    std::fs::write(work.path().join("demo/migrated"), "9").unwrap();
    migrations.run(used, &NothingGiven, &Run::default(), |_| {
        panic!("not to be called")
    });
    assert_eq!(record(work.path()), "9");
}

#[test]
fn a_plugin_without_migrations_leaves_no_file() {
    let work = tempfile::tempdir().unwrap();
    let plugin = plugin("");
    let migrations = Migrations::new(&plugin, work.path());
    assert!(migrations.are_done());
    migrations.run(used, &NothingGiven, &Run::default(), |_| {
        panic!("not to be called")
    });
    assert!(!work.path().join("demo").exists());
}

#[test]
fn of_two_processes_starting_together_one_converts_and_the_other_waits_for_it() {
    let work = tempfile::tempdir().unwrap();
    let plugin = plugin(STEPS);
    let calls = AtomicUsize::new(0);
    let finished = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                Migrations::new(&plugin, work.path()).run(
                    used,
                    &NothingGiven,
                    &Run::default(),
                    |_| {
                        calls.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        finished.fetch_add(1, Ordering::SeqCst);
                        Ok(answer(&[1, 2, 5], &[]))
                    },
                );
                // Whoever goes on reads what was converted.
                assert_eq!(finished.load(Ordering::SeqCst), 1);
            });
        }
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn stopping_ends_the_wait_for_another_process() {
    let work = tempfile::tempdir().unwrap();
    let plugin = plugin(STEPS);
    let migrations = Migrations::new(&plugin, work.path());
    let held = LockedRecord::open(&migrations.record, &Run::default()).unwrap();
    // Waiting is not the plugin's doing.
    let run = Run::with_patience(Duration::from_millis(50));
    let failures = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            Migrations::new(&plugin, work.path())
                .run(used, &NothingGiven, &run, |_| panic!("not to be called"))
        });
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(run.state(), crate::run::RunState::Running);
        assert!(!waiting.is_finished());
        run.stop();
        waiting.join().unwrap()
    });
    assert_eq!(failures.len(), 3);
    assert!(
        failures
            .iter()
            .all(|failure| failure.cause == FailureCause::Stopped)
    );
    drop(held);
    assert_eq!(record(work.path()), "");
}

/// Gives step 2 some rows and keeps what comes back, unless told to refuse either.
#[derive(Default)]
struct Rows {
    unreadable: Cell<bool>,
    refuse: Cell<bool>,
    taken: RefCell<Vec<(u32, Value)>>,
}

impl MigrationData for Rows {
    fn given(&self, migration: &Migration) -> Result<Option<Value>, String> {
        match migration.step {
            2 if self.unreadable.get() => Err("the database is damaged".to_owned()),
            2 => Ok(Some(serde_json::json!({"rows": 3}))),
            _ => Ok(None),
        }
    }

    fn take(&self, migration: &Migration, data: Value) -> Result<(), String> {
        if self.refuse.get() {
            return Err("the database is locked".to_owned());
        }
        self.taken.borrow_mut().push((migration.step, data));
        Ok(())
    }
}

#[test]
fn a_step_is_given_data_and_done_once_what_it_returns_is_stored() {
    let work = tempfile::tempdir().unwrap();
    let plugin = plugin(STEPS);
    let migrations = Migrations::new(&plugin, work.path());
    let rows = Rows::default();
    let call =
        |_: &str| Ok(r#"{"steps":[{"step":1},{"step":2,"data":[1]},{"step":5}]}"#.to_owned());
    rows.refuse.set(true);
    let failures = migrations.run(used, &rows, &Run::default(), |payload| {
        assert_eq!(
            payload,
            r#"{"steps":[{"step":1},{"step":2,"data":{"rows":3}},{"step":5}]}"#
        );
        call(payload)
    });
    assert_eq!(failures[0].error, "the database is locked");
    assert_eq!(record(work.path()), "1");

    rows.refuse.set(false);
    assert_eq!(migrations.run(used, &rows, &Run::default(), call), []);
    assert_eq!(*rows.taken.borrow(), [(2, serde_json::json!([1]))]);
    assert_eq!(record(work.path()), "5");
}

#[test]
fn a_step_whose_data_cannot_be_read_is_not_run_and_the_others_are() {
    let work = tempfile::tempdir().unwrap();
    let plugin = plugin(STEPS);
    let migrations = Migrations::new(&plugin, work.path());
    let rows = Rows::default();
    rows.unreadable.set(true);
    let failures = migrations.run(used, &rows, &Run::default(), |payload| {
        assert_eq!(payload, r#"{"steps":[{"step":1},{"step":5}]}"#);
        Ok(answer(&[1, 5], &[]))
    });
    assert_eq!(failures.len(), 1);
    assert_eq!(
        (failures[0].step, failures[0].error.as_str()),
        (2, "the database is damaged")
    );
    assert_eq!(record(work.path()), "1");

    // Where no step is left to run, the plugin is not loaded.
    std::fs::write(work.path().join("demo/migrated"), "1").unwrap();
    let only_two = self::plugin("[[migrations]]\nstep = 2\npart = \"b\"\n");
    let failures =
        Migrations::new(&only_two, work.path()).run(used, &rows, &Run::default(), |_| {
            panic!("there is nothing to ask for")
        });
    assert_eq!(failures.len(), 1);
}

#[test]
fn what_a_call_makes_is_its_users_alone() {
    use std::os::unix::fs::PermissionsExt as _;

    let work = tempfile::tempdir().unwrap();
    let plugin = plugin(STEPS);
    let made = work.path().join("made");
    Migrations::new(&plugin, work.path()).run(used, &NothingGiven, &Run::default(), |_| {
        std::fs::write(&made, "").unwrap();
        Ok(answer(&[1, 2, 5], &[]))
    });
    let mode = std::fs::metadata(&made).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0);
}
