// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What the conversation shows of files Claude Code and Codex changed, against an edit of ZapNG's
//! own agent, which waits for the user, and the permission an agent asks for after its turn, in
//! English and in Simplified Chinese. The scripted agents report their edits as the real adapters
//! do. Each state is photographed where the test runs on a real display (see
//! [`super::permission_card`]).

use warp::integration_testing::external_edit::{
    name_position_id, open_files, open_files_in_own_editor, own_edit_count, reopen_conversation,
    row_position_id, shown_edits,
};
use warp::integration_testing::ssh_profiles::{resize_window, start_in_simplified_chinese};

use super::permission_card::{
    assert_no_question, assert_told, press, right_click_below_the_input, wait_for_question,
};
use super::*;

/// The words of the rows, in one language.
#[derive(Clone, Copy)]
struct Words {
    /// Begins the names of the pictures.
    tag: &'static str,
    edited: &'static str,
    created: &'static str,
    deleted: &'static str,
    moved: &'static str,
    failed: &'static str,
    cancelled: &'static str,
    auto_approve_item: &'static str,
}

const ENGLISH: Words = Words {
    tag: "en",
    edited: "Edited",
    created: "Created",
    deleted: "Deleted",
    moved: "Moved",
    failed: "Couldn't edit",
    cancelled: "Edit cancelled",
    auto_approve_item: "Auto-approve for this session",
};

const CHINESE: Words = Words {
    tag: "zh-cn",
    edited: "已修改",
    created: "已创建",
    deleted: "已删除",
    moved: "已移动",
    failed: "修改失败",
    cancelled: "已取消修改",
    auto_approve_item: "本会话自动批准",
};

type Row = (&'static str, &'static str, bool);

impl Words {
    /// The rows of Claude Code's turn: what each says, its file, and whether it shows changes.
    fn claude_rows(self) -> Vec<Row> {
        vec![
            (self.edited, "greeting.rs", true),
            (self.created, "notes.md", true),
            (self.edited, "big.lock", false),
            (self.failed, "missing.rs", false),
            (self.cancelled, "secret.rs", false),
        ]
    }

    fn codex_rows(self) -> Vec<Row> {
        // The call holds edits of one kind together, so this is not quite the patch's order.
        vec![
            (self.deleted, "gone.rs", true),
            (self.edited, "main.rs", true),
            (self.moved, "after.rs", true),
            (self.moved, "renamed.rs", false),
            (self.created, "added.rs", true),
        ]
    }
}

/// Waits until the rows of third-party edits are exactly `expected`, with nothing that waits for
/// the user among them.
fn assert_rows(expected: Vec<Row>, own_edits: usize) -> TestStep {
    TestStep::new(&format!("The rows are {expected:?}"))
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("the rows say what was done", move |app, window_id| {
            let shown = shown_edits(app, window_id);
            let is_expected = shown.len() == expected.len()
                && shown.iter().zip(&expected).all(|(row, expected)| {
                    (row.status.as_str(), row.file.as_str(), row.is_expanded) == *expected
                });
            async_assert!(is_expected, "the rows are {shown:?}")
        })
        .add_named_assertion("only ZapNG's own edits wait", move |app, window_id| {
            let count = own_edit_count(app, window_id);
            async_assert!(
                count == own_edits,
                "{count} edits wait instead of {own_edits}"
            )
        })
}

fn shot(words: Words, name: &str) -> TestStep {
    TestStep::new(&format!("Photograph {name}"))
        .with_take_screenshot(format!("file-edits-{}-{name}.png", words.tag))
        .set_post_step_pause(Duration::from_secs(1))
}

