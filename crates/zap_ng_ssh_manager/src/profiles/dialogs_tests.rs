// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::secrets::SecretKind;

fn question(prompt: SshPrompt) -> Question {
    Question {
        id: 1,
        token: "t".into(),
        profile_name: "web".into(),
        prompt,
        prefill: None,
        remember: None,
    }
}

fn host_key() -> SshPrompt {
    SshPrompt::HostKey {
        host: "web.lan".into(),
        key_type: "ED25519".into(),
        fingerprint: "SHA256:abc".into(),
    }
}

fn password() -> SshPrompt {
    SshPrompt::Password {
        user: "root".into(),
        host: "web.lan".into(),
    }
}

fn other(text: &str) -> SshPrompt {
    SshPrompt::Other { text: text.into() }
}

fn answered(reply: &str) -> PromptAnswer {
    PromptAnswer {
        reply: Some(reply.into()),
        remember: false,
        forget_host_key: false,
    }
}

#[test]
fn each_question_has_the_field_it_needs() {
    assert_eq!(prompt_input(&host_key()), PromptInput::None);
    assert_eq!(
        prompt_input(&SshPrompt::Confirm { text: "ok?".into() }),
        PromptInput::None
    );
    assert_eq!(prompt_input(&password()), PromptInput::Masked);
    assert_eq!(
        prompt_input(&SshPrompt::Passphrase { key: "/k".into() }),
        PromptInput::Masked
    );
    assert_eq!(
        prompt_input(&other("Verification code: ")),
        PromptInput::Masked
    );
    assert_eq!(prompt_input(&other("Password: ")), PromptInput::Masked);
    assert_eq!(prompt_input(&other("Something: ")), PromptInput::Masked);
    assert_eq!(prompt_input(&other("Username: ")), PromptInput::Plain);
    assert_eq!(prompt_input(&other("login: ")), PromptInput::Plain);
    assert_eq!(
        prompt_input(&other("Password for username root: ")),
        PromptInput::Masked
    );
}

#[test]
fn the_host_key_buttons_answer_as_ssh_expects() {
    let question = question(host_key());
    assert_eq!(
        prompt_answer(&question, &PromptChoice::AcceptAndRemember, false),
        answered("yes")
    );
    assert_eq!(
        prompt_answer(&question, &PromptChoice::AcceptOnce, false),
        PromptAnswer {
            forget_host_key: true,
            ..answered("yes")
        }
    );
    assert_eq!(
        prompt_answer(&question, &PromptChoice::Decline, false).reply,
        None
    );
}

#[test]
fn a_confirmation_answers_yes_or_declines() {
    let question = question(SshPrompt::Confirm { text: "ok?".into() });
    assert_eq!(
        prompt_answer(&question, &PromptChoice::Yes, true),
        answered("yes")
    );
    assert_eq!(
        prompt_answer(&question, &PromptChoice::Decline, true).reply,
        None
    );
    // It has no host key to forget.
    assert!(!prompt_answer(&question, &PromptChoice::AcceptOnce, false).forget_host_key);
}

#[test]
fn a_typed_answer_is_remembered_only_when_ticked_and_offered() {
    let mut asked = question(password());
    let typed = PromptChoice::Submit("secret".into());
    // Nowhere to save it: the box is not shown, and a stale tick saves nothing.
    assert!(!offers_remember(&asked));
    assert_eq!(prompt_answer(&asked, &typed, true), answered("secret"));

    asked.remember = Some(("id".into(), SecretKind::Password));
    assert!(offers_remember(&asked));
    assert_eq!(prompt_answer(&asked, &typed, false), answered("secret"));
    assert_eq!(
        prompt_answer(&asked, &typed, true),
        PromptAnswer {
            remember: true,
            ..answered("secret")
        }
    );
    // An empty answer is still an answer.
    assert_eq!(
        prompt_answer(&asked, &PromptChoice::Submit(String::new()), false),
        answered("")
    );
    assert_eq!(
        prompt_answer(&asked, &PromptChoice::Decline, true).reply,
        None
    );
}

#[test]
#[expect(
    clippy::assertions_on_constants,
    reason = "Keep the default setting covered by the unit test."
)]
fn the_remember_box_starts_unticked() {
    assert!(!REMEMBER_BY_DEFAULT);
}

#[test]
fn buttons_a_dialog_does_not_have_decline() {
    assert_eq!(
        prompt_answer(
            &question(host_key()),
            &PromptChoice::Submit("x".into()),
            false
        )
        .reply,
        None
    );
    assert_eq!(
        prompt_answer(&question(password()), &PromptChoice::Yes, false).reply,
        None
    );
}

#[test]
fn a_prefilled_question_follows_a_rejected_secret() {
    let mut asked = question(password());
    assert!(!saved_secret_was_rejected(&asked));
    asked.prefill = Some("old".into());
    assert!(saved_secret_was_rejected(&asked));
}

#[test]
fn links_end_before_the_sentence_does() {
    assert_eq!(
        links_in(
            "Open https://login.example.com/device?code=AB-12, then press Enter (see http://help.example.com/a)."
        ),
        vec![
            "https://login.example.com/device?code=AB-12".to_string(),
            "http://help.example.com/a".to_string()
        ]
    );
    assert!(links_in("Verification code: ").is_empty());
    assert!(links_in("see https://.").is_empty());
}

fn changed() -> ChangedHostKey {
    ChangedHostKey {
        host: "web.lan".into(),
        key_type: "ED25519".into(),
        fingerprint: "SHA256:abc".into(),
        known_hosts_file: "/home/me/.ssh/known_hosts".into(),
        line: 3,
    }
}

#[test]
fn accepting_a_changed_key_forgets_the_known_one_and_answers_for_the_new() {
    use ChangedHostKeyChoice::*;
    assert!(AcceptAndRemember.forgets_known_key());
    assert!(AcceptOnce.forgets_known_key());
    assert!(!Disconnect.forgets_known_key());
    assert_eq!(
        AcceptAndRemember.answer_for_new_key(),
        Some(PromptChoice::AcceptAndRemember)
    );
    assert_eq!(
        AcceptOnce.answer_for_new_key(),
        Some(PromptChoice::AcceptOnce)
    );
    assert_eq!(Disconnect.answer_for_new_key(), None);
}

#[test]
fn only_the_question_about_the_accepted_key_is_answered_for_the_user() {
    assert!(asks_about_accepted_key(&changed(), &host_key()));
    // ssh may name the host by its address this time.
    assert!(asks_about_accepted_key(
        &changed(),
        &SshPrompt::HostKey {
            host: "10.0.0.7".into(),
            key_type: "ED25519".into(),
            fingerprint: "SHA256:abc".into(),
        }
    ));
    assert!(!asks_about_accepted_key(
        &changed(),
        &SshPrompt::HostKey {
            host: "web.lan".into(),
            key_type: "ED25519".into(),
            fingerprint: "SHA256:other".into(),
        }
    ));
    assert!(!asks_about_accepted_key(&changed(), &password()));
}
