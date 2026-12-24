// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn only_directories_below_the_home_directory_may_be_emptied() {
    let home = Path::new("/home/someone");
    assert!(may_be_emptied(Path::new("/home/someone/.zap-ng"), home));
    assert!(may_be_emptied(
        Path::new("/home/someone/.local/state/zap-ng"),
        home
    ));
    for refused in ["/home/someone", "", "zap-ng", "/", "/home", "/home/other/x"] {
        assert!(!may_be_emptied(Path::new(refused), home), "{refused}");
    }
}

#[test]
fn a_directory_is_emptied_but_for_the_log_files() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    std::fs::create_dir_all(state.join("plugins/import-zap")).unwrap();
    std::fs::write(state.join("plugins/import-zap/asked"), "").unwrap();
    std::fs::write(state.join("zap.sqlite"), "data").unwrap();
    std::fs::write(state.join("zap-ng.log"), "log").unwrap();
    std::fs::write(state.join("zap-ng.log.old.1"), "log").unwrap();
    // A link out of the directory is removed, what it points at is not.
    let outside = dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("kept"), "").unwrap();
    std::os::unix::fs::symlink(&outside, state.join("link")).unwrap();

    let failed = empty_directory(&state, &|path| is_log_file(path, Some(&state)));
    assert_eq!(failed, Vec::<String>::new());
    let mut left: Vec<String> = std::fs::read_dir(&state)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["zap-ng.log", "zap-ng.log.old.1"]);
    assert!(outside.join("kept").exists());

    // With nothing kept the directory goes too, and a missing one is no failure.
    let config = dir.path().join("config");
    std::fs::create_dir_all(config.join("themes")).unwrap();
    std::fs::write(config.join("settings.toml"), "").unwrap();
    assert_eq!(empty_directory(&config, &|_| false), Vec::<String>::new());
    assert!(!config.exists());
    assert_eq!(empty_directory(&config, &|_| false), Vec::<String>::new());
}

#[test]
fn the_downloaded_components_are_among_what_is_removed() {
    let components = crate::add_on_components::store_directory();
    assert!(
        directories()
            .iter()
            .any(|directory| components.starts_with(directory))
    );
}