fn file_edits(words: Words) -> Builder {
    let sandbox = AcpSandbox::editing();
    let claude = sandbox.claude_log();
    let project = sandbox.dir.clone();
    // ZapNG's own agent edits a file only once the user accepts, so its row keeps waiting.
    let fake = start_fake_model(move |body| {
        if !is_agent_request(body) || body_contains(body, "call_fake_tool") {
            return plain_reply(body);
        }
        let path = project
            .lock()
            .unwrap()
            .as_ref()
            .expect("setup ran")
            .join("project/greeting.rs");
        let arguments = json!({
            "summary": "Greet somebody else",
            "operations": [{
                "op": "edit",
                "file_path": path.display().to_string(),
                "search": "    let name = \"ACP\";",
                "replace": "    let name = \"world\";",
            }],
        });
        sse_tool_call_with("apply_file_diffs", &arguments.to_string())
    });
    let both = [words.claude_rows(), words.codex_rows()].concat();
    let restored: Vec<Row> = [both.clone(), both.clone()].concat();
    harness_builder(sandbox, &fake)
        .with_timeout(Duration::from_secs(4 * 60))
        .with_step(resize_window(1100., 1150.))
        .with_step(enter_agent_view())
        .with_step(choose_agent_from_footer(TestHarness::Claude))
        .with_step(submit_prompt("edit the files"))
        .with_step(
            TestStep::new("Wait for the last edit's question")
                .set_timeout(Duration::from_secs(60))
                .add_named_assertion("the card is shown", |app, window_id| {
                    let question = warp::integration_testing::external_question::shown_question(
                        app, window_id,
                    );
                    async_assert!(question.is_some(), "no question is open")
                }),
        )
        .with_step(press(&["2"]))
        .with_step(assert_told(claude, [("claude-refused", "reject")]))
        .with_step(wait_for_last_exchange_text(
            "All edits are done",
            Duration::from_secs(30),
        ))
        .with_step(assert_rows(words.claude_rows(), 0))
        .with_step(shot(words, "01-claude"))
        // A row folds and unfolds.
        .with_step(click_row("notes.md"))
        .with_step(assert_expanded("notes.md", false))
        .with_step(shot(words, "02-claude-folded"))
        .with_step(click_row("notes.md"))
        .with_step(assert_expanded("notes.md", true))
        // Codex goes on in the same conversation.
        .with_step(choose_agent_from_footer(TestHarness::Codex))
        .with_step(submit_prompt("now edit the others"))
        .with_step(wait_for_question("Edit files", 2, "Yes", "No"))
        .with_step(shot(words, "03-codex-asks"))
        .with_step(press(&["1"]))
        .with_step(wait_for_last_exchange_text(
            "All edits are done",
            Duration::from_secs(30),
        ))
        .with_step(assert_rows(both.clone(), 0))
        .with_step(shot(words, "04-codex"))
        // ZapNG's own agent still asks before it writes.
        .with_step(choose_agent_from_footer(TestHarness::ZapNG))
        .with_step(submit_prompt("greet somebody else"))
        .with_step(assert_rows(both.clone(), 1))
        .with_step(shot(words, "05-own-agent"))
        .with_step(press(&["ctrl-c"]))
        // The same conversation, opened again, below what the terminal already shows of it.
        .with_step(
            TestStep::new("Open the conversation again")
                .with_action(|app, window_id, _| reopen_conversation(app, window_id)),
        )
        .with_step(assert_rows(restored, 2))
        .with_step(shot(words, "06-restored"))
        // A file's name opens the file.
        .with_step(
            TestStep::new("Open files in ZapNG")
                .with_action(|app, _, _| open_files_in_own_editor(app)),
        )
        .with_step(
            TestStep::new("Click a file's name").with_click_on_saved_position_fn(
                |app, window_id| name_position_id(app, window_id, "main.rs"),
            ),
        )
        .with_step(
            TestStep::new("The file is open")
                .set_timeout(Duration::from_secs(20))
                .add_named_assertion("an editor shows the file", |app, window_id| {
                    let files = open_files(app, window_id);
                    async_assert!(files.contains(&"main.rs".to_owned()), "open: {files:?}")
                }),
        )
        .with_step(shot(words, "07-opened"))
}

