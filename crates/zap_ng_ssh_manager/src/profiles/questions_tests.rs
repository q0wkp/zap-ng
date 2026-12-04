// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::document::{Profile, SharedCredential};
use crate::secrets::test_support::InMemorySecretStore;

fn document_and_profile() -> (ProfilesDocument, ResolvedProfile) {
    let mut document = ProfilesDocument::default();
    let mut profile = Profile {
        name: "web".into(),
        ..Default::default()
    };
    profile.settings.host = Some("web.lan".into());
    let id = document.write_profile(profile);
    let resolved = document.resolve(document.profile(&id).unwrap());
    (document, resolved)
}

fn request(token: &str, prompt: &str) -> AskpassRequest {
    AskpassRequest {
        token: token.into(),
        kind: String::new(),
        prompt: prompt.into(),
    }
}

fn ask(outcome: Outcome) -> Question {
    match outcome {
        Outcome::Ask(question) => question,
        other => panic!("expected a question for the user, got {other:?}"),
    }
}

#[test]
fn a_saved_password_answers_the_first_question_and_the_user_the_second() {
    let (document, profile) = document_and_profile();
    let mut questions = Questions::new(InMemorySecretStore::default());
    questions
        .store()
        .set(&profile.id, SecretKind::Password, "saved")
        .unwrap();
    questions.register("t", Launch::new(&document, &profile, "root"));
    let prompt = request("t", "root@web.lan's password: ");
    assert_eq!(
        questions.receive(&prompt),
        Outcome::Reply(AskpassReply::Answer("saved".into()))
    );
    let question = ask(questions.receive(&prompt));
    assert_eq!(question.prefill.as_deref(), Some("saved"));
    assert_eq!(question.profile_name, "web");
    assert_eq!(
        question.remember,
        Some((profile.id.clone(), SecretKind::Password))
    );
}

#[test]
fn without_a_saved_password_the_user_is_asked_and_the_answer_can_be_remembered() {
    let (document, profile) = document_and_profile();
    let mut questions = Questions::new(InMemorySecretStore::default());
    questions.register("t", Launch::new(&document, &profile, "root"));
    let question = ask(questions.receive(&request("t", "root@web.lan's password: ")));
    assert_eq!(question.prefill, None);
    questions.remember(&question, "typed");
    let saved = questions
        .store()
        .get(&profile.id, SecretKind::Password)
        .unwrap();
    assert_eq!(saved.as_deref().map(String::as_str), Some("typed"));
}

#[test]
fn a_keyboard_interactive_password_question_uses_the_saved_password_too() {
    let (document, profile) = document_and_profile();
    let mut questions = Questions::new(InMemorySecretStore::default());
    questions
        .store()
        .set(&profile.id, SecretKind::Password, "saved")
        .unwrap();
    questions.register("t", Launch::new(&document, &profile, "root"));
    assert_eq!(
        questions.receive(&request("t", "(root@web.lan) Password: ")),
        Outcome::Reply(AskpassReply::Answer("saved".into()))
    );
    let code = ask(questions.receive(&request("t", "Verification code: ")));
    assert_eq!((code.prefill, code.remember), (None, None));
}

#[test]
fn a_shared_credential_holds_the_password_for_its_profiles() {
    let (mut document, _) = document_and_profile();
    document.credentials.push(SharedCredential {
        id: "c".into(),
        ..Default::default()
    });
    let mut stored = document.profiles[0].clone();
    stored.settings.credential = Some("c".into());
    let profile = document.resolve(&stored);
    assert_eq!(
        password_slot(&document, &profile, "root"),
        ("c".to_string(), SecretKind::OneKeyPassword)
    );
}

#[test]
fn an_address_typed_into_quick_connect_has_a_slot_of_its_own() {
    let document = ProfilesDocument::default();
    let quick = document.resolve(&crate::profiles::parse_quick_connect("me@host:2222").unwrap());
    assert_eq!(
        password_slot(&document, &quick, "me"),
        ("ssh@host:2222/me".to_string(), SecretKind::Password)
    );
}

