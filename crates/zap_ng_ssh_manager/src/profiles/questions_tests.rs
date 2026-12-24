// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::dialogs::offers_remember;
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
fn a_passphrase_is_saved_per_key() {
    let (document, profile) = document_and_profile();
    let mut questions = Questions::new(InMemorySecretStore::default());
    let prompt = "Enter passphrase for key '/keys/id': ";
    questions.register("t", Launch::new(&document, &profile, "root"));
    let question = ask(questions.receive(&request("t", prompt)));
    assert_eq!(question.prefill, None);
    assert_eq!(question.remember, Some(passphrase_slot("/keys/id")));
    questions.remember(&question, "typed");

    questions.register("t2", Launch::new(&document, &profile, "root"));
    assert_eq!(
        questions.receive(&request("t2", prompt)),
        Outcome::Reply(AskpassReply::Answer("typed".into()))
    );
    // Another key has its own passphrase.
    assert_ne!(passphrase_slot("/keys/id"), passphrase_slot("/keys/other"));
}

#[test]
fn a_passphrase_under_the_id_of_a_profile_or_credential_is_not_used() {
    let (mut document, own_key) = document_and_profile();
    document.credentials.push(SharedCredential {
        id: "c".into(),
        kind: CredentialKind::Key,
        key_path: "/keys/id".into(),
        ..Default::default()
    });
    let mut stored = document.profiles[0].clone();
    stored.settings.credential = Some("c".into());
    let shared_key = document.resolve(&stored);

    for (profile, owner) in [(&own_key, own_key.id.as_str()), (&shared_key, "c")] {
        let mut questions = Questions::new(InMemorySecretStore::default());
        questions
            .store()
            .set(owner, SecretKind::Passphrase, "elsewhere")
            .unwrap();
        questions.register("t", Launch::new(&document, profile, "root"));
        let question =
            ask(questions.receive(&request("t", "Enter passphrase for key '/keys/id': ")));
        assert_eq!(question.prefill, None);
        assert!(offers_remember(&question));

        questions.remember(&question, "typed");
        let (key, kind) = passphrase_slot("/keys/id");
        let saved = questions.store().get(&key, kind).unwrap();
        assert_eq!(saved.as_deref().map(String::as_str), Some("typed"));
    }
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
fn a_request_to_touch_the_security_key_is_shown() {
    let (document, profile) = document_and_profile();
    let mut questions = Questions::new(InMemorySecretStore::default());
    questions.register("t", Launch::new(&document, &profile, "root"));
    // As OpenSSH 9.6 gives it to the askpass program.
    let mut touch = request(
        "t",
        "Confirm user presence for key ED25519-SK SHA256:78+Susu2PAWN5",
    );
    touch.kind = "none".into();
    let question = ask(questions.receive(&touch));
    assert_eq!(
        question.prompt,
        SshPrompt::SecurityKeyTouch {
            key_type: "ED25519-SK".into(),
            fingerprint: "SHA256:78+Susu2PAWN5".into(),
        }
    );
    assert_eq!(question.profile_name, profile.name);
    assert_eq!((question.prefill, question.remember), (None, None));
}

#[test]
fn any_other_notice_is_acknowledged_without_the_user() {
    let mut questions = Questions::new(InMemorySecretStore::default());
    let mut notice = request("t", "User presence confirmed");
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

fn typed(line: &str) -> TypedSsh {
    let tokens: Vec<String> = line.split_whitespace().map(str::to_string).collect();
    crate::profiles::typed::parse_typed_ssh(line, &tokens).unwrap()
}

fn stored(document: &mut ProfilesDocument, name: &str, host: &str, user: &str) -> String {
    let mut profile = Profile {
        name: name.into(),
        ..Default::default()
    };
    profile.settings.host = Some(host.into());
    profile.settings.user = Some(user.into());
    document.write_profile(profile)
}

fn no_env(_: &str) -> Option<String> {
    None
}

#[test]
fn a_typed_ssh_finds_the_password_of_the_one_profile_it_matches() {
    let mut document = ProfilesDocument::default();
    let id = stored(&mut document, "web", "Web.lan", "deploy");
    stored(&mut document, "db", "db.lan", "deploy");
    assert_eq!(
        typed_password_slot(&document, &typed("ssh deploy@web.lan"), no_env),
        Some(TypedPassword {
            slot: (id.clone(), SecretKind::Password),
            host: "Web.lan".into(),
        })
    );
    assert_eq!(
        typed_password_slot(&document, &typed("ssh -l deploy -p 22 web.lan"), no_env)
            .map(|found| found.slot),
        Some((id, SecretKind::Password))
    );
}

#[test]
fn a_typed_ssh_gets_no_password_from_another_user_port_or_host() {
    let mut document = ProfilesDocument::default();
    stored(&mut document, "web", "web.lan", "deploy");
    for line in [
        "ssh root@web.lan",
        "ssh -p 2222 deploy@web.lan",
        "ssh deploy@web2.lan",
        "ssh web.lan",
    ] {
        assert_eq!(
            typed_password_slot(&document, &typed(line), no_env),
            None,
            "{line}"
        );
    }
}

#[test]
fn a_typed_ssh_that_matches_two_profiles_gets_no_password() {
    let mut document = ProfilesDocument::default();
    stored(&mut document, "web", "web.lan", "deploy");
    stored(&mut document, "web again", "web.lan", "deploy");
    assert_eq!(
        typed_password_slot(&document, &typed("ssh deploy@web.lan"), no_env),
        None
    );
}

#[test]
fn a_typed_ssh_gets_no_password_of_a_profile_that_logs_in_with_a_key() {
    let mut document = ProfilesDocument::default();
    let id = stored(&mut document, "web", "web.lan", "deploy");
    let mut profile = document.profile(&id).unwrap().clone();
    profile.settings.auth = Some(crate::profiles::settings::AuthMethod::PublicKey);
    document.write_profile(profile);
    assert_eq!(
        typed_password_slot(&document, &typed("ssh deploy@web.lan"), no_env),
        None
    );
}

#[test]
fn a_typed_ssh_finds_the_shared_password_of_its_profile() {
    let mut document = ProfilesDocument::default();
    document.credentials.push(SharedCredential {
        id: "cred".into(),
        label: "ops".into(),
        username: "ops".into(),
        kind: CredentialKind::Password,
        ..Default::default()
    });
    let id = stored(&mut document, "web", "web.lan", "root");
    let mut profile = document.profile(&id).unwrap().clone();
    profile.settings.credential = Some("cred".into());
    document.write_profile(profile);
    assert_eq!(
        typed_password_slot(&document, &typed("ssh ops@web.lan"), no_env).map(|found| found.slot),
        Some(("cred".into(), SecretKind::OneKeyPassword))
    );
    assert_eq!(
        typed_password_slot(&document, &typed("ssh root@web.lan"), no_env),
        None
    );
}

#[test]
fn a_key_is_named_as_ssh_names_it_in_its_question() {
    let home = Path::new("/home/me");
    for (key, path) in [
        ("/keys/id", "/keys/id"),
        ("file:///keys/id", "/keys/id"),
        ("~/.ssh/id", "/home/me/.ssh/id"),
        ("~//.ssh/id", "/home/me/.ssh/id"),
        ("keys/id", "keys/id"),
        ("./keys/id", "./keys/id"),
        ("%d/.ssh/id", "%d/.ssh/id"),
    ] {
        assert_eq!(path_in_question(key, Some(home)), path, "{key}");
    }
    assert_eq!(path_in_question("~/.ssh/id", None), "~/.ssh/id");
}

#[test]
fn a_password_is_that_of_the_user_ssh_asks_it_for_where_the_command_names_none() {
    let document = ProfilesDocument::default();
    let profile = document.resolve(&typed("ssh -p 2222 web.lan").profile());
    let slot = |user: &str| (format!("ssh@web.lan:2222/{user}"), SecretKind::Password);
    for question in ["me@web.lan's password: ", "(me@web.lan) Password: "] {
        let mut questions = Questions::new(InMemorySecretStore::default());
        for (user, password) in [("root", "root's"), ("me", "mine")] {
            let (id, kind) = slot(user);
            questions.store().set(&id, kind, password).unwrap();
        }
        questions.register(
            "t",
            Launch::new(&document, &profile, &profile.settings.user),
        );
        assert_eq!(
            questions.receive(&request("t", question)),
            Outcome::Reply(AskpassReply::Answer("mine".into())),
            "{question}"
        );
        let again = ask(questions.receive(&request("t", question)));
        assert_eq!(again.remember, Some(slot("me")), "{question}");
        // Whose password this is cannot be told: none is offered, and none is kept.
        let unnamed = ask(questions.receive(&request("t", "Password: ")));
        assert_eq!((unnamed.prefill, unnamed.remember), (None, None));
    }
}
