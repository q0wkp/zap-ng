// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::cell::RefCell;

use super::*;
use crate::progress::{FILES, SECRETS, SETTINGS};
use crate::test_support::PlainFiles;

#[test]
fn the_manifest_lists_the_steps_there_are() {
    let manifest: toml_edit::DocumentMut = include_str!("../plugin.toml").parse().unwrap();
    let listed: Vec<(i64, String)> = manifest
        .get("migrations")
        .and_then(|migrations| migrations.as_array_of_tables())
        .into_iter()
        .flatten()
        .map(|migration| {
            (
                migration["step"].as_integer().unwrap(),
                migration["part"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let steps: Vec<(i64, String)> = STEPS
        .iter()
        .map(|step| (step.number.into(), step.part.to_owned()))
        .collect();
    assert_eq!(listed, steps);

    // And has a text for all the user is told of.
    let parts = STEPS.iter().map(|step| step.part);
    for step in parts.chain([FILES, SETTINGS, SECRETS]) {
        for language in ["en", "zh-CN"] {
            let text = manifest["steps"][step][language].as_str().unwrap();
            assert!(text.ends_with('…'), "{text}");
        }
    }
}

#[test]
fn a_step_that_fails_does_not_stop_the_next_and_data_goes_both_ways() {
    fn change(work: &mut Work) {
        let row = work.rows("t")[0].clone();
        work.changes.push(Change {
            table: "t",
            rowid: row["rowid"].as_i64().unwrap(),
            column: "c",
            from: row["c"].clone(),
            to: Value::Null,
        });
    }
    let steps = [
        Step {
            number: 1,
            part: "a",
            run: |work| {
                change(work);
                Err("broken".to_owned())
            },
        },
        Step {
            number: 3,
            part: "b",
            run: |work| {
                assert!(work.rows("not there").is_empty());
                change(work);
                Ok(())
            },
        },
        Step {
            number: 4,
            part: "c",
            run: |_| Ok(()),
        },
    ];
    let said = RefCell::new(Vec::new());
    let report = |done: u64, total: u64, step: &str| {
        said.borrow_mut().push((done, total, step.to_owned()));
    };
    let progress = Progress::new(&report);
    let machine = Machine {
        home: Path::new("/nowhere"),
        work_dir: Path::new("/nowhere"),
        user: "",
        config_files: &PlainFiles(Path::new("/nowhere")),
        progress: &progress,
        copy_ssh_secret: &|_, _| Ok(false),
        copy_ssh_passphrase: &|_, _, _| Ok(false),
        delete_ssh_passphrases: &|_| Ok(()),
    };
    let data = r#""data":{"tables":{"t":[{"rowid":7,"c":"x"}]}}"#;
    let answer = run_steps(
        &steps,
        &machine,
        &format!(
            r#"{{"steps":[{{"step":1,{data}}},{{"step":2}},{{"step":3,{data}}},{{"step":4}}]}}"#
        ),
    )
    .unwrap();
    assert_eq!(
        answer,
        r#"{"steps":[{"step":1,"error":"broken"},{"step":2,"error":"there is no migration 2"},{"step":3,"data":{"changes":[{"table":"t","rowid":7,"column":"c","from":"x","to":null}]}},{"step":4}]}"#
    );
    // Each step is named before it begins, and what was done never goes back.
    let begun = |number: u64, part: &str| (number * STEP_SIZE, 4 * STEP_SIZE, part.to_owned());
    let said = said.take();
    for (number, part) in [(0, "a"), (2, "b"), (3, "c"), (4, "c")] {
        assert!(said.contains(&begun(number, part)), "{said:?}");
    }
    assert!(said.is_sorted_by_key(|(done, _, _)| *done));
    run_steps(&steps, &machine, "").unwrap_err();
}
