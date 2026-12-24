// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::str::FromStr;

use warp_util::path::EscapeChar;
use warpui::App;
use warpui::platform::WindowStyle;

use super::*;
use crate::editor::Event as EditorEvent;
use crate::test_util::terminal::initialize_app_for_terminal_view;

fn open_page(app: &mut App) -> ViewHandle<CommandPermissionsPageView> {
    initialize_app_for_terminal_view(app);
    app.add_window(WindowStyle::NotStealFocus, CommandPermissionsPageView::new)
        .1
}

/// The entries the page shows for `list`.
fn shown(app: &App, page: &ViewHandle<CommandPermissionsPageView>, list: List) -> Vec<String> {
    page.read(app, |page, _| {
        page.lists
            .iter()
            .find(|state| state.list == list)
            .unwrap()
            .entries
            .iter()
            .map(|state| state.entry.to_string())
            .collect()
    })
}

/// Types `text` into the field of `list` and presses Enter.
fn type_entry(
    app: &mut App,
    page: &ViewHandle<CommandPermissionsPageView>,
    list: List,
    text: &str,
) {
    let editor = page.read(app, |page, app| {
        let state = page.lists.iter().find(|state| state.list == list).unwrap();
        state.input.as_ref(app).editor().clone()
    });
    editor.update(app, |editor, ctx| {
        editor.set_buffer_text(text, ctx);
        ctx.emit(EditorEvent::Enter);
    });
}

fn click(
    app: &mut App,
    page: &ViewHandle<CommandPermissionsPageView>,
    action: CommandPermissionsPageAction,
) {
    page.update(app, |page, ctx| page.handle_action(&action, ctx));
}

fn entry(pattern: &str) -> AgentModeCommandExecutionPredicate {
    AgentModeCommandExecutionPredicate::new_regex(pattern).unwrap()
}

#[test]
fn an_entry_is_added_to_its_own_list_and_removed_again() {
    App::test((), |mut app| async move {
        let page = open_page(&mut app);
        for list in List::ALL {
            let before = List::ALL.map(|list| shown(&app, &page, list));
            type_entry(&mut app, &page, list, "make deploy.*");
            for (other, before) in List::ALL.into_iter().zip(&before) {
                let mut expected = before.clone();
                if other == list {
                    expected.push("make deploy.*".to_owned());
                }
                assert_eq!(shown(&app, &page, other), expected, "{other:?} of {list:?}");
            }

            // The same entry again changes nothing.
            type_entry(&mut app, &page, list, "make deploy.*");
            assert_eq!(
                shown(&app, &page, list).len(),
                before[list as usize].len() + 1
            );

            click(
                &mut app,
                &page,
                CommandPermissionsPageAction::Remove(list, entry("make deploy.*")),
            );
            assert_eq!(List::ALL.map(|list| shown(&app, &page, list)), before);
        }
    });
}

#[test]
fn an_invalid_regular_expression_is_not_added() {
    App::test((), |mut app| async move {
        let page = open_page(&mut app);
        for list in List::ALL {
            let before = shown(&app, &page, list);
            type_entry(&mut app, &page, list, "make (");
            assert_eq!(shown(&app, &page, list), before);
        }
    });
}

#[test]
fn the_page_shows_what_the_permission_check_uses() {
    App::test((), |mut app| async move {
        let page = open_page(&mut app);
        type_entry(&mut app, &page, List::Allow, "make test");
        type_entry(&mut app, &page, List::Ask, "make deploy");
        type_entry(&mut app, &page, List::Deny, "make wipe");
        let (allowed, asked) = app.read(|app| {
            let permissions = BlocklistAIPermissions::as_ref(app);
            (
                permissions.get_execute_commands_allowlist(app, None),
                permissions.get_execute_commands_denylist(app, None),
            )
        });
        let as_text = |entries: Vec<AgentModeCommandExecutionPredicate>| {
            entries.iter().map(ToString::to_string).collect::<Vec<_>>()
        };
        let (allowed, asked) = (as_text(allowed), as_text(asked));
        assert!(allowed.contains(&"make test".to_owned()));
        assert!(asked.contains(&"make deploy".to_owned()));
        assert_eq!(shown(&app, &page, List::Allow), allowed);
        assert_eq!(shown(&app, &page, List::Ask), asked);
        assert!(app.read(|app| command_blacklist::is_blacklisted(
            "sudo make wipe",
            EscapeChar::Backslash,
            app
        )));
    });
}

