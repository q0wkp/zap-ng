// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::askpass::AskpassRequest;
use crate::profiles::document::{Profile, SharedCredential};
use crate::profiles::{Outcome, Questions, passphrase_slot};
use crate::secrets::test_support::InMemorySecretStore;

fn profile(id: &str, name: &str, host: &str) -> Profile {
    let mut profile = Profile {
        id: id.into(),
        name: name.into(),
        ..Default::default()
    };
    profile.settings.host = Some(host.into());
    profile.settings.user = Some("ops".into());
    profile
}

fn document() -> ProfilesDocument {
    let mut document = ProfilesDocument::default();
    document.credentials.push(SharedCredential {
        id: "c-pass".into(),
        label: "Fleet".into(),
        username: "deploy".into(),
        kind: CredentialKind::Password,
        key_path: String::new(),
    });
    document.credentials.push(SharedCredential {
        id: "c-key".into(),
        label: "Bastion key".into(),
        username: "jump".into(),
        kind: CredentialKind::Key,
        key_path: "/keys/bastion".into(),
    });
    let mut web = profile("web", "Web", "web.lan");
    web.settings.private_keys = Some(vec!["/keys/id_web".into(), "/keys/bastion".into()]);
    document.profiles.push(web);
    let mut db = profile("db", "Database", "db.lan");
    db.settings.port = Some(2222);
    db.settings.private_keys = Some(vec!["/keys/id_web".into()]);
    document.profiles.push(db);
    let mut shared = profile("shared", "Shared", "shared.lan");
    shared.settings.credential = Some("c-pass".into());
    document.profiles.push(shared);
    document
}

fn summary(secrets: &[SavedSecret]) -> Vec<(&str, &str, &str, SavedSecretKind)> {
    secrets
        .iter()
        .map(|secret| {
            (
                secret.label.as_str(),
                secret.detail.as_str(),
                secret.secret.as_str(),
                secret.kind,
            )
        })
        .collect()
}

#[test]
fn nothing_saved_offers_nothing() {
    let store = InMemorySecretStore::default();
    assert!(saved_secrets(&document(), &store).is_empty());
}

#[test]
fn lists_credentials_then_profile_passwords_then_key_passphrases() {
    let store = InMemorySecretStore::default();
    store
        .set("c-pass", SecretKind::OneKeyPassword, "fleet-pw")
        .unwrap();
    let (owner, kind) = passphrase_slot("/keys/bastion");
    store.set(&owner, kind, "bastion-pp").unwrap();
    store.set("db", SecretKind::Password, "db-pw").unwrap();
    let (owner, kind) = passphrase_slot("/keys/id_web");
    store.set(&owner, kind, "web-pp").unwrap();

    let secrets = saved_secrets(&document(), &store);
    assert_eq!(
        summary(&secrets),
        vec![
            ("Fleet", "deploy", "fleet-pw", SavedSecretKind::Password),
            (
                "Bastion key",
                "/keys/bastion",
                "bastion-pp",
                SavedSecretKind::Passphrase
            ),
            (
                "Database",
                "ops@db.lan:2222",
                "db-pw",
                SavedSecretKind::Password
            ),
            // Two profiles name the key; the credential's key is not listed again.
            (
                "id_web",
                "/keys/id_web",
                "web-pp",
                SavedSecretKind::Passphrase
            ),
        ]
    );
}

#[test]
fn a_profile_using_a_shared_credential_has_no_password_of_its_own() {
    let store = InMemorySecretStore::default();
    // Left from before the profile was given the credential.
    store.set("shared", SecretKind::Password, "stale").unwrap();
    assert!(saved_secrets(&document(), &store).is_empty());
}

#[test]
fn empty_secrets_are_left_out() {
    let store = InMemorySecretStore::default();
    store.set("c-pass", SecretKind::OneKeyPassword, "").unwrap();
    store.set("web", SecretKind::Password, "").unwrap();
    assert!(saved_secrets(&document(), &store).is_empty());
}

