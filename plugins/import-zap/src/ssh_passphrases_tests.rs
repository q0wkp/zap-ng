// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use serde_json::json;

use crate::test_support::Home;

const MANAGER: &str = "[[credentials]]\nid = \"c1\"\nkind = \"key\"\nkey_path = \"/keys/ops\"\n\n\
                       [[groups]]\nid = \"g1\"\nname = \"prod\"\n";

fn write(home: &Home, file: &str, text: &str) {
    let path = home.config().join("ssh").join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn every_id_a_passphrase_can_be_under_is_given() {
    let home = Home::new();
    write(&home, "manager.toml", MANAGER);
    write(&home, "profiles/web/profile.toml", "id = \"p1\"\n");
    // Neither is a profile.
    write(&home, "profiles/notes/readme.txt", "");
    write(&home, "profiles/.DS_Store", "");
    std::fs::write(
        home.state().join("ssh-profiles-state.toml"),
        "recent = [\"p1\"]\nmigrated = [\"deleted\", \"p1\"]\n",
    )
    .unwrap();
    let tables = json!({
        "ssh_nodes": [{"id": "s4", "kind": "server"}],
        "ssh_onekey_credentials": [{"id": "c2", "kind": "password"}],
    });
    home.run(5, &tables).unwrap();
    assert_eq!(
        *home.deleted.borrow(),
        [["c1", "c2", "deleted", "p1", "s4"]]
    );
}

#[test]
fn without_a_profile_the_keychain_is_not_asked() {
    let home = Home::new();
    home.run(5, &json!({})).unwrap();
    assert!(home.deleted.borrow().is_empty());
}

#[test]
fn a_keychain_that_refuses_and_a_profile_that_cannot_be_read_leave_the_step_undone() {
    let mut home = Home::new();
    write(&home, "profiles/web/profile.toml", "id = \"p1\"\n");
    home.keychain_error = Some("the keychain is locked".to_owned());
    assert_eq!(
        home.run(5, &json!({})).unwrap_err(),
        "the private keys' passphrases that an earlier version saved can't be deleted from the \
         keychain: the keychain is locked"
    );
    home.keychain_error = None;
    home.deleted.take();

    write(&home, "profiles/db/profile.toml", "id = \n");
    let error = home.run(5, &json!({})).unwrap_err();
    assert!(
        error.starts_with("ssh/profiles/db/profile.toml, line 1: "),
        "{error}"
    );
    assert!(home.deleted.borrow().is_empty());
}

#[test]
fn a_link_that_leads_nowhere_is_not_taken_for_a_missing_profile() {
    let missing = "/nowhere/to/be/found";
    for (link, shown) in [
        (
            "profiles/web/profile.toml",
            "ssh/profiles/web/profile.toml is a link to a file that does not exist",
        ),
        ("profiles/web", "ssh/profiles/web: "),
        ("profiles", "ssh/profiles: "),
        ("", "ssh/profiles: "),
    ] {
        let home = Home::new();
        let link = home.config().join("ssh").join(link);
        let link = link.components().collect::<std::path::PathBuf>();
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(missing, &link).unwrap();
        let error = home.run(5, &json!({})).unwrap_err();
        assert!(error.starts_with(shown), "{error}");
        assert!(home.deleted.borrow().is_empty());
    }
}

#[test]
fn a_linked_file_beside_the_profiles_is_none() {
    let home = Home::new();
    write(&home, "profiles/web/profile.toml", "id = \"p1\"\n");
    let notes = home.path().join("notes.txt");
    std::fs::write(&notes, "").unwrap();
    std::os::unix::fs::symlink(notes, home.config().join("ssh/profiles/notes")).unwrap();
    home.run(5, &json!({})).unwrap();
    assert_eq!(*home.deleted.borrow(), [["p1"]]);
}
