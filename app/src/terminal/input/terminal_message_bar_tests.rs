// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

const HINTS: [Hint; 5] = [
    Hint::NewConversation,
    Hint::PlanWithAgent,
    Hint::ContinueConversation,
    Hint::NewAgentConversation,
    Hint::AgentForNewConversation,
];

fn blocks(others: usize) -> Attached {
    Attached::Blocks {
        command: "make test".to_owned(),
        others,
    }
}

/// One test for both languages: the process has one language at a time.
#[test]
fn a_hint_names_what_is_attached_in_the_language_of_the_interface() {
    crate::i18n::init(Some("en"));
    crate::i18n::set_locale("en");
    let hint = Hint::NewAgentConversation;
    assert_eq!(hint.text(Attached::Nothing), " new /agent conversation");
    assert_eq!(
        hint.text(blocks(0)),
        " new /agent conversation with `make test` attached"
    );
    assert_eq!(
        hint.text(blocks(1)),
        " new /agent conversation with `make test` and 1 other command attached"
    );
    assert_eq!(
        hint.text(blocks(2)),
        " new /agent conversation with `make test` and 2 other commands attached"
    );
    assert_eq!(
        hint.text(Attached::TextSelection),
        " new /agent conversation with text selection attached"
    );
    let english: Vec<String> = HINTS.map(|hint| hint.text(Attached::Nothing)).to_vec();

    crate::i18n::set_locale("zh-CN");
    assert_eq!(hint.text(Attached::Nothing), " 新建 /agent 对话");
    assert_eq!(hint.text(blocks(0)), " 新建 /agent 对话，附带 `make test`");
    assert_eq!(
        hint.text(blocks(2)),
        " 新建 /agent 对话，附带 `make test` 和另外 2 条命令"
    );
    assert_eq!(
        hint.text(Attached::TextSelection),
        " 新建 /agent 对话，附带所选文本"
    );
    // No hint keeps a part in English.
    for (hint, english) in HINTS.into_iter().zip(english) {
        let plain = hint.text(Attached::Nothing);
        assert_ne!(plain, english, "{hint:?} is not translated");
        for attached in [blocks(0), blocks(1), blocks(2), Attached::TextSelection] {
            let text = hint.text(attached);
            assert!(
                text.starts_with(&plain) && !text.contains("with") && !text.contains("attached"),
                "{hint:?} is left in English in part: {text}"
            );
        }
    }
    crate::i18n::set_locale("en");
}