#[test]
fn passphrases_saved_under_the_owner_are_still_found() {
    let store = InMemorySecretStore::default();
    store
        .set("c-key", SecretKind::Passphrase, "old-bastion")
        .unwrap();
    store.set("db", SecretKind::Passphrase, "old-db").unwrap();

    let secrets = saved_secrets(&document(), &store);
    assert_eq!(
        summary(&secrets),
        vec![
            (
                "Bastion key",
                "/keys/bastion",
                "old-bastion",
                SavedSecretKind::Passphrase
            ),
            (
                "id_web",
                "/keys/id_web",
                "old-db",
                SavedSecretKind::Passphrase
            ),
        ]
    );
}

#[test]
fn a_passphrase_the_dialog_saved_is_listed_for_a_key_under_the_home_directory() {
    let home = dirs::home_dir().expect("a home directory");
    let mut questions = Questions::new(InMemorySecretStore::default());
    for (key, passphrase) in [(".ssh/id_web", "web-pp"), (".ssh/bastion", "bastion-pp")] {
        // ssh names the key by its whole path.
        let Outcome::Ask(question) = questions.receive(&AskpassRequest {
            token: "t".into(),
            kind: String::new(),
            prompt: format!("Enter passphrase for key '{}': ", home.join(key).display()),
        }) else {
            panic!("expected a question for the user");
        };
        questions.remember(&question, passphrase);
    }

    let mut document = ProfilesDocument::default();
    document.credentials.push(SharedCredential {
        id: "c-key".into(),
        label: "Bastion key".into(),
        kind: CredentialKind::Key,
        key_path: "~/.ssh/bastion".into(),
        ..Default::default()
    });
    for (id, key) in [
        ("tilde", "~/.ssh/id_web".to_string()),
        // The same key again, written out.
        ("whole", home.join(".ssh/id_web").display().to_string()),
    ] {
        let mut profile = profile(id, id, "web.lan");
        profile.settings.private_keys = Some(vec![key]);
        document.profiles.push(profile);
    }
    assert_eq!(
        summary(&saved_secrets(&document, questions.store())),
        vec![
            (
                "Bastion key",
                "~/.ssh/bastion",
                "bastion-pp",
                SavedSecretKind::Passphrase
            ),
            (
                "id_web",
                "~/.ssh/id_web",
                "web-pp",
                SavedSecretKind::Passphrase
            ),
        ]
    );
}

#[test]
fn a_profile_without_a_user_is_listed_by_host_and_port() {
    let mut document = ProfilesDocument::default();
    let mut ask = profile("ask", "Ask", "ask.lan");
    ask.settings.user = Some(String::new());
    document.profiles.push(ask);
    let store = InMemorySecretStore::default();
    store.set("ask", SecretKind::Password, "pw").unwrap();

    let secrets = saved_secrets(&document, &store);
    assert_eq!(
        summary(&secrets),
        vec![("Ask", "ask.lan:22", "pw", SavedSecretKind::Password)]
    );
}

#[test]
fn root_password_belongs_to_a_stored_profile() {
    assert_eq!(
        root_password_slot("web"),
        Some(("web".to_string(), SecretKind::RootPassword))
    );
    // An address typed into quick connect has no id.
    assert_eq!(root_password_slot(""), None);
}

#[test]
fn root_password_is_offered_only_when_one_is_saved() {
    let store = InMemorySecretStore::default();
    assert!(root_password(&store, "web").is_none());

    store.set("web", SecretKind::RootPassword, "").unwrap();
    assert!(root_password(&store, "web").is_none());

    store.set("web", SecretKind::RootPassword, "toor").unwrap();
    assert_eq!(
        root_password(&store, "web").as_deref().map(String::as_str),
        Some("toor")
    );
    // Another profile's is not this one's, nor is the login password root's.
    store.set("db", SecretKind::Password, "db-pw").unwrap();
    assert!(root_password(&store, "db").is_none());
    assert!(root_password(&store, "").is_none());
}