#[test]
fn a_passphrase_is_saved_per_key_and_found_where_it_was_saved_before() {
    let (document, profile) = document_and_profile();
    let mut questions = Questions::new(InMemorySecretStore::default());
    questions
        .store()
        .set(&profile.id, SecretKind::Passphrase, "old")
        .unwrap();
    questions.register("t", Launch::new(&document, &profile, "root"));
    let prompt = request("t", "Enter passphrase for key '/keys/id': ");
    assert_eq!(
        questions.receive(&prompt),
        Outcome::Reply(AskpassReply::Answer("old".into()))
    );
    let question = ask(questions.receive(&prompt));
    assert_eq!(question.remember, Some(passphrase_slot("/keys/id")));
    questions.remember(&question, "new");

    questions.register("t2", Launch::new(&document, &profile, "root"));
    assert_eq!(
        questions.receive(&request("t2", "Enter passphrase for key '/keys/id': ")),
        Outcome::Reply(AskpassReply::Answer("new".into()))
    );
    // Another key has its own passphrase.
    assert_ne!(passphrase_slot("/keys/id"), passphrase_slot("/keys/other"));
}

#[test]
fn a_host_key_question_always_goes_to_the_user() {
    let (document, profile) = document_and_profile();
    let mut questions = Questions::new(InMemorySecretStore::default());
    questions.register("t", Launch::new(&document, &profile, "root"));
    let mut host_key = request(
        "t",
        "The authenticity of host 'web.lan (10.0.0.7)' can't be established.\nED25519 key fingerprint is SHA256:abc.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ",
    );
    host_key.kind = "confirm".into();
    let question = ask(questions.receive(&host_key));
    assert!(matches!(question.prompt, SshPrompt::HostKey { .. }));
    assert_eq!(question.remember, None);
}

#[test]
fn a_notice_is_acknowledged_without_the_user() {
    let mut questions = Questions::new(InMemorySecretStore::default());
    let mut notice = request("t", "Confirm user presence for key");
    notice.kind = "none".into();
    assert_eq!(
        questions.receive(&notice),
        Outcome::Reply(AskpassReply::Answer(String::new()))
    );
}

#[test]
fn a_question_of_an_unknown_attempt_is_asked_without_a_saved_answer() {
    let mut questions = Questions::new(InMemorySecretStore::default());
    let first = ask(questions.receive(&request("?", "root@web.lan's password: ")));
    let second = ask(questions.receive(&request("?", "root@web.lan's password: ")));
    assert_eq!(
        (first.prefill.clone(), first.remember.clone()),
        (None, None)
    );
    assert_eq!(first.profile_name, "");
    assert_ne!(first.id, second.id);
}

#[test]
fn an_attempt_that_ended_is_forgotten() {
    let (document, profile) = document_and_profile();
    let mut questions = Questions::new(InMemorySecretStore::default());
    questions
        .store()
        .set(&profile.id, SecretKind::Password, "saved")
        .unwrap();
    questions.register("t", Launch::new(&document, &profile, "root"));
    questions.unregister("t");
    assert!(matches!(
        questions.receive(&request("t", "root@web.lan's password: ")),
        Outcome::Ask(_)
    ));
}

#[test]
fn a_launch_is_found_by_its_token_with_the_arguments_of_its_ssh() {
    let (document, profile) = document_and_profile();
    let mut questions = Questions::new(InMemorySecretStore::default());
    let mut launch = Launch::new(&document, &profile, "root");
    assert!(launch.ssh_args.is_empty());
    launch.ssh_args = vec!["--".into(), "web.lan".into()];
    questions.register("t", launch);
    assert_eq!(
        questions.launch("t").map(|launch| launch.ssh_args.clone()),
        Some(vec!["--".to_string(), "web.lan".to_string()])
    );
    assert!(questions.launch("other").is_none());
    questions.unregister("t");
    assert!(questions.launch("t").is_none());
}
