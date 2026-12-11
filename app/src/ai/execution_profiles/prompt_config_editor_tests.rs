// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::cell::RefCell;
use std::rc::Rc;

use warp_core::ui::appearance::Appearance;
use warpui::platform::WindowStyle;
use warpui::{App, ViewHandle};

use super::*;
use crate::editor::EditOrigin;
use crate::test_util::settings::initialize_settings_for_tests;

type Editor = ViewHandle<PromptConfigEditorView>;

/// The editor in a window, over the configurations of `directory`, with the files it saved.
fn editor(
    app: &mut App,
    directory: &tempfile::TempDir,
    file: Option<&str>,
) -> (Editor, Rc<RefCell<Vec<String>>>) {
    initialize_settings_for_tests(app);
    app.add_singleton_model(|_| Appearance::mock());
    app.add_singleton_model(|_| {
        crate::settings_view::keybindings::KeybindingChangedNotifier::mock()
    });
    let dir = directory.path().to_path_buf();
    let file = file.map(str::to_owned);
    let (_, editor) = app.add_window(WindowStyle::NotStealFocus, move |ctx| {
        PromptConfigEditorView::new(dir, file, ctx)
    });
    let saved = Rc::new(RefCell::new(Vec::new()));
    let log = saved.clone();
    app.update(|ctx| {
        ctx.subscribe_to_view(&editor, move |_, event, _| {
            if let PromptConfigEditorEvent::Saved { relative } = event {
                log.borrow_mut().push(relative.clone());
            }
        });
    });
    (editor, saved)
}

fn act(app: &mut App, editor: &Editor, action: PromptConfigEditorAction) {
    editor.update(app, |editor, ctx| editor.handle_action(&action, ctx));
}

/// Types `text` into the field, as the user would.
fn type_into(app: &mut App, editor: &Editor, field: Field, text: &str) {
    let input = editor.read(app, |editor, _| match field {
        Field::Name => editor.name_editor.clone(),
        Field::Text => editor.text_editor.clone(),
        Field::Order => editor.order_editor.clone(),
        Field::RulePatterns => editor.rule_patterns_editor.clone(),
    });
    input.update(app, |input, ctx| input.set_buffer_text(text, ctx));
    editor.update(app, |editor, ctx| {
        editor.handle_editor_event(field, &EditorEvent::Edited(EditOrigin::UserTyped), ctx);
    });
}

fn toggle(name: &str) -> PromptConfigEditorAction {
    PromptConfigEditorAction::ToggleSection(name.to_owned())
}

#[test]
fn a_new_configuration_saves_only_what_was_changed() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (editor, saved) = editor(&mut app, &directory, None);

        act(
            &mut app,
            &editor,
            PromptConfigEditorAction::SetEnabled {
                name: "objectivity".to_owned(),
                enabled: false,
            },
        );
        act(&mut app, &editor, toggle("tone_and_style"));
        type_into(&mut app, &editor, Field::Text, "Be brief.");
        act(
            &mut app,
            &editor,
            PromptConfigEditorAction::SetWhen(When::Always),
        );

        // Without a name nothing is written, and the editor says why.
        act(&mut app, &editor, PromptConfigEditorAction::Save);
        assert!(saved.borrow().is_empty());
        assert!(editor.read(&app, |editor, _| editor.save_error.is_some()));

        type_into(&mut app, &editor, Field::Name, "terse");
        act(&mut app, &editor, PromptConfigEditorAction::Save);
        assert_eq!(*saved.borrow(), ["terse.toml"]);
        assert!(editor.read(&app, |editor, _| !editor.is_dirty()
            && editor.file() == Some("terse.toml")
            && editor.save_error.is_none()));

        let config = custom_prompts::read_config(directory.path(), "terse.toml").unwrap();
        assert!(config.models.is_empty());
        assert_eq!(config.sections.len(), 2);
        let tone = config
            .sections
            .iter()
            .find(|section| section.name == "tone_and_style")
            .unwrap();
        assert_eq!(tone.text.as_deref(), Some("Be brief."));
        assert_eq!(tone.when, Some(When::Always));
        assert_eq!((tone.enabled, tone.order), (None, None));
    });
}

