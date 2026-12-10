// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::collections::HashMap;
use std::sync::Mutex;

use warp_core::ui::appearance::Appearance;
use warpui::platform::WindowStyle;
use warpui::{App, TypedActionView, ViewHandle};
use zap_ng_ssh_manager::SshSecretStoreError;
use zap_ng_ssh_manager::profiles::{
    Profile, ProfileGroup, ProfileSettings, ProfilesDocument, template_profile,
};
use zeroize::Zeroizing;

use super::*;
use crate::test_util::settings::initialize_settings_for_tests;

/// Secrets kept in memory, in place of the keychain.
#[derive(Default)]
struct MemoryStore(Mutex<HashMap<(String, String), String>>);

impl MemoryStore {
    fn key(id: &str, kind: SecretKind) -> (String, String) {
        (id.to_string(), format!("{kind:?}"))
    }
}

impl SshSecretStore for MemoryStore {
    fn set(&self, id: &str, kind: SecretKind, secret: &str) -> Result<(), SshSecretStoreError> {
        self.0
            .lock()
            .unwrap()
            .insert(Self::key(id, kind), secret.to_string());
        Ok(())
    }

    fn get(
        &self,
        id: &str,
        kind: SecretKind,
    ) -> Result<Option<Zeroizing<String>>, SshSecretStoreError> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .get(&Self::key(id, kind))
            .cloned()
            .map(Zeroizing::new))
    }

    fn delete(&self, id: &str, kind: SecretKind) -> Result<(), SshSecretStoreError> {
        self.0.lock().unwrap().remove(&Self::key(id, kind));
        Ok(())
    }
}

/// The editor in a window, over profiles kept in `directory`, after `prepare` filled them.
fn editor(
    app: &mut App,
    directory: &tempfile::TempDir,
    prepare: impl FnOnce(&mut ProfilesDocument),
) -> (ViewHandle<SshProfileEditor>, Arc<MemoryStore>) {
    initialize_settings_for_tests(app);
    app.add_singleton_model(|_| Appearance::mock());
    app.add_singleton_model(|_| {
        crate::settings_view::keybindings::KeybindingChangedNotifier::mock()
    });
    let path = directory.path().to_path_buf();
    let profiles = app.add_singleton_model(move |_| SshProfiles::in_directory(&path));
    profiles.update(app, |profiles, ctx| profiles.update(ctx, prepare));
    let store = Arc::new(MemoryStore::default());
    let (_, editor) = app.add_window(WindowStyle::NotStealFocus, SshProfileEditor::new);
    let shared = store.clone();
    editor.update(app, |editor, _| editor.set_store(shared));
    (editor, store)
}

fn type_into(app: &mut App, editor: &ViewHandle<SshProfileEditor>, field: TextField, text: &str) {
    let input = editor.read(app, |editor, _| editor.editors[&field].clone());
    input.update(app, |input, ctx| {
        input.set_buffer_text(text, ctx);
    });
    // The field tells the dialog of the edit as a typed character would.
    editor.update(app, |editor, ctx| {
        editor.handle_field_event(
            field,
            &EditorEvent::Edited(crate::editor::EditOrigin::UserTyped),
            ctx,
        );
    });
}

fn act(app: &mut App, editor: &ViewHandle<SshProfileEditor>, action: SshProfileEditorAction) {
    editor.update(app, |editor, ctx| editor.handle_action(&action, ctx));
}

fn document(app: &App) -> ProfilesDocument {
    SshProfiles::handle(app).read(app, |profiles, _| profiles.document().clone())
}

#[test]
fn a_new_profile_is_created_on_save() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (editor, _) = editor(&mut app, &directory, |_| {});
        let target = SshEditTarget::Profile(template_profile());
        editor.update(&mut app, |editor, ctx| editor.open(&target, ctx));
        assert!(editor.read(&app, |editor, _| editor.is_open() && !editor.is_dirty()));

        type_into(&mut app, &editor, TextField::Name, "web");
        type_into(&mut app, &editor, TextField::Host, "web.lan");
        assert!(editor.read(&app, |editor, _| editor.is_dirty()));
        act(&mut app, &editor, SshProfileEditorAction::Save);

        assert!(!editor.read(&app, |editor, _| editor.is_open()));
        let document = document(&app);
        assert_eq!(document.profiles.len(), 1);
        let profile = &document.profiles[0];
        assert_eq!(profile.name, "web");
        assert_eq!(profile.settings.host.as_deref(), Some("web.lan"));
        // Nothing but what was typed is stored.
        assert_eq!(profile.settings.port, None);
    })
}

#[test]
fn a_port_set_to_the_inherited_value_is_no_longer_stored() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (editor, _) = editor(&mut app, &directory, |document| {
            document.defaults.port = Some(2200);
            document.profiles.push(Profile {
                id: "web".into(),
                name: "web".into(),
                settings: ProfileSettings {
                    host: Some("web.lan".into()),
                    port: Some(2022),
                    ..Default::default()
                },
                ..Default::default()
            });
        });
        let profile = document(&app).profile("web").cloned().unwrap();
        let target = SshEditTarget::Profile(profile);
        editor.update(&mut app, |editor, ctx| editor.open(&target, ctx));
        assert_eq!(
            editor.read(&app, |editor, app| editor.text(TextField::Port, app)),
            "2022"
        );

        type_into(&mut app, &editor, TextField::Port, "2200");
        act(&mut app, &editor, SshProfileEditorAction::Save);

        let stored = document(&app).profile("web").cloned().unwrap();
        assert_eq!(stored.settings.port, None);
        assert_eq!(stored.settings.host.as_deref(), Some("web.lan"));
    })
}

