// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::path::PathBuf;

use super::*;
use crate::migrations::Machine;
use crate::test_support::{unheard, PlainFiles};

const PROFILES: &str = r##"[options]
show_recent_profiles = 5
hidden = ["p2"]

[defaults]
keepalive_interval = 30000

[[groups]]
id = "g"
name = "prod"

[groups.defaults]
user = "deploy"

[[credentials]]
id = "c"
label = "ops"

# The front end.
[[profiles]]
id = "p1"
name = "web"
group = "g"
port = 2222 # not the usual one
a_later_setting = true

[[profiles.scripts]]
expect = "$ "
send = "uptime"

[[profiles]]
id = "p2"
name = "Web"

[[profiles]]
id = "p1"
name = "a/b"
"##;

fn configuration(text: &str) -> (tempfile::TempDir, PathBuf) {
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join(".config/zap-ng");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join(SINGLE_FILE), text).unwrap();
    (home, config)
}

fn run(home: &tempfile::TempDir) -> Result<(), String> {
    split_single_file(&mut Work {
        machine: &Machine {
            home: home.path(),
            work_dir: home.path(),
            user: "",
            config_files: &PlainFiles(home.path()),
            progress: &unheard(),
            copy_ssh_secret: &|_, _| panic!("this step copies no secret"),
            copy_ssh_passphrase: &|_, _, _| panic!("this step copies no secret"),
            delete_ssh_passphrases: &|_| panic!("this step deletes no secret"),
        },
        tables: Default::default(),
        changes: Vec::new(),
        begun_at: 0,
    })
}

fn names(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn each_profile_gets_a_directory_and_keeps_every_key() {
    let (home, config) = configuration(PROFILES);
    run(&home).unwrap();

    assert_eq!(names(&config), [DIRECTORY, BACKUP_FILE]);
    assert_eq!(read(config.join(BACKUP_FILE)), PROFILES);
    let ssh = config.join(DIRECTORY);
    assert_eq!(names(&ssh.join("profiles")), ["Web-2", "a-b", "web"]);
    assert_eq!(
        read(ssh.join("profiles/web/profile.toml")),
        "# The front end.\nid = \"p1\"\nname = \"web\"\ngroup = \"g\"\nport = 2222 # not the usual one\n\
         a_later_setting = true\n\n[[scripts]]\nexpect = \"$ \"\nsend = \"uptime\"\n"
    );
    let manager = read(ssh.join("manager.toml"));
    assert_eq!(
        manager,
        PROFILES.split("\n# The front end.").next().unwrap()
    );
    // The second profile of an id does not stand in the way of the first.
    assert_eq!(
        read(ssh.join("profiles/a-b/profile.toml")),
        "name = \"a/b\"\n"
    );
}

#[test]
fn nothing_to_convert_is_nothing_done() {
    let home = tempfile::tempdir().unwrap();
    run(&home).unwrap();
    assert!(names(home.path()).is_empty());
    let config = home.path().join(".zap-ng");
    std::fs::create_dir_all(config.join("ssh/profiles")).unwrap();
    run(&home).unwrap();
    assert_eq!(names(&config), [DIRECTORY]);
}

#[test]
fn profiles_written_inline_are_converted_too() {
    let (home, config) =
        configuration("profiles = [{ id = \"a\", name = \"box\", host = \"box.lan\" }]\n");
    run(&home).unwrap();
    let profile: DocumentMut = read(config.join("ssh/profiles/box/profile.toml"))
        .parse()
        .unwrap();
    assert_eq!(profile["host"].as_str(), Some("box.lan"));
    assert_eq!(read(config.join("ssh/manager.toml")), "");
}

#[test]
fn a_file_that_cannot_be_read_is_left_alone_and_not_quoted() {
    for (text, expected) in [
        (
            "[options]\n[[profiles]]\npassword = hunter2 oops\n",
            "ssh-profiles.toml, line 3",
        ),
        ("profiles = 3\n", "not a list of tables"),
        ("profiles = [3]\n", "not a list of tables"),
    ] {
        let (home, config) = configuration(text);
        let error = run(&home).unwrap_err();
        assert!(error.contains(expected), "{error}");
        assert!(!error.contains("hunter2"), "{error}");
        assert_eq!(names(&config), [SINGLE_FILE]);
        assert_eq!(read(config.join(SINGLE_FILE)), text);
    }
    let (home, config) = configuration("");
    std::fs::write(config.join(SINGLE_FILE), b"name = \"\xff\"\n").unwrap();
    assert!(run(&home).unwrap_err().contains("UTF-8"));
    assert_eq!(names(&config), [SINGLE_FILE]);
}

#[test]
fn a_conversion_stopped_before_the_move_starts_again() {
    let (home, config) = configuration(PROFILES);
    let half = config.join(UNFINISHED_DIRECTORY).join("profiles/half");
    std::fs::create_dir_all(&half).unwrap();
    std::fs::write(half.join("profile.toml"), "id = ").unwrap();
    run(&home).unwrap();
    assert_eq!(names(&config), [DIRECTORY, BACKUP_FILE]);
    assert_eq!(names(&config.join("ssh/profiles")), ["Web-2", "a-b", "web"]);
}

#[test]
fn a_conversion_stopped_after_the_move_only_renames_the_file() {
    let (home, config) = configuration(PROFILES);
    // The directory is in place, and was changed since.
    std::fs::create_dir_all(config.join("ssh/profiles/other")).unwrap();
    run(&home).unwrap();
    assert_eq!(names(&config.join("ssh/profiles")), ["other"]);
    assert_eq!(names(&config), [DIRECTORY, BACKUP_FILE]);

    // A backup that is there is the older one, and stays.
    std::fs::write(config.join(SINGLE_FILE), "[options]\n").unwrap();
    run(&home).unwrap();
    assert_eq!(read(config.join(BACKUP_FILE)), PROFILES);
    assert_eq!(read(config.join(SINGLE_FILE)), "[options]\n");
}