#[test]
fn a_saved_configuration_is_edited_in_place() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(
            directory.path().join("mine.toml"),
            "[[section]]\nname = \"objectivity\"\nenabled = false\n",
        )
        .unwrap();
        let (editor, saved) = editor(&mut app, &directory, Some("mine.toml"));
        assert!(editor.read(&app, |editor, _| {
            !editor.is_dirty() && !editor.form().section("objectivity").unwrap().enabled
        }));

        // A section of the user's own, moved to the front, and a model rule.
        editor.update(&mut app, |editor, ctx| {
            editor.add_section("house_rules", ctx)
        });
        assert!(editor.read(&app, |editor, _| {
            editor.selected.as_deref() == Some("house_rules")
        }));
        type_into(&mut app, &editor, Field::Text, "No vendoring.");
        type_into(&mut app, &editor, Field::Order, "abc");
        assert!(editor.read(&app, |editor, _| editor.order_is_invalid));
        type_into(&mut app, &editor, Field::Order, "-5");
        assert!(editor.read(&app, |editor, _| {
            !editor.order_is_invalid && editor.form().sections()[1].name == "house_rules"
        }));

        type_into(&mut app, &editor, Field::RulePatterns, "Qwen, glm");
        act(
            &mut app,
            &editor,
            PromptConfigEditorAction::SetRuleToolCalls(ToolCalls::Serial),
        );
        act(
            &mut app,
            &editor,
            PromptConfigEditorAction::ToggleRuleTrait(RuleTrait::Persistence),
        );
        act(&mut app, &editor, PromptConfigEditorAction::AddRule);
        // The row for the next rule starts empty again.
        assert!(editor.read(&app, |editor, ctx| {
            editor.new_rule == ModelRule::default()
                && editor
                    .rule_patterns_editor
                    .as_ref(ctx)
                    .buffer_text(ctx)
                    .is_empty()
        }));

        // Putting the default section back leaves nothing of it in the file.
        act(&mut app, &editor, toggle("objectivity"));
        act(&mut app, &editor, PromptConfigEditorAction::ResetSection);

        act(&mut app, &editor, PromptConfigEditorAction::Save);
        assert_eq!(*saved.borrow(), ["mine.toml"]);
        let config = custom_prompts::read_config(directory.path(), "mine.toml").unwrap();
        assert_eq!(config.sections.len(), 1);
        assert_eq!(config.sections[0].name, "house_rules");
        assert_eq!(config.sections[0].order, Some(-5));
        assert_eq!(config.models.len(), 1);
        assert_eq!(config.models[0].id_contains, ["qwen", "glm"]);
        assert_eq!(config.models[0].tool_calls, ToolCalls::Serial);
        assert!(config.models[0].persistence);

        // Removing what was added empties the file's content again.
        act(&mut app, &editor, toggle("house_rules"));
        act(&mut app, &editor, PromptConfigEditorAction::ResetSection);
        act(&mut app, &editor, PromptConfigEditorAction::RemoveRule(0));
        act(&mut app, &editor, PromptConfigEditorAction::Save);
        let config = custom_prompts::read_config(directory.path(), "mine.toml").unwrap();
        assert_eq!(config, PromptConfig::default());
    });
}

#[test]
fn a_new_configuration_does_not_replace_a_file() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let existing = "[[section]]\nname = \"objectivity\"\nenabled = false\n";
        std::fs::write(directory.path().join("mine.toml"), existing).unwrap();
        let (editor, saved) = editor(&mut app, &directory, None);
        for name in ["mine", "../escape", ".hidden", " "] {
            type_into(&mut app, &editor, Field::Name, name);
            act(&mut app, &editor, PromptConfigEditorAction::Save);
            assert!(
                editor.read(&app, |editor, _| editor.save_error.is_some()),
                "{name:?}"
            );
        }
        assert!(saved.borrow().is_empty());
        let kept = std::fs::read_to_string(directory.path().join("mine.toml")).unwrap();
        assert_eq!(kept, existing);
    });
}

#[test]
fn a_broken_file_is_not_overwritten() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let broken = "[[section]]\nname = \"new_one\"\n";
        std::fs::write(directory.path().join("broken.toml"), broken).unwrap();
        let (editor, saved) = editor(&mut app, &directory, Some("broken.toml"));
        assert!(editor.read(&app, |editor, _| editor.load_error.is_some()));
        act(&mut app, &editor, PromptConfigEditorAction::Save);
        assert!(saved.borrow().is_empty());
        let kept = std::fs::read_to_string(directory.path().join("broken.toml")).unwrap();
        assert_eq!(kept, broken);
    });
}
