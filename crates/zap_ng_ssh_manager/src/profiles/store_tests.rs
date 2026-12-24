// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::document::{Profile, ProfileGroup, SharedCredential};
use crate::profiles::settings::{
    AuthMethod, ForwardedPort, LoginScript, ProfileSettings, ResolvedSettings,
};

fn sample() -> ProfilesDocument {
    let mut document = ProfilesDocument::default();
    document.options.show_recent_profiles = 5;
    document.options.hidden = vec!["x".into()];
    document.defaults.keepalive_interval = Some(30_000);
    let mut group = ProfileGroup {
        id: "g".into(),
        name: "prod".into(),
        color: "#d9534f".into(),
        ..Default::default()
    };
    group.defaults.user = Some("deploy".into());
    document.groups.push(group);
    document.credentials.push(SharedCredential {
        id: "c".into(),
        label: "ops".into(),
        username: "ops".into(),
        ..Default::default()
    });
    let mut profile = Profile {
        id: "p".into(),
        name: "web".into(),
        group: "g".into(),
        icon: "server".into(),
        ..Default::default()
    };
    profile.settings.host = Some("web.example.com".into());
    profile.settings.auth = Some(AuthMethod::PublicKey);
    profile.settings.private_keys = Some(vec!["/keys/id".into()]);
    profile.settings.forwarded_ports = Some(vec![ForwardedPort::default()]);
    profile.settings.scripts = Some(vec![LoginScript {
        expect: "$ ".into(),
        send: "uptime".into(),
        optional: true,
        ..Default::default()
    }]);
    document.profiles.push(profile);
    document
}

/// A profile that sets every setting there is.
fn full_profile(id: &str, name: &str) -> Profile {
    let mut settings = ProfileSettings::from_resolved(&ResolvedSettings::default());
    settings.host = Some("full.example.com".into());
    settings.notes = Some("two\nlines".into());
    settings.kex = Some(vec!["curve25519-sha256".into()]);
    settings.forwarded_ports = Some(vec![ForwardedPort::default()]);
    settings.scripts = Some(vec![LoginScript {
        expect: "$ ".into(),
        send: "uptime".into(),
        ..Default::default()
    }]);
    Profile {
        id: id.into(),
        name: name.into(),
        icon: "database".into(),
        settings,
        ..Default::default()
    }
}

fn profile(id: &str, name: &str) -> Profile {
    let mut profile = Profile {
        id: id.into(),
        name: name.into(),
        ..Default::default()
    };
    profile.settings.host = Some(format!("{id}.example.com"));
    profile
}

/// The document with its profiles in the order of their ids: the store reads them in the
/// order of their directories.
fn by_id(mut document: ProfilesDocument) -> ProfilesDocument {
    document.profiles.sort_by(|a, b| a.id.cmp(&b.id));
    document
}

fn root(directory: &tempfile::TempDir) -> PathBuf {
    directory.path().join(SSH_DIRECTORY_NAME)
}

fn profile_file(root: &Path, name: &str) -> PathBuf {
    root.join(PROFILES_DIRECTORY_NAME)
        .join(name)
        .join(PROFILE_FILE_NAME)
}

fn directories(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root.join(PROFILES_DIRECTORY_NAME))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn modified(path: &Path) -> std::time::SystemTime {
    std::fs::metadata(path).unwrap().modified().unwrap()
}

#[test]
fn a_directory_that_does_not_exist_reads_as_empty_and_is_not_made() {
    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    assert_eq!(load_profiles(&root).unwrap(), ProfilesDocument::default());
    assert!(!root.exists());
    assert_eq!(
        load_state(&directory.path().join(STATE_FILE_NAME)).unwrap(),
        ManagerState::default()
    );
}

#[test]
fn the_document_reads_back_as_it_was_written() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("nested").join(SSH_DIRECTORY_NAME);
    let mut document = sample();
    document.profiles.push(full_profile("q", "everything"));
    save_profiles(&root, &document).unwrap();
    assert_eq!(by_id(load_profiles(&root).unwrap()), by_id(document));
}

