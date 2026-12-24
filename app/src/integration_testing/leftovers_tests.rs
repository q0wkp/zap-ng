// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

/// One test at a time: a program one test starts holds, until it runs, the lock of a record
/// another test has just let go of.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A record in `parent` naming `directories`, whose run is over.
fn dead_run(parent: &Path, directories: &[&Path]) -> PathBuf {
    let record = Record::create_in(parent).unwrap();
    for directory in directories {
        record.add(directory).unwrap();
    }
    record.path.clone()
}

fn directory_with_a_file(path: PathBuf) -> PathBuf {
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("file"), "text").unwrap();
    path
}

#[test]
fn what_a_dead_run_recorded_is_removed_and_nothing_else() {
    let _alone = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let parent = tempfile::tempdir().unwrap();
    let recorded = directory_with_a_file(parent.path().join("zap-ng-typed-ssh-1"));
    let other = directory_with_a_file(parent.path().join("zap-ng-typed-ssh-2"));
    let record = dead_run(parent.path(), &[&recorded]);

    assert!(remove_dead_runs_in(parent.path()));

    assert!(!recorded.exists());
    assert!(!record.exists());
    assert!(other.join("file").exists());
}

#[test]
fn what_a_living_run_recorded_stays() {
    let _alone = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let parent = tempfile::tempdir().unwrap();
    let recorded = directory_with_a_file(parent.path().join("recorded"));
    let record = Record::create_in(parent.path()).unwrap();
    record.add(&recorded).unwrap();

    assert!(remove_dead_runs_in(parent.path()));

    assert!(recorded.join("file").exists());
    assert!(record.path.exists());
}

#[test]
fn a_directory_made_again_by_another_run_stays() {
    let _alone = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let parent = tempfile::tempdir().unwrap();
    let recorded = directory_with_a_file(parent.path().join("recorded"));
    let record = dead_run(parent.path(), &[&recorded]);
    // The first one is kept elsewhere, so that its inode is not given out again.
    fs::rename(&recorded, parent.path().join("first")).unwrap();
    directory_with_a_file(recorded.clone());

    assert!(remove_dead_runs_in(parent.path()));

    assert!(recorded.join("file").exists());
    assert!(!record.exists());
}

#[test]
fn a_process_that_runs_on_something_else_is_not_ended() {
    let _alone = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let parent = tempfile::tempdir().unwrap();
    let recorded = directory_with_a_file(parent.path().join("recorded"));
    let mut other = Command::new("sleep")
        .arg("60")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    fs::write(recorded.join("sshd.pid"), format!("{}\n", other.id())).unwrap();
    dead_run(parent.path(), &[&recorded]);

    assert!(remove_dead_runs_in(parent.path()));

    let alive = other.try_wait().unwrap().is_none();
    other.kill().unwrap();
    other.wait().unwrap();
    assert!(alive);
    assert!(!recorded.exists());
}

#[test]
fn the_users_home_and_what_holds_it_are_never_recorded() {
    let _alone = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let parent = tempfile::tempdir().unwrap();
    let record = Record::create_in(parent.path()).unwrap();
    let home = users_home().unwrap();
    assert!(record.add(&home).is_err());
    assert!(record.add(home.parent().unwrap()).is_err());
    assert!(record.add(Path::new("/")).is_err());
    assert_eq!(fs::read_to_string(&record.path).unwrap(), "");
}
