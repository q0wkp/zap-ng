// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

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
}

#[test]
fn a_step_that_fails_does_not_stop_the_next_and_data_goes_both_ways() {
    let steps = [
        Step {
            number: 1,
            part: "a",
            run: |work| {
                work.answer = Some("half".into());
                Err("broken".to_owned())
            },
        },
        Step {
            number: 3,
            part: "b",
            run: |work| {
                work.answer = work.data.take();
                Ok(())
            },
        },
    ];
    let answer = run_steps(
        &steps,
        Path::new("/nowhere"),
        r#"{"steps":[{"step":1},{"step":2},{"step":3,"data":{"rows":[7]}}]}"#,
    )
    .unwrap();
    assert_eq!(
        answer,
        r#"{"steps":[{"step":1,"error":"broken"},{"step":2,"error":"there is no migration 2"},{"step":3,"data":{"rows":[7]}}]}"#
    );
    run_steps(&steps, Path::new("/nowhere"), "").unwrap_err();
}
