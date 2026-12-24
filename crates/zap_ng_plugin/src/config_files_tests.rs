// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::os::unix::fs::{PermissionsExt as _, symlink};

use super::*;

/// The configuration directory `config`, and beside it `dotfiles`, a repository of the user's.
struct Files {
    directory: tempfile::TempDir,
    paths: ConfigPaths,
}

impl Files {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        for name in ["config", "dotfiles"] {
            fs::create_dir(directory.path().join(name)).unwrap();
        }
        let config = directory.path().join("config");
        let paths = ConfigPaths {
            settings: config.join("settings.toml"),
            zap_ng: config.join("zap-ng.toml"),
            ssh_profiles: config.join("ssh-profiles.toml"),
            ssh_manager: config.join("ssh/manager.toml"),
            imported_settings: directory.path().join("old/settings.toml"),
        };
        Self { directory, paths }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.directory.path().join(path)
    }

    /// Makes `settings.toml` a link to `dotfiles/mine.toml`, which holds `old`.
    fn with_linked_settings() -> Self {
        let files = Self::new();
        fs::write(files.at("dotfiles/mine.toml"), "old").unwrap();
        symlink("../dotfiles/mine.toml", &files.paths.settings).unwrap();
        files
    }

    fn write_settings(&self, text: &str) -> Result<(), String> {
        self.paths
            .replace(&[(ConfigFile::Settings, text.to_owned())])
    }

    fn names(&self, directory: &str) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.at(directory))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.at(path)).unwrap()
    }
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// Whether permissions stop this process, which they do not stop as root.
fn permissions_hold(directory: &Path) -> bool {
    File::create(directory.join("probe")).is_err()
}

#[test]
fn a_file_that_is_not_there_reads_as_none_and_is_made() {
    let files = Files::new();
    assert_eq!(files.paths.read(ConfigFile::ZapNg), Ok(None));
    assert_eq!(files.paths.modified(ConfigFile::ZapNg), None);
    files
        .paths
        .replace(&[(ConfigFile::ZapNg, "new".to_owned())])
        .unwrap();
    assert_eq!(
        files.paths.read(ConfigFile::ZapNg),
        Ok(Some("new".to_owned()))
    );
    assert!(files.paths.modified(ConfigFile::ZapNg).is_some());
    assert_eq!(files.names("config"), ["zap-ng.toml"]);
}

#[test]
fn a_linked_file_is_replaced_whole_and_keeps_its_permissions() {
    let files = Files::with_linked_settings();
    let file = files.at("dotfiles/mine.toml");
    set_mode(&file, 0o640);
    let mut before = File::open(&file).unwrap();
    files.write_settings("new").unwrap();
    assert!(files.paths.settings.is_symlink());
    assert_eq!(files.read("dotfiles/mine.toml"), "new");
    assert_eq!(mode(&file), 0o640);
    assert_eq!(files.names("dotfiles"), ["mine.toml"]);
    assert_eq!(files.names("config"), ["settings.toml"]);
    // Whoever had it open still reads the text from before, so nothing ever sees half a file.
    let mut text = String::new();
    before.read_to_string(&mut text).unwrap();
    assert_eq!(text, "old");
}

#[test]
fn a_directory_where_nothing_can_be_moved_has_its_file_written_over() {
    let files = Files::with_linked_settings();
    let directory = files.at("dotfiles");
    let file = files.at("dotfiles/mine.toml");
    set_mode(&file, 0o600);
    set_mode(&directory, 0o500);
    if !permissions_hold(&directory) {
        return;
    }
    let result = files.write_settings("a longer text");
    let shorter = files.write_settings("new");
    set_mode(&directory, 0o700);
    assert_eq!((result, shorter), (Ok(()), Ok(())));
    assert_eq!(files.read("dotfiles/mine.toml"), "new");
    assert_eq!(mode(&file), 0o600);
    assert_eq!(files.names("dotfiles"), ["mine.toml"]);
}

#[test]
fn where_one_file_cannot_be_written_none_is_changed() {
    let files = Files::with_linked_settings();
    set_mode(&files.at("dotfiles/mine.toml"), 0o400);
    if File::options()
        .write(true)
        .open(&files.paths.settings)
        .is_ok()
    {
        return;
    }
    fs::write(&files.paths.zap_ng, "old").unwrap();
    let error = files
        .paths
        .replace(&[
            (ConfigFile::ZapNg, "new".to_owned()),
            (ConfigFile::Settings, "new".to_owned()),
        ])
        .unwrap_err();
    assert_eq!(
        error,
        "settings.toml can't be written: Permission denied (os error 13)"
    );
    assert_eq!(files.read("config/zap-ng.toml"), "old");
    assert_eq!(files.read("dotfiles/mine.toml"), "old");
    assert_eq!(files.names("config"), ["settings.toml", "zap-ng.toml"]);
    assert_eq!(files.names("dotfiles"), ["mine.toml"]);
}

#[test]
fn a_link_that_leads_to_no_file_is_told_without_its_path() {
    let files = Files::new();
    let cases = [
        (
            "../dotfiles/mine.toml",
            "settings.toml is a link to a file that does not exist",
        ),
        ("../dotfiles", "settings.toml is not a file"),
        ("settings.toml", "settings.toml: "),
    ];
    for (target, expected) in cases {
        symlink(target, &files.paths.settings).unwrap();
        let error = files.paths.read(ConfigFile::Settings).unwrap_err();
        assert!(error.starts_with(expected), "{error}");
        assert!(!error.contains("dotfiles"), "{error}");
        fs::remove_file(&files.paths.settings).unwrap();
    }
    // One made anew goes where the link says.
    symlink("../dotfiles/mine.toml", &files.paths.settings).unwrap();
    files.write_settings("new").unwrap();
    assert!(files.paths.settings.is_symlink());
    assert_eq!(files.read("dotfiles/mine.toml"), "new");
}

#[test]
fn two_names_of_one_file_are_refused() {
    let files = Files::with_linked_settings();
    symlink("settings.toml", &files.paths.zap_ng).unwrap();
    let error = files
        .paths
        .replace(&[
            (ConfigFile::ZapNg, "one".to_owned()),
            (ConfigFile::Settings, "two".to_owned()),
        ])
        .unwrap_err();
    assert_eq!(error, "settings.toml and zap-ng.toml are the same file");
    assert_eq!(files.read("dotfiles/mine.toml"), "old");
    assert_eq!(files.names("dotfiles"), ["mine.toml"]);
}

#[test]
fn what_a_stopped_run_left_is_removed_and_the_imported_file_only_read() {
    let files = Files::with_linked_settings();
    let left = unfinished_path(&files.at("dotfiles/mine.toml").canonicalize().unwrap());
    fs::write(&left, "ne").unwrap();
    files.paths.remove_unfinished();
    assert_eq!(files.names("dotfiles"), ["mine.toml"]);

    for (file, expected) in [
        (
            ConfigFile::ImportedSettings,
            "the imported settings.toml is only read",
        ),
        (ConfigFile::SshProfiles, "ssh-profiles.toml is only read"),
    ] {
        let error = files
            .paths
            .replace(&[(file, "new".to_owned())])
            .unwrap_err();
        assert_eq!(error, expected);
    }
}