#[test]
fn saving_without_a_host_keeps_the_dialog_open() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (editor, _) = editor(&mut app, &directory, |_| {});
        let target = SshEditTarget::Profile(template_profile());
        editor.update(&mut app, |editor, ctx| editor.open(&target, ctx));
        type_into(&mut app, &editor, TextField::Name, "web");
        act(&mut app, &editor, SshProfileEditorAction::Save);

        assert!(editor.read(&app, |editor, _| editor.is_open() && editor.show_errors));
        assert!(document(&app).profiles.is_empty());
    })
}

#[test]
fn cancel_asks_before_it_loses_changes() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (editor, _) = editor(&mut app, &directory, |_| {});
        let target = SshEditTarget::Profile(template_profile());
        editor.update(&mut app, |editor, ctx| editor.open(&target, ctx));
        type_into(&mut app, &editor, TextField::Host, "web.lan");

        act(&mut app, &editor, SshProfileEditorAction::Cancel);
        assert!(editor.read(&app, |editor, _| editor.is_open()
            && editor.confirm.is_some()));
        // Keeping on editing leaves what was typed.
        act(&mut app, &editor, SshProfileEditorAction::ConfirmCancel);
        assert_eq!(
            editor.read(&app, |editor, app| editor.text(TextField::Host, app)),
            "web.lan"
        );

        act(&mut app, &editor, SshProfileEditorAction::Cancel);
        act(&mut app, &editor, SshProfileEditorAction::ConfirmAccept);
        assert!(!editor.read(&app, |editor, _| editor.is_open()));
        assert!(document(&app).profiles.is_empty());
    })
}

#[test]
fn a_group_is_created_with_its_defaults() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (editor, _) = editor(&mut app, &directory, |_| {});
        let target = SshEditTarget::Group(ProfileGroup::default());
        editor.update(&mut app, |editor, ctx| editor.open(&target, ctx));
        type_into(&mut app, &editor, TextField::Name, "lab");
        type_into(&mut app, &editor, TextField::User, "ops");
        act(&mut app, &editor, SshProfileEditorAction::Save);

        let document = document(&app);
        assert_eq!(document.groups.len(), 1);
        assert_eq!(document.groups[0].name, "lab");
        assert_eq!(document.groups[0].defaults.user.as_deref(), Some("ops"));
    })
}

#[test]
fn a_password_is_kept_in_the_store_and_forgotten_with_a_discarded_new_profile() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (editor, store) = editor(&mut app, &directory, |_| {});
        let target = SshEditTarget::Profile(template_profile());
        editor.update(&mut app, |editor, ctx| editor.open(&target, ctx));
        type_into(&mut app, &editor, TextField::Host, "web.lan");
        type_into(&mut app, &editor, TextField::User, "ops");

        act(&mut app, &editor, SshProfileEditorAction::SetPassword);
        let secret = editor.read(&app, |editor, _| editor.secret_editor.clone());
        secret.update(&mut app, |input, ctx| input.set_buffer_text("hunter2", ctx));
        act(&mut app, &editor, SshProfileEditorAction::PromptSubmit);
        assert!(editor.read(&app, |editor, _| editor.has_password));
        assert_eq!(store.0.lock().unwrap().len(), 1);

        act(&mut app, &editor, SshProfileEditorAction::Cancel);
        act(&mut app, &editor, SshProfileEditorAction::ConfirmAccept);
        assert!(store.0.lock().unwrap().is_empty());
    })
}

/// Lays the editor's window out at `size` and returns where the dialog was drawn.
fn dialog_bounds(
    app: &mut App,
    editor: &ViewHandle<SshProfileEditor>,
    size: pathfinder_geometry::vector::Vector2F,
) -> pathfinder_geometry::rect::RectF {
    let window_id = app.read(|ctx| editor.window_id(ctx));
    let presenter = app.presenter(window_id).unwrap();
    let mut updated = warpui::EntityIdSet::default();
    updated.insert(app.root_view_id(window_id).unwrap());
    app.update(|ctx| {
        let mut presenter = presenter.borrow_mut();
        presenter.invalidate(
            warpui::WindowInvalidation {
                updated,
                ..Default::default()
            },
            ctx,
        );
        presenter.build_scene(size, 1., None, ctx);
        presenter
            .position_cache()
            .get_position(super::render::DIALOG_POSITION_ID)
            .expect("the dialog is drawn")
    })
}

#[test]
fn the_dialog_shrinks_to_a_window_smaller_than_it() {
    use pathfinder_geometry::vector::vec2f;

    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (editor, _) = editor(&mut app, &directory, |_| {});
        let target = SshEditTarget::Profile(template_profile());
        editor.update(&mut app, |editor, ctx| editor.open(&target, ctx));

        // With room to spare it has its own size.
        let bounds = dialog_bounds(&mut app, &editor, vec2f(1400., 900.));
        assert_eq!(bounds.size(), vec2f(940., 640.));

        // In a smaller window it keeps a margin to every edge and scrolls inside.
        let bounds = dialog_bounds(&mut app, &editor, vec2f(700., 420.));
        assert_eq!(bounds.size(), vec2f(700. - 48., 420. - 48.));
        assert_eq!(bounds.origin(), vec2f(24., 24.));
    })
}
