// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::{Arc, Mutex};

use pathfinder_geometry::vector::vec2f;
use warpui::platform::WindowStyle;
use warpui::{App, EntityIdSet, WindowId, WindowInvalidation};
use zap_ng_ssh_manager::profiles::{
    save_profiles, ProfileGroup, ProfilesDocument, PROFILES_FILE_NAME, STATE_FILE_NAME,
};

use super::*;
use crate::settings_view::keybindings::KeybindingChangedNotifier;
use crate::test_util::settings::initialize_settings_for_tests;

fn profile(name: &str, group: &str, host: &str) -> Profile {
    let mut profile = Profile {
        name: name.into(),
        group: group.into(),
        ..Default::default()
    };
    profile.settings.host = Some(host.into());
    profile
}

/// A group "prod" holding "db" (deploy@db.example.com:2222) and "web", and "loose" in no
/// group. With nothing typed the selector lists: loose, db, web, Open all in group, Manage
/// profiles.
fn sample_document() -> ProfilesDocument {
    let mut document = ProfilesDocument::default();
    document.groups.push(ProfileGroup {
        id: "g".into(),
        name: "prod".into(),
        ..Default::default()
    });
    let mut db = profile("db", "g", "db.example.com");
    db.settings.user = Some("deploy".into());
    db.settings.port = Some(2222);
    document.write_profile(db);
    document.write_profile(profile("web", "g", "web.example.com"));
    document.write_profile(profile("loose", "", "10.0.0.9"));
    document
}

type Events = Arc<Mutex<Vec<SshProfileSelectorEvent>>>;

/// A window showing the selector over `document`, opened, with the events it emits.
fn open_selector(
    app: &mut App,
    directory: &tempfile::TempDir,
    document: ProfilesDocument,
) -> (WindowId, ViewHandle<SshProfileSelector>, Events) {
    crate::i18n::init(Some("en"));
    initialize_settings_for_tests(app);
    app.add_singleton_model(|_| Appearance::mock());
    app.add_singleton_model(|_| KeybindingChangedNotifier::mock());
    let profiles_path = directory.path().join(PROFILES_FILE_NAME);
    let state_path = directory.path().join(STATE_FILE_NAME);
    save_profiles(&profiles_path, &document).unwrap();
    app.add_singleton_model(move |_| {
        SshProfiles::load(profiles_path, state_path, None, Vec::new())
    });

    let (window_id, selector) = app.add_window(WindowStyle::NotStealFocus, SshProfileSelector::new);
    let events = Events::default();
    let recorded = events.clone();
    app.update(|ctx| {
        ctx.subscribe_to_view(&selector, move |_, event, _| {
            recorded.lock().unwrap().push(event.clone());
        });
    });
    selector.update(app, |selector, ctx| selector.on_open(ctx));
    (window_id, selector, events)
}

fn build_scene(app: &mut App, window_id: WindowId) {
    let presenter = app.presenter(window_id).unwrap();
    let mut updated = EntityIdSet::default();
    updated.insert(app.root_view_id(window_id).unwrap());
    app.update(|ctx| {
        let mut presenter = presenter.borrow_mut();
        presenter.invalidate(
            WindowInvalidation {
                updated,
                ..Default::default()
            },
            ctx,
        );
        presenter.build_scene(vec2f(1024., 768.), 1., None, ctx);
    });
}

fn type_text(app: &mut App, selector: &ViewHandle<SshProfileSelector>, text: &str) {
    selector.update(app, |selector, ctx| {
        selector.editor.update(ctx, |editor, ctx| {
            editor.set_buffer_text(text, ctx);
        });
    });
}

fn key(app: &mut App, selector: &ViewHandle<SshProfileSelector>, event: EditorEvent) {
    selector.update(app, |selector, ctx| {
        selector.handle_editor_event(&event, Instant::now(), ctx);
    });
}

fn titles(selector: &SshProfileSelector) -> Vec<String> {
    selector
        .shown
        .iter()
        .map(|option| row_label(option, &selector.filter))
        .collect()
}

fn taken(events: &Events) -> Vec<SshProfileSelectorEvent> {
    std::mem::take(&mut *events.lock().unwrap())
}

