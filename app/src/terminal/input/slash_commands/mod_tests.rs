use super::{
    TuiSlashCommand, slash_command_is_submitted_as_prompt, slash_command_is_supported_in_tui,
};
use crate::search::slash_command_menu::static_commands::commands;

/// The centralized classifier must mark only the prompt-submitting commands (/compact, /plan,
/// /orchestrate) as "submitted as a prompt". Every other slash command emits an immediate action
/// and must be treated as "run now" by the prompt-queue gate and the shared-session viewer path.
#[test]
fn slash_command_is_submitted_as_prompt_only_for_prompt_commands() {
    // Prompt-submitting commands reiterate their text into the conversation.
    assert!(slash_command_is_submitted_as_prompt(&commands::INIT));
    assert!(slash_command_is_submitted_as_prompt(&commands::COMPACT));
    assert!(slash_command_is_submitted_as_prompt(&commands::PLAN));

    // Action-emitting commands run immediately and are never queued / forwarded as prompts.
    assert!(!slash_command_is_submitted_as_prompt(&commands::FORK));
    assert!(!slash_command_is_submitted_as_prompt(
        &commands::FORK_AND_COMPACT
    ));
    assert!(!slash_command_is_submitted_as_prompt(&commands::FORK_FROM));
    assert!(!slash_command_is_submitted_as_prompt(
        &commands::COMPACT_AND
    ));
    assert!(!slash_command_is_submitted_as_prompt(&commands::MODEL));
    assert!(!slash_command_is_submitted_as_prompt(&commands::REWIND));
    assert!(!slash_command_is_submitted_as_prompt(
        &commands::CONVERSATIONS
    ));
    assert!(!slash_command_is_submitted_as_prompt(&commands::QUEUE));
}

#[test]
fn tui_supports_the_selected_low_effort_commands_but_not_gui_only_commands() {
    for (command, expected) in [
        (&*commands::AGENT, TuiSlashCommand::Agent),
        (&*commands::NEW, TuiSlashCommand::New),
        (&*commands::COMPACT, TuiSlashCommand::Compact),
        (&*commands::PLAN, TuiSlashCommand::Plan),
        (
            &*commands::CREATE_NEW_PROJECT,
            TuiSlashCommand::CreateNewProject,
        ),
        (
            &commands::EXPORT_TO_CLIPBOARD,
            TuiSlashCommand::ExportToClipboard,
        ),
        (&*commands::EXPORT_TO_FILE, TuiSlashCommand::ExportToFile),
    ] {
        assert_eq!(
            TuiSlashCommand::from_static_command(command),
            Some(expected),
            "{} should map to its TUI command",
            command.name
        );
        assert!(
            slash_command_is_supported_in_tui(command),
            "{} should be supported in TUI",
            command.name
        );
    }

    for command in [&*commands::FORK, &*commands::MODEL] {
        assert_eq!(TuiSlashCommand::from_static_command(command), None);
        assert!(!slash_command_is_supported_in_tui(command));
    }
}