#[test]
fn each_profile_has_a_directory_and_the_rest_is_in_the_manager_file() {
    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    save_profiles(&root, &sample()).unwrap();
    assert_eq!(directories(&root), ["web"]);
    let text = std::fs::read_to_string(profile_file(&root, "web")).unwrap();
    assert!(text.contains("id = \"p\""), "{text}");
    assert!(text.contains("host = \"web.example.com\""), "{text}");
    assert!(text.contains("auth = \"public-key\""), "{text}");
    // Only what the profile overrides is written.
    assert!(!text.contains("port = 22"), "{text}");
    assert!(!text.contains("term ="), "{text}");
    let manager = std::fs::read_to_string(root.join(MANAGER_FILE_NAME)).unwrap();
    assert!(manager.contains("[[groups]]"), "{manager}");
    assert!(manager.contains("[[credentials]]"), "{manager}");
    assert!(manager.contains("keepalive_interval = 30000"), "{manager}");
    assert!(manager.contains("show_recent_profiles = 5"), "{manager}");
    assert!(!manager.contains("web.example.com"), "{manager}");
}

#[test]
fn a_hand_written_profile_with_few_keys_is_read_and_gets_an_id() {
    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    let path = profile_file(&root, "box");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "name = \"box\"\nhost = \"box.lan\"\nport = 2222\n").unwrap();
    let document = load_profiles(&root).unwrap();
    assert_eq!(document.options.show_recent_profiles, 3);
    let resolved = document.resolve(&document.profiles[0]);
    assert_eq!(
        (resolved.settings.host.as_str(), resolved.settings.port),
        ("box.lan", 2222)
    );
    // The id it was given is in its file, so it is the same the next time.
    let id = document.profiles[0].id.clone();
    assert!(!id.is_empty());
    assert_eq!(load_profiles(&root).unwrap().profiles[0].id, id);
}

#[test]
fn a_change_to_one_profile_writes_only_its_file() {
    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    let mut document = sample();
    document.profiles.push(profile("b", "db"));
    let (mut store, _) = ProfileStore::open(&root);
    store.save(&document).unwrap();
    let manager = modified(&root.join(MANAGER_FILE_NAME));
    let web = modified(&profile_file(&root, "web"));
    let db = modified(&profile_file(&root, "db"));

    std::thread::sleep(std::time::Duration::from_millis(20));
    document.profiles[1].settings.port = Some(2200);
    store.save(&document).unwrap();
    assert_eq!(modified(&root.join(MANAGER_FILE_NAME)), manager);
    assert_eq!(modified(&profile_file(&root, "web")), web);
    assert_ne!(modified(&profile_file(&root, "db")), db);
    assert_eq!(by_id(load_profiles(&root).unwrap()), by_id(document));
}

#[test]
fn a_renamed_profile_keeps_its_id_and_takes_its_directory_along() {
    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    let mut document = sample();
    let (mut store, _) = ProfileStore::open(&root);
    store.save(&document).unwrap();
    let memory = store.memory_path("p").unwrap();
    std::fs::write(&memory, "the disk is small\n").unwrap();

    document.profiles[0].name = "frontend".into();
    store.save(&document).unwrap();
    assert_eq!(directories(&root), ["frontend"]);
    let memory = store.memory_path("p").unwrap();
    assert!(memory.starts_with(root.join(PROFILES_DIRECTORY_NAME).join("frontend")));
    assert_eq!(
        std::fs::read_to_string(memory).unwrap(),
        "the disk is small\n"
    );
    assert_eq!(load_profiles(&root).unwrap(), document);
}

#[test]
fn profiles_of_one_name_get_directories_of_their_own() {
    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    // The second differs only in case, which macOS's file system does not tell apart.
    let mut document = ProfilesDocument {
        profiles: vec![
            profile("a", "web"),
            profile("b", "Web"),
            profile("c", "web"),
        ],
        ..Default::default()
    };
    let (mut store, _) = ProfileStore::open(&root);
    store.save(&document).unwrap();
    assert_eq!(directories(&root), ["Web-2", "web", "web-3"]);
    assert_eq!(by_id(load_profiles(&root).unwrap()), document);

    // Deleting the first leaves the others where they are.
    document.profiles.remove(0);
    store.save(&document).unwrap();
    assert_eq!(directories(&root), ["Web-2", "web-3"]);
    assert_eq!(by_id(load_profiles(&root).unwrap()), document);
}

