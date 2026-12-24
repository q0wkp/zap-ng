// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn removal_command_quotes_each_directory() {
    assert_eq!(
        removal_command(&[".zap", "Library/Application Support/dev.zap.Zap"]),
        r#"rm -rf -- "$HOME/.zap" "$HOME/Library/Application Support/dev.zap.Zap""#
    );
}

#[test]
fn zaps_settings_are_offered_again_only_once_modified_after_the_import() {
    assert!(settings_changed(1_000, Some(1_001)));
    assert!(!settings_changed(1_000, Some(1_000)));
    assert!(!settings_changed(1_000, Some(999)));
    // Zap has no settings file: nothing to import.
    assert!(!settings_changed(1_000, None));
}

#[test]
fn an_import_of_the_settings_alone_is_told_from_a_full_one() {
    assert!(is_settings_update(
        r#"{"only_settings":true,"settings_routes":[]}"#
    ));
    assert!(!is_settings_update(
        r#"{"settings_routes":[],"skip_secrets":[]}"#
    ));
    assert!(!is_settings_update("not json"));
}

#[test]
fn an_answer_about_zaps_sync_is_kept_and_read_back_as_given() {
    for choice in [SyncChoice::Copy, SyncChoice::Rename, SyncChoice::Leave] {
        assert_eq!(kept_sync_choice(sync_choice_to_keep(choice)), Some(choice));
    }
}

#[test]
fn nothing_is_kept_about_zaps_sync_until_an_answer_is() {
    assert_eq!(kept_sync_choice(ZapImportSyncedGist::default()), None);
    // Zap had no sync: there was no question to answer.
    assert_eq!(
        sync_choice_to_keep(SyncChoice::NoSync),
        ZapImportSyncedGist::Ask
    );
}

#[test]
fn the_question_about_zaps_sync_ends_with_the_button_that_answers_nothing() {
    let dialog = sync_dialog();
    // Three answers, then "Later": the last button is the one that keeps no answer.
    assert_eq!(dialog.button_data.len(), 4);
    assert_eq!(
        dialog.button_data[3].title,
        crate::t!("zap-import-offer-later")
    );
}