fn click_row(file: &'static str) -> TestStep {
    TestStep::new(&format!("Click the row of {file}"))
        .with_click_on_saved_position_fn(move |app, window_id| {
            row_position_id(app, window_id, file)
        })
        .set_post_step_pause(Duration::from_millis(500))
}

fn assert_expanded(file: &'static str, expected: bool) -> TestStep {
    TestStep::new(&format!("{file} shows its changes: {expected}")).add_named_assertion(
        "whether the changes are shown",
        move |app, window_id| {
            let rows = shown_edits(app, window_id);
            async_assert!(
                rows.iter()
                    .any(|row| row.file == file && row.is_expanded == expected),
                "the rows are {rows:?}"
            )
        },
    )
}

/// Questions asked after the end of a turn: answered on the card, refused with Ctrl-C, answered by
/// auto-approve, and one that auto-approve leaves to the user.
fn late_question(words: Words) -> Builder {
    let shot = |name| shot(words, name);
    let switch_auto_approve = || {
        TestStep::new("Click Auto-approve for this session in the menu")
            .with_click_on_saved_position(words.auto_approve_item)
            .set_post_step_pause(Duration::from_millis(500))
    };
    let wait = || wait_for_question("Finish the work", 2, "Allow once", "Reject");
    let sandbox = AcpSandbox::editing();
    let log = sandbox.claude_log();
    let fake = start_fake_model(plain_reply);
    harness_builder(sandbox, &fake)
        .with_timeout(Duration::from_secs(4 * 60))
        .with_step(resize_window(1100., 850.))
        .with_step(enter_agent_view())
        .with_step(choose_agent_from_footer(TestHarness::Claude))
        .with_step(submit_prompt("work in the background"))
        .with_step(wait_for_last_exchange_text(
            "Started it in the background",
            Duration::from_secs(60),
        ))
        .with_step(assert_no_question())
        .with_step(wait())
        .with_step(shot("08-late-question"))
        .with_step(press(&["enter"]))
        .with_step(assert_told(log.clone(), [("late-1", "allow-once")]))
        .with_step(wait_for_conversation_text("Ran touch report.txt"))
        .with_step(assert_no_question())
        .with_step(shot("09-late-answered"))
        .with_step(submit_prompt("work in the background again"))
        .with_step(wait())
        .with_step(press(&["ctrl-c"]))
        .with_step(assert_told(
            log.clone(),
            [("late-1", "allow-once"), ("late-2", "reject-once")],
        ))
        .with_step(assert_no_question())
        .with_step(right_click_below_the_input())
        .with_step(switch_auto_approve())
        .with_step(submit_prompt("work in the background for me"))
        .with_step(assert_told(
            log.clone(),
            [
                ("late-1", "allow-once"),
                ("late-2", "reject-once"),
                ("late-3", "allow-once"),
            ],
        ))
        .with_step(assert_no_question())
        // The command ask list holds under auto-approve.
        .with_step(submit_prompt("remove it in the background"))
        .with_step(wait())
        .with_step(shot("10-late-ask-list"))
        .with_step(press(&["2"]))
        .with_step(assert_told(
            log,
            [
                ("late-1", "allow-once"),
                ("late-2", "reject-once"),
                ("late-3", "allow-once"),
                ("late-4", "reject-once"),
            ],
        ))
}

pub fn test_agent_file_edits() -> Builder {
    file_edits(ENGLISH)
}

pub fn test_agent_file_edits_zh_cn() -> Builder {
    // Before the builder, which would load the English texts: the first language loaded stays.
    start_in_simplified_chinese();
    file_edits(CHINESE)
}

pub fn test_agent_late_question() -> Builder {
    late_question(ENGLISH)
}

pub fn test_agent_late_question_zh_cn() -> Builder {
    start_in_simplified_chinese();
    late_question(CHINESE)
}