#[test]
fn opening_lists_the_profiles_and_typing_filters_them_at_once() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (window_id, selector, _) = open_selector(&mut app, &directory, sample_document());
        selector.read(&app, |selector, _| {
            assert_eq!(
                titles(selector),
                ["loose", "db", "web", "Open all in group", "Manage profiles"]
            );
            assert_eq!(selector.selected, 0);
        });
        build_scene(&mut app, window_id);

        // The selection keeps its place when the list changes under it.
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::Down),
        );
        type_text(&mut app, &selector, "web");
        selector.read(&app, |selector, _| {
            assert_eq!(selector.filter, "web");
            let titles = titles(selector);
            assert_eq!(titles.first().map(String::as_str), Some("web"));
            // "web" reads as a host, so it can be connected to as typed.
            assert!(selector.shown.last().unwrap().is_quick_connect());
            assert!(titles.last().unwrap().starts_with("Connect to"));
            assert_eq!(selector.selected, 1);
        });
        build_scene(&mut app, window_id);

        // Text that matches nothing leaves the row that connects to it alone, and no
        // selection past the end.
        type_text(&mut app, &selector, "no such host");
        selector.read(&app, |selector, _| {
            assert_eq!(selector.shown.len(), 1, "{:?}", titles(selector));
            assert!(selector.shown[0].is_quick_connect());
            assert_eq!(selector.selected, 0);
        });
        build_scene(&mut app, window_id);

        // Opening again starts from an empty field.
        selector.update(&mut app, |selector, ctx| selector.on_open(ctx));
        selector.read(&app, |selector, app| {
            assert_eq!(selector.filter, "");
            assert_eq!(selector.editor.as_ref(app).buffer_text(app), "");
            assert_eq!(selector.shown.len(), 5);
        });
        build_scene(&mut app, window_id);
    });
}

#[test]
fn the_arrows_wrap_around_and_the_page_keys_stop_at_the_ends() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (window_id, selector, _) = open_selector(&mut app, &directory, sample_document());
        let selected = |app: &App| selector.read(app, |selector, _| selector.selected);

        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::Up),
        );
        assert_eq!(selected(&app), 4);
        build_scene(&mut app, window_id);
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::Down),
        );
        assert_eq!(selected(&app), 0);
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::Down),
        );
        assert_eq!(selected(&app), 1);
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::PageDown),
        );
        assert_eq!(selected(&app), 4);
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::PageDown),
        );
        assert_eq!(selected(&app), 4);
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::PageUp),
        );
        assert_eq!(selected(&app), 0);
        build_scene(&mut app, window_id);
    });
}

#[test]
fn enter_connects_to_the_selected_profile() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (_, selector, events) = open_selector(&mut app, &directory, sample_document());

        key(&mut app, &selector, EditorEvent::Enter);
        let events = taken(&events);
        let [SshProfileSelectorEvent::Launch(profiles)] = events.as_slice() else {
            panic!("{events:?}");
        };
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "loose");
        assert!(!profiles[0].id.is_empty());
    });
}

#[test]
fn a_click_connects_to_the_row_clicked_and_manage_profiles_asks_for_the_page() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (_, selector, events) = open_selector(&mut app, &directory, sample_document());

        selector.update(&mut app, |selector, ctx| {
            selector.handle_action(&SshProfileSelectorAction::Choose(2), ctx);
        });
        let launched = taken(&events);
        let [SshProfileSelectorEvent::Launch(profiles)] = launched.as_slice() else {
            panic!("{launched:?}");
        };
        assert_eq!(profiles[0].name, "web");

        selector.update(&mut app, |selector, ctx| {
            selector.handle_action(&SshProfileSelectorAction::Choose(4), ctx);
        });
        assert_eq!(taken(&events), [SshProfileSelectorEvent::ManageProfiles]);

        key(&mut app, &selector, EditorEvent::Escape);
        assert_eq!(taken(&events), [SshProfileSelectorEvent::Close]);
    });
}

#[test]
fn an_address_typed_is_connected_to_without_a_profile() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (window_id, selector, events) = open_selector(&mut app, &directory, sample_document());

        type_text(&mut app, &selector, "admin@192.0.2.7:2200");
        build_scene(&mut app, window_id);
        // The row that connects to the address comes after whatever the text matched.
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::Up),
        );
        selector.read(&app, |selector, _| {
            assert!(selector.shown[selector.selected].is_quick_connect());
        });
        key(&mut app, &selector, EditorEvent::Enter);

        let events = taken(&events);
        let [SshProfileSelectorEvent::Launch(profiles)] = events.as_slice() else {
            panic!("{events:?}");
        };
        let profile = &profiles[0];
        assert!(profile.id.is_empty());
        assert_eq!(profile.name, "admin@192.0.2.7:2200");
        assert_eq!(profile.settings.host.as_deref(), Some("192.0.2.7"));
        assert_eq!(profile.settings.user.as_deref(), Some("admin"));
        assert_eq!(profile.settings.port, Some(2200));
    });
}