#[test]
fn names_a_file_system_refuses_still_get_a_directory() {
    assert_eq!(
        directory_name("a/b\\c:d*e?f\"g<h>i|j"),
        "a-b-c-d-e-f-g-h-i-j"
    );
    assert_eq!(directory_name("  ..hidden.. "), "hidden");
    assert_eq!(directory_name(".."), "profile");
    assert_eq!(directory_name(""), "profile");
    assert_eq!(directory_name("tab\there"), "tab-here");
    assert_eq!(directory_name("数据库 (生产)"), "数据库 (生产)");
    let long = directory_name(&"长".repeat(200));
    assert!(
        long.len() <= 100 && long.chars().all(|ch| ch == '长'),
        "{long}"
    );

    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    let document = ProfilesDocument {
        profiles: vec![
            profile("a", "../../escape"),
            profile("b", "a/b"),
            profile("c", ""),
            profile("d", &"x".repeat(400)),
            profile("e", "nul\0byte"),
        ],
        ..Default::default()
    };
    save_profiles(&root, &document).unwrap();
    assert_eq!(by_id(load_profiles(&root).unwrap()), document);
    // Every directory is directly under `profiles/`.
    assert_eq!(directories(&root).len(), 5);
    assert!(!directory.path().join("escape").exists());
}

#[test]
fn an_openssh_alias_maps_to_one_directory_and_back() {
    for alias in [
        "web-1", "db.prod", ".hidden", "..", "a/b", "名字", "a%2Fb", "A",
    ] {
        let name = openssh_directory_name(alias);
        assert!(!name.contains('/') && !name.starts_with('.'), "{name}");
        assert_eq!(openssh_alias_of_directory(&name).as_deref(), Some(alias));
    }
    assert_eq!(openssh_directory_name("web-1"), "web-1");
    assert_eq!(openssh_directory_name("a/b"), "a%2Fb");
    assert_eq!(openssh_alias_of_directory("not%zz"), None);
}

#[test]
fn a_deleted_profile_loses_its_files_and_keeps_what_else_is_there() {
    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    let mut document = sample();
    document.profiles.push(profile("b", "db"));
    let (mut store, _) = ProfileStore::open(&root);
    store.save(&document).unwrap();
    std::fs::write(store.memory_path("p").unwrap(), "x").unwrap();
    std::fs::write(store.memory_path("b").unwrap(), "x").unwrap();
    let keep = store.profile_directory("b").unwrap().join("my-notes.txt");
    std::fs::write(&keep, "mine").unwrap();

    document.profiles.clear();
    store.save(&document).unwrap();
    assert_eq!(directories(&root), ["db"]);
    assert_eq!(std::fs::read_to_string(&keep).unwrap(), "mine");
    assert!(!keep.with_file_name(MEMORY_FILE_NAME).exists());
    assert!(load_profiles(&root).unwrap().profiles.is_empty());
}

#[test]
fn a_damaged_profile_is_left_out_and_left_alone() {
    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    let mut document = sample();
    document.profiles.push(profile("b", "db"));
    save_profiles(&root, &document).unwrap();
    let damaged = profile_file(&root, "db");
    std::fs::write(&damaged, "name = \"db\nhost = 1\n").unwrap();

    let (mut store, loaded) = ProfileStore::open(&root);
    let mut loaded = loaded.unwrap();
    assert!(store.read_only().is_none());
    assert_eq!(loaded.profiles.len(), 1);
    assert_eq!(loaded.profiles[0].id, "p");
    assert_eq!(store.unreadable().len(), 1);
    assert_eq!(store.unreadable()[0].directory, "db");
    assert!(store.unreadable()[0].reason.contains("profile.toml"));

    // Saves go on for the others, and a new profile of its name does not take its directory.
    loaded.profiles[0].settings.port = Some(2200);
    loaded.profiles.push(profile("n", "db"));
    store.save(&loaded).unwrap();
    assert_eq!(directories(&root), ["db", "db-2", "web"]);
    assert_eq!(
        std::fs::read_to_string(&damaged).unwrap(),
        "name = \"db\nhost = 1\n"
    );

    // Repaired, it is a profile again.
    std::fs::write(
        &damaged,
        "id = \"b\"\nname = \"db\"\nhost = \"b.example.com\"\n",
    )
    .unwrap();
    let repaired = store.load().unwrap();
    assert!(store.unreadable().is_empty());
    assert_eq!(repaired.profiles.len(), 3);
}

#[test]
fn a_copied_directory_does_not_stand_in_for_its_original() {
    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    save_profiles(&root, &sample()).unwrap();
    let copy = profile_file(&root, "web copy");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::copy(profile_file(&root, "web"), &copy).unwrap();
    let (store, loaded) = ProfileStore::open(&root);
    assert_eq!(loaded.unwrap().profiles.len(), 1);
    assert_eq!(store.unreadable().len(), 1);
    assert_eq!(store.unreadable()[0].directory, "web copy");
    assert!(store.profile_directory("p").unwrap().ends_with("web"));
}