#[test]
fn a_shipped_deny_entry_can_be_removed() {
    App::test((), |mut app| async move {
        let page = open_page(&mut app);
        let is_denied = |app: &App| {
            app.read(|app| {
                command_blacklist::is_blacklisted("mkfs.ext4 disk.img", EscapeChar::Backslash, app)
            })
        };
        assert!(is_denied(&app));
        let shipped = command_blacklist::SHIPPED_BLACKLIST
            .iter()
            .find(|entry| entry.matches("mkfs.ext4 disk.img"))
            .unwrap()
            .clone();
        click(
            &mut app,
            &page,
            CommandPermissionsPageAction::Remove(List::Deny, shipped),
        );
        assert!(!is_denied(&app));
        assert_eq!(
            shown(&app, &page, List::Deny).len(),
            command_blacklist::SHIPPED_BLACKLIST.len() - 1
        );
    });
}

/// The option belongs to one entry, a shipped one or the user's, and is off again once the entry
/// was deleted and added anew.
#[test]
fn an_entry_of_the_deny_list_is_allowed_in_a_sandbox_and_loses_the_option_with_its_removal() {
    App::test((), |mut app| async move {
        let page = open_page(&mut app);
        type_entry(&mut app, &page, List::Deny, "make wipe");
        let allowed = |app: &App| {
            app.read(|app| {
                AISettings::as_ref(app)
                    .agent_command_blacklist
                    .iter()
                    .filter(|entry| command_blacklist::is_allowed_in_sandbox(entry, app))
                    .cloned()
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(allowed(&app), []);

        let shipped = command_blacklist::SHIPPED_BLACKLIST[0].clone();
        for entry in [&shipped, &entry("make wipe")] {
            let toggle = CommandPermissionsPageAction::ToggleAllowedInSandbox(entry.clone());
            click(&mut app, &page, toggle.clone());
            assert_eq!(allowed(&app), std::slice::from_ref(entry));
            click(&mut app, &page, toggle);
            assert_eq!(allowed(&app), []);
        }

        let before = shown(&app, &page, List::Deny);
        click(
            &mut app,
            &page,
            CommandPermissionsPageAction::ToggleAllowedInSandbox(entry("make wipe")),
        );
        assert_eq!(shown(&app, &page, List::Deny), before);
        click(
            &mut app,
            &page,
            CommandPermissionsPageAction::Remove(List::Deny, entry("make wipe")),
        );
        type_entry(&mut app, &page, List::Deny, "make wipe");
        assert_eq!(shown(&app, &page, List::Deny), before);
        assert_eq!(allowed(&app), []);
    });
}

#[test]
fn the_switch_turns_the_auto_approve_bypass_on_and_off() {
    App::test((), |mut app| async move {
        let page = open_page(&mut app);
        let bypasses = |app: &App| {
            app.read(|app| *AISettings::as_ref(app).auto_approve_bypasses_command_denylist)
        };
        assert!(!bypasses(&app));
        for expected in [true, false] {
            click(
                &mut app,
                &page,
                CommandPermissionsPageAction::ToggleAutoApproveBypass,
            );
            assert_eq!(bypasses(&app), expected);
        }
    });
}

#[test]
fn the_page_is_a_subpage_of_the_agents_with_a_page_of_its_own() {
    let section = SettingsSection::AgentCommandPermissions;
    assert!(SettingsSection::ai_subpages().contains(&section));
    assert!(section.is_ai_subpage());
    assert_eq!(section.parent_page_section(), section);
    assert_eq!(
        SettingsSection::from_str("Command permissions"),
        Ok(section)
    );
}