#[test]
fn text_that_is_no_address_gets_the_row_too_and_is_reported_when_chosen() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (window_id, selector, events) = open_selector(&mut app, &directory, sample_document());

        // A space makes it no host name; nothing else matches it either.
        type_text(&mut app, &selector, "two words");
        selector.read(&app, |selector, _| {
            assert_eq!(selector.shown.len(), 1);
            assert!(selector.shown[0].is_quick_connect());
            assert_eq!(selector.unparsed, None);
        });
        key(&mut app, &selector, EditorEvent::Enter);
        build_scene(&mut app, window_id);
        // Nothing is connected to, and the text stays to be corrected.
        assert_eq!(taken(&events), []);
        selector.read(&app, |selector, app| {
            assert_eq!(selector.unparsed.as_deref(), Some("two words"));
            assert_eq!(selector.editor.as_ref(app).buffer_text(app), "two words");
        });

        // The notice goes with the next change to the text.
        type_text(&mut app, &selector, "two.words");
        selector.read(&app, |selector, _| assert_eq!(selector.unparsed, None));
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::Up),
        );
        key(&mut app, &selector, EditorEvent::Enter);
        let events = taken(&events);
        let [SshProfileSelectorEvent::Launch(profiles)] = events.as_slice() else {
            panic!("{events:?}");
        };
        assert_eq!(profiles[0].settings.host.as_deref(), Some("two.words"));
    });
}

#[test]
fn opening_a_group_asks_first_and_the_question_can_be_left() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (window_id, selector, events) = open_selector(&mut app, &directory, sample_document());
        let question = |app: &App| selector.read(app, |selector, _| selector.question.clone());

        // "Open all in group" closes its group: the fourth row.
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::Down),
        );
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::Down),
        );
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::Down),
        );
        key(&mut app, &selector, EditorEvent::Enter);
        assert_eq!(
            question(&app),
            Some(OpenGroupQuestion {
                group: "g".into(),
                count: 2
            })
        );
        build_scene(&mut app, window_id);

        // Escape, backspace and Cancel each go back to the list, with nothing opened and the
        // selector still showing.
        key(&mut app, &selector, EditorEvent::Escape);
        assert_eq!(question(&app), None);
        key(&mut app, &selector, EditorEvent::Enter);
        key(&mut app, &selector, EditorEvent::BackspaceOnEmptyBuffer);
        assert_eq!(question(&app), None);
        selector.read(&app, |selector, _| assert_eq!(selector.filter, ""));
        key(&mut app, &selector, EditorEvent::Enter);
        selector.update(&mut app, |selector, ctx| {
            selector.handle_action(&SshProfileSelectorAction::CancelOpenGroup, ctx);
        });
        assert_eq!(question(&app), None);
        assert!(taken(&events).is_empty());
        build_scene(&mut app, window_id);

        // Enter on the question opens every profile of the group.
        key(&mut app, &selector, EditorEvent::Enter);
        key(&mut app, &selector, EditorEvent::Enter);
        let events = taken(&events);
        let [SshProfileSelectorEvent::Launch(profiles)] = events.as_slice() else {
            panic!("{events:?}");
        };
        let mut names: Vec<&str> = profiles
            .iter()
            .map(|profile| profile.name.as_str())
            .collect();
        names.sort();
        assert_eq!(names, ["db", "web"]);
    });
}

#[test]
fn backspace_with_nothing_typed_puts_the_selected_address_into_the_field() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (window_id, selector, _) = open_selector(&mut app, &directory, sample_document());

        // "db", the second row.
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::Down),
        );
        key(&mut app, &selector, EditorEvent::BackspaceOnEmptyBuffer);
        selector.read(&app, |selector, app| {
            assert_eq!(selector.filter, "deploy@db.example.com:2222");
            assert_eq!(
                selector.editor.as_ref(app).buffer_text(app),
                "deploy@db.example.com:2222"
            );
            assert!(selector.shown.last().unwrap().is_quick_connect());
        });
        build_scene(&mut app, window_id);

        // A row without an address (Manage profiles) leaves the field empty.
        selector.update(&mut app, |selector, ctx| selector.on_open(ctx));
        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::Up),
        );
        key(&mut app, &selector, EditorEvent::BackspaceOnEmptyBuffer);
        selector.read(&app, |selector, _| assert_eq!(selector.filter, ""));
    });
}

