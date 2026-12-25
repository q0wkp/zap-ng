// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use zap_ng_plugin::Origin;

use super::*;
use crate::plugins::startup::GivenUp;
use crate::plugins::tests::plugin;

const MANIFEST: &str = "name = { en = \"Theme Collector\", zh-CN = \"主题收集器\" }\n";

fn failure_of(run: &Run, watched: &Watched) -> Option<Failure> {
    failure(
        &plugin("probe", MANIFEST, Origin::User),
        "collect",
        run,
        watched,
    )
}

fn given_up() -> Watched {
    Watched {
        failed_windows: vec!["exit status: 3\n    no display".to_owned(); 2],
        given_up: Some(GivenUp {
            after: Duration::from_millis(62_140),
            silent_for: Duration::from_millis(30_060),
        }),
    }
}

#[test]
fn only_what_the_user_did_not_do_is_told() {
    // It ended by itself, or with a message of its own.
    assert_eq!(failure_of(&Run::default(), &Watched::default()), None);
    // The user stopped it, and it ended badly at that.
    let run = Run::default();
    run.stop();
    run.note_crash();
    run.note_stopped();
    assert_eq!(failure_of(&run, &Watched::default()), None);
    // It was done just as it was given up.
    assert_eq!(failure_of(&run_that_is_done(), &given_up()), None);

    let run = Run::default();
    run.note_crash();
    let crashed = failure_of(&run, &Watched::default()).unwrap();
    assert_eq!(crashed.cause, Cause::Crashed);
    assert!(
        crashed
            .details
            .contains("Stopped: it crashed, as the end of the log says\n")
    );
}

fn run_that_is_done() -> Run {
    let run = Run::default();
    run.stop();
    run
}

#[test]
fn the_details_say_what_a_developer_needs() {
    let run = Run::default();
    run.note_progress(1, 8, "files");
    run.keep_line("DEBUG", "looking at one.yaml");
    run.stop();
    run.note_stopped();
    let failure = failure_of(&run, &given_up()).unwrap();
    assert_eq!(failure.cause, Cause::NotResponding);
    let details = &failure.details;
    for part in [
        "Plugin: Theme Collector (probe) 1.2\n",
        "Call: collect\nStep: files\nProgress: 12.5 %\n",
        "Stopped: it did not respond, and no window could show that\n",
        "Ran for: 62.1 s\nSilent for the last: 30.1 s\n",
        "Window 1: exit status: 3\n    no display\nWindow 2: exit status: 3\n",
        "DEBUG   looking at one.yaml\n",
        "HOST    asked to stop\n",
    ] {
        assert!(details.contains(part), "{part} is not in {details}");
    }
    assert!(details.starts_with("ZapNG: ") && details.contains("\nSystem: "));
}

#[test]
fn the_details_hold_no_secret_and_not_the_users_name() {
    let run = Run::default();
    run.keep_line("DEBUG", "the key is sk-1234567890");
    run.keep_out("sk-1234567890");
    run.keep_line("ERROR", "sk-1234567890 was refused");
    run.note_progress(1, 2, "sk-1234567890");
    run.note_crash();
    let details = failure_of(&run, &Watched::default()).unwrap().details;
    assert!(!details.contains("sk-1234567890"), "{details}");

    let home = Some(std::path::Path::new("/home/me"));
    assert_eq!(
        without_home("can't read /home/me/.zap/a: gone", home),
        "can't read ~/.zap/a: gone"
    );
    assert_eq!(without_home("/a", Some(std::path::Path::new("/"))), "/a");
}

#[test]
fn a_file_is_named_after_the_plugin_and_the_time() {
    let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 24)
        .unwrap()
        .and_hms_opt(9, 5, 7)
        .unwrap()
        .and_local_timezone(chrono::Local)
        .unwrap();
    assert_eq!(
        Failure::of_test("my/plugin", "").file_name(now),
        "zapng-my-plugin-2026-12-24-090507.txt"
    );
}