#[test]
fn a_damaged_manager_file_makes_the_store_read_only() {
    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    let document = sample();
    save_profiles(&root, &document).unwrap();
    let manager = root.join(MANAGER_FILE_NAME);
    std::fs::write(&manager, "[options\n").unwrap();

    let (mut store, loaded) = ProfileStore::open(&root);
    assert!(matches!(loaded, Err(StoreError::Parse { .. })));
    assert!(store.read_only().is_some());
    assert!(matches!(
        store.save(&document),
        Err(StoreError::ReadOnly(_))
    ));
    assert_eq!(std::fs::read_to_string(&manager).unwrap(), "[options\n");

    // A download replaces it, and finds the profiles' directories where they are.
    save_profiles(&root, &document).unwrap();
    assert_eq!(directories(&root), ["web"]);
    assert_eq!(load_profiles(&root).unwrap(), document);
}

#[test]
fn what_is_logged_of_an_error_names_no_profile_and_quotes_no_line() {
    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    let folder = root.join(PROFILES_DIRECTORY_NAME).join("bank.internal");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(PROFILE_FILE_NAME);
    std::fs::write(&path, "port = \"hunter2\"\n").unwrap();
    let parse = parse::<Profile>(&path, "port = \"hunter2\"\n").unwrap_err();
    // What the user is shown does say where it is.
    assert!(parse.to_string().contains("hunter2") && parse.to_string().contains("bank"));
    let read = read_text(&folder).unwrap_err();
    let write = write_text(&path.join("under-a-file"), "").unwrap_err();
    for error in [parse, read, write] {
        let logged = error.for_log();
        assert!(
            !logged.contains("hunter2") && !logged.contains("bank"),
            "{logged}"
        );
    }
}

#[test]
fn the_state_reads_back_as_it_was_written() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(STATE_FILE_NAME);
    let mut state = ManagerState::default();
    state.note_launch(&sample().profiles[0], 3);
    state.set_collapsed("g", true);
    save_state(&path, &state).unwrap();
    assert_eq!(load_state(&path).unwrap(), state);
}

#[test]
fn saving_through_a_link_changes_the_file_it_leads_to() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let directory = tempfile::tempdir().unwrap();
    let root = root(&directory);
    save_profiles(&root, &sample()).unwrap();
    let dotfiles = directory.path().join("dotfiles");
    std::fs::create_dir(&dotfiles).unwrap();
    let linked = [
        (root.join(MANAGER_FILE_NAME), "ssh.toml"),
        (profile_file(&root, &directories(&root)[0]), "host.toml"),
    ];
    for (path, name) in &linked {
        let file = dotfiles.join(name);
        std::fs::rename(path, &file).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        // The second through another link, and each relative to its own directory.
        symlink(name, dotfiles.join(format!("{name}.link"))).unwrap();
        symlink(dotfiles.join(format!("{name}.link")), path).unwrap();
    }

    let mut document = sample();
    document.options.show_recent_profiles = 9;
    for profile in &mut document.profiles {
        profile.settings.port = Some(2022);
    }
    save_profiles(&root, &document).unwrap();
    assert_eq!(by_id(load_profiles(&root).unwrap()), by_id(document));
    for (path, name) in &linked {
        assert!(path.is_symlink());
        let file = dotfiles.join(name);
        assert!(!file.is_symlink());
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o644);
    }
    assert_eq!(std::fs::read_dir(&dotfiles).unwrap().count(), 4);
}

#[test]
fn a_linked_file_is_made_where_missing_and_left_alone_where_read_only() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("dotfiles/ssh.toml");
    let link = directory.path().join("manager.toml");
    symlink("dotfiles/ssh.toml", &link).unwrap();
    write_text(&link, "made").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "made");

    let set_mode = |path: &Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    set_mode(&file, 0o400);
    if std::fs::OpenOptions::new().write(true).open(&file).is_ok() {
        // As root.
        return;
    }
    write_text(&link, "refused").unwrap_err();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "made");

    set_mode(&file, 0o600);
    set_mode(file.parent().unwrap(), 0o500);
    let written = write_text(&link, "in place");
    set_mode(file.parent().unwrap(), 0o700);
    written.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "in place");

    std::fs::remove_file(&file).unwrap();
    symlink("../manager.toml", &file).unwrap();
    write_text(&link, "a circle").unwrap_err();
    assert!(link.is_symlink() && file.is_symlink());
}