#[test]
fn a_backspace_still_held_does_not_delete_the_address_it_put_in() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (_, selector, _) = open_selector(&mut app, &directory, sample_document());
        let start = Instant::now();
        let at = |milliseconds: u64| start + Duration::from_millis(milliseconds);
        let filter = |app: &App| selector.read(app, |selector, _| selector.filter.clone());

        // The key is held to clear the field: "lo", "l", "", each 30 ms after the other, and
        // on the empty field it puts in the address of the selected row (loose).
        type_text(&mut app, &selector, "lo");
        selector.update(&mut app, |selector, ctx| {
            selector.text_changed("l".into(), at(0), ctx);
            selector.text_changed(String::new(), at(30), ctx);
            selector.handle_editor_event(&EditorEvent::BackspaceOnEmptyBuffer, at(60), ctx);
        });
        assert_eq!(filter(&app), "10.0.0.9");

        // Still held: what it deletes is put back.
        selector.update(&mut app, |selector, ctx| {
            selector.text_changed("10.0.0.".into(), at(90), ctx);
        });
        assert_eq!(filter(&app), "10.0.0.9");
        selector.read(&app, |selector, app| {
            assert_eq!(selector.editor.as_ref(app).buffer_text(app), "10.0.0.9");
        });

        // Let go and pressed again: it deletes.
        selector.update(&mut app, |selector, ctx| {
            selector.text_changed("10.0.0.".into(), at(900), ctx);
        });
        assert_eq!(filter(&app), "10.0.0.");
    });
}

#[test]
fn a_backspace_pressed_once_leaves_the_address_free_to_edit() {
    let start = Instant::now();
    let at = |milliseconds: u64| start + Duration::from_millis(milliseconds);
    let mut hold = BackspaceHold::default();
    hold.filled("web.example.com", at(0));
    // Pressed again soon after, or held until it repeats: the address is not locked.
    assert_eq!(hold.shortened(at(120)), None);
    assert_eq!(hold.shortened(at(150)), None);

    // Typing between two backspaces forgets the held key.
    let mut hold = BackspaceHold::default();
    hold.shortened(at(0));
    hold.filled("web.example.com", at(30));
    hold.reset();
    assert_eq!(hold.shortened(at(60)), None);
}

#[test]
fn clearing_the_recent_profiles_forgets_them_and_closes() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (window_id, selector, events) = open_selector(&mut app, &directory, sample_document());
        let recent = profile("old", "", "old.example.com");
        app.update(|ctx| {
            SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
                profiles.note_launch(&recent, ctx);
            });
        });
        selector.read(&app, |selector, _| {
            assert_eq!(
                titles(selector)[..2],
                ["old".to_string(), "Clear recent profiles".to_string()]
            );
        });
        build_scene(&mut app, window_id);

        key(
            &mut app,
            &selector,
            EditorEvent::Navigate(NavigationKey::Down),
        );
        key(&mut app, &selector, EditorEvent::Enter);
        assert_eq!(taken(&events), [SshProfileSelectorEvent::Close]);
        app.read(|ctx| assert!(SshProfiles::as_ref(ctx).state().recent.is_empty()));
        selector.read(&app, |selector, _| assert_eq!(selector.shown.len(), 5));
    });
}

#[test]
fn a_profile_row_draws_the_icon_the_profile_carries() {
    let option = |icon: &str, group: SelectorGroup| SelectorOption {
        action: SelectorAction::Launch(Profile::default()),
        name: "web".into(),
        description: String::new(),
        group,
        icon: icon.into(),
        color: String::new(),
        weight: 1,
        free_input_equivalent: None,
    };
    assert_eq!(row_icon(&option("globe", SelectorGroup::None)), Icon::Globe);
    assert_eq!(
        row_icon(&option("globe", SelectorGroup::BuiltIn)),
        Icon::Globe
    );
    // A profile without an icon, or with one that is not known, keeps the default of its kind.
    assert_eq!(row_icon(&option("", SelectorGroup::None)), Icon::Server01);
    assert_eq!(
        row_icon(&option("fas fa-desktop", SelectorGroup::BuiltIn)),
        Icon::Dataflow
    );
    // A recent profile is marked as recent, whatever its own icon.
    let mut recent = option("globe", SelectorGroup::Recent);
    recent.action = SelectorAction::Recent(Profile::default());
    assert_eq!(row_icon(&recent), Icon::History);
}
