// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The steps that walk through the views of the SSH profile manager and take a picture of
//! each state. A view is brought into a state the way the app does it: by the action a
//! click or a key dispatches, by keys typed into the field that has the focus, or by the
//! pointer at a row's saved position.
//!
//! A step that does not find its view logs it and goes on, so that one view missing costs
//! its own pictures and not those of the views after it.

use std::sync::Arc;
use std::time::Duration;

use pathfinder_geometry::rect::RectF;
use pathfinder_geometry::vector::{Vector2F, vec2f};
use warpui::event::Event;
use warpui::integration::TestStep;
use warpui::{App, SingletonEntity, TypedActionView, View, ViewContext, WindowId, async_assert};
use zap_ng_ssh_manager::SecretKind;
use zap_ng_ssh_manager::profiles::{
    ChangedHostKey, ChangedHostKeyChoice, Profile, Question, SshPrompt, TreeRowId, template_profile,
};

use super::seed::*;
use crate::integration_testing::view_getters::workspace_view;
use crate::settings_view::ssh_profiles_page::{
    PageTab, SshProfilesPageAction, SshProfilesPageView,
};
use crate::sftp_manager::{ConnectionState, SftpBrowserView, SftpTarget};
use crate::ssh_profiles::editor::{EditorTab, SshProfileEditorAction};
use crate::ssh_profiles::editor_form::BoolField;
use crate::ssh_profiles::prompt_view::SshPromptAction;
use crate::ssh_profiles::session::prepare_connection;
use crate::ssh_profiles::session_toolbar::SshSessionToolbarAction;
use crate::ssh_profiles::test_support::MemorySecretStore;
use crate::ssh_profiles::tree_view::{ConfirmationChoice, SshProfileTree, SshProfileTreeAction};
use crate::ssh_profiles::zmx_sessions::{ZmxHost, ZmxHostState, ZmxListing, installed_locally};
use crate::ssh_profiles::{
    SshAskpass, SshEditTarget, SshProfileEditor, SshProfileSelector, SshProfileSelectorAction,
    SshProfiles, SshPromptView, SshSessionToolbar, SshSessions, UsernameRequest, ZmxSessions,
};
use crate::terminal::TerminalView;
use crate::terminal::zmx::{self, SessionInfo};
use crate::workspace::{Workspace, WorkspaceAction};

/// How long a view is given to draw a change (a menu placed by the position of its row
/// needs a second frame) before its picture is taken.
const SETTLE: Duration = Duration::from_millis(350);

/// The position the tree saves for its selected row.
const TREE_SELECTED_ROW: &str = "ssh_profile_tree_selected_row";

/// Starts the app in English. Called before the app starts: an integration test loads no
/// messages by itself, and every text would show its message's key.
pub fn start_in_english() {
    crate::i18n::init(Some("en"));
}

/// Has the app take the shells it warpifies inside a command (the shell of a zmx session)
/// for shells on another host, which run its commands in the shell: the test's host is this
/// computer. Called before the app starts.
pub fn take_subshells_for_remote() {
    // SAFETY: called from the test's main thread before the app and its threads start.
    unsafe {
        std::env::set_var(
            crate::terminal::model::session::SUBSHELLS_ARE_REMOTE_IN_TEST,
            "1",
        );
    }
}

/// Starts the app in Simplified Chinese. Called before the app starts: the language is
/// chosen once, and views keep the texts they were built with.
pub fn start_in_simplified_chinese() {
    crate::i18n::init(Some("zh-CN"));
}

/// Writes the hosts the app lists as imported to the test's `~/.ssh/config`.
pub fn write_openssh_config(home: &std::path::Path) {
    let directory = home.join(".ssh");
    std::fs::create_dir_all(&directory).expect("the test's ~/.ssh can be created");
    std::fs::write(directory.join("config"), OPENSSH_CONFIG)
        .expect("the test's ~/.ssh/config can be written");
}

pub(super) fn first_view<V: View>(app: &App, window_id: WindowId) -> Option<warpui::ViewHandle<V>> {
    app.views_of_type::<V>(window_id)
        .and_then(|views| views.into_iter().next())
}

/// A step that changes the first view of type `V` in the window.
fn on_view<V, F>(name: &str, change: F) -> TestStep
where
    V: View,
    F: Fn(&mut V, &mut ViewContext<V>) + 'static,
{
    let label = name.to_string();
    TestStep::new(name)
        .with_action(
            move |app, window_id, _| match first_view::<V>(app, window_id) {
                Some(view) => view.update(app, |view, ctx| change(view, ctx)),
                None => log::error!("ssh profiles ui: no {} for step '{label}'", V::ui_name()),
            },
        )
        .set_post_step_pause(SETTLE)
}

/// A step that has the first view of type `V` handle `action`, as when it is dispatched.
pub(super) fn act<V>(name: &str, action: V::Action) -> TestStep
where
    V: View + TypedActionView,
    V::Action: 'static,
{
    on_view::<V, _>(name, move |view, ctx| view.handle_action(&action, ctx))
}

pub(super) fn tree(name: &str, action: SshProfileTreeAction) -> TestStep {
    act::<SshProfileTree>(name, action)
}

fn selector(name: &str, action: SshProfileSelectorAction) -> TestStep {
    act::<SshProfileSelector>(name, action)
}

fn editor(name: &str, action: SshProfileEditorAction) -> TestStep {
    act::<SshProfileEditor>(name, action)
}

pub(super) fn page(name: &str, action: SshProfilesPageAction) -> TestStep {
    act::<SshProfilesPageView>(name, action)
}

pub(super) fn prompt(name: &str, action: SshPromptAction) -> TestStep {
    act::<SshPromptView>(name, action)
}

/// A step that dispatches `action` to the workspace.
pub(super) fn workspace(name: &str, action: WorkspaceAction) -> TestStep {
    TestStep::new(name)
        .with_action(move |app, window_id, _| {
            let workspace = workspace_view(app, window_id);
            app.dispatch_typed_action(window_id, &[workspace.id()], &action);
        })
        .set_post_step_pause(SETTLE)
}

/// A step that dispatches to the workspace the action made from the profiles as they are
/// when the step runs.
fn workspace_with<F>(name: &str, action: F) -> TestStep
where
    F: Fn(&SshProfiles) -> Option<WorkspaceAction> + 'static,
{
    let label = name.to_string();
    TestStep::new(name)
        .with_action(move |app, window_id, _| {
            let Some(action) = app.read(|ctx| action(SshProfiles::as_ref(ctx))) else {
                log::error!("ssh profiles ui: nothing to open for step '{label}'");
                return;
            };
            let workspace = workspace_view(app, window_id);
            app.dispatch_typed_action(window_id, &[workspace.id()], &action);
        })
        .set_post_step_pause(SETTLE)
}

/// Types `text` into the field that has the focus.
pub(super) fn type_text(text: &str) -> TestStep {
    TestStep::new(&format!("Type '{text}'"))
        .with_input_string(text, None)
        .set_post_step_pause(SETTLE)
}

pub(super) fn press(keys: &[&str]) -> TestStep {
    TestStep::new(&format!("Press {}", keys.join(" ")))
        .with_keystrokes(keys)
        .set_post_step_pause(SETTLE)
}

/// Takes the picture `<tag>-<name>.png` of the window as it is.
pub(super) fn shot(tag: &str, name: &str) -> TestStep {
    let file = format!("{tag}-{name}.png");
    TestStep::new(&format!("Screenshot {file}")).with_take_screenshot(file)
}

/// How far the "-scrolled" pictures are scrolled from the top, in pixels.
const SCROLLED: f32 = 420.;

/// Scrolls the editor's two columns to `start` pixels from their top.
fn scroll_editor(start: f32) -> TestStep {
    on_view::<SshProfileEditor, _>("Scroll the editor", move |editor, ctx| {
        editor.scroll_columns_to(start, ctx)
    })
}

/// Scrolls the settings page's tabs to `start` pixels from their top.
fn scroll_page(start: f32) -> TestStep {
    on_view::<SshProfilesPageView, _>("Scroll the settings page", move |page, ctx| {
        page.scroll_tabs_to(start, ctx)
    })
}

/// Moves the pointer to the middle of the terminal, off every row and menu of the panel.
fn move_mouse_away() -> TestStep {
    TestStep::new("Move the pointer away")
        .with_event_fn(|app, window_id| {
            let size = app
                .window_bounds(&window_id)
                .map(|bounds| bounds.size())
                .unwrap_or_else(|| vec2f(1200., 800.));
            Event::MouseMoved {
                position: vec2f(size.x() * 0.7, size.y() * 0.4),
                cmd: false,
                shift: false,
                is_synthetic: false,
            }
        })
        .set_post_step_pause(SETTLE)
}

/// Closes the tree's menu with Escape: the menu has the keys while it is open.
fn close_tree_menu() -> TestStep {
    press(&["escape"])
}

/// Waits until the window has its workspace.
pub fn wait_for_workspace() -> TestStep {
    TestStep::new("Wait for the workspace")
        .set_timeout(Duration::from_secs(30))
        .add_named_assertion("the workspace exists", |app, window_id| {
            let views = app.views_of_type::<Workspace>(window_id);
            async_assert!(
                views.is_some_and(|views| !views.is_empty()),
                "Expected the window to have a workspace"
            )
        })
        .set_post_step_pause(Duration::from_secs(2))
}

/// Gives the window this size, where it stands.
pub fn resize_window(width: f32, height: f32) -> TestStep {
    TestStep::new(&format!("Resize the window to {width}x{height}"))
        .with_action(move |app, window_id, _| {
            let origin = app
                .window_bounds(&window_id)
                .map(|bounds| bounds.origin())
                .unwrap_or_else(Vector2F::zero);
            app.read(|ctx| {
                ctx.windows()
                    .set_window_bounds(window_id, RectF::new(origin, vec2f(width, height)));
            });
        })
        .set_post_step_pause(Duration::from_secs(1))
}

/// Replaces the profiles by the seeded ones, with nothing folded and two recent profiles,
/// and keeps every secret of the profiles and of the editor in memory: no step reaches the
/// keychain.
pub fn seed_profiles() -> TestStep {
    TestStep::new("Seed the SSH profiles")
        .with_action(|app, window_id, _| {
            let profiles = app.read(SshProfiles::handle);
            profiles.update(app, |profiles, ctx| {
                profiles.set_secret_store(Box::new(MemorySecretStore::default()));
                profiles.update(ctx, |document| *document = seed_document());
                profiles.update_state(ctx, |state| {
                    state.recent.clear();
                    state.collapsed.clear();
                });
                let recent: Vec<Profile> = [PROFILE_HOME, PROFILE_WEB_1]
                    .iter()
                    .filter_map(|id| profiles.document().profile(id).cloned())
                    .collect();
                for profile in &recent {
                    profiles.note_launch(profile, ctx);
                }
            });
            match first_view::<SshProfileEditor>(app, window_id) {
                Some(editor) => editor.update(app, |editor, _| {
                    editor.set_store(Arc::new(MemorySecretStore::default()));
                }),
                None => log::error!("ssh profiles ui: no profile editor to give a secret store"),
            }
        })
        .set_post_step_pause(SETTLE)
}

/// Removes every profile, group and imported host, for the empty states.
fn clear_profiles() -> TestStep {
    TestStep::new("Remove every SSH profile")
        .with_action(|app, _, _| {
            if let Some(home) = dirs::home_dir() {
                let _ = std::fs::remove_file(home.join(".ssh").join("config"));
            }
            let profiles = app.read(SshProfiles::handle);
            profiles.update(app, |profiles, ctx| {
                profiles.update(ctx, |document| *document = Default::default());
                profiles.update_state(ctx, |state| {
                    state.recent.clear();
                    state.collapsed.clear();
                });
                profiles.refresh_builtins(ctx);
            });
        })
        .set_post_step_pause(SETTLE)
}

fn profile_row(id: &str) -> TreeRowId {
    TreeRowId::Profile(id.to_string())
}

fn group_row(id: &str) -> TreeRowId {
    TreeRowId::Group(id.to_string())
}

fn toggle_tree_panel() -> TestStep {
    workspace("Toggle the profile tree", WorkspaceAction::ToggleSshManager)
}

/// The left panel's profile tree: unfolded, a row under the pointer, a group folded, a
/// filter, the menus of a profile, a group and the background, the questions, and the row
/// a new group is named in. Leaves the panel open and the profiles as seeded.
pub fn tree_steps(tag: &str) -> Vec<TestStep> {
    vec![
        toggle_tree_panel(),
        shot(tag, "tree-01-unfolded"),
        tree(
            "Select a profile",
            SshProfileTreeAction::ClickRow(profile_row(PROFILE_WEB_1)),
        ),
        TestStep::new("Point at the selected row")
            .with_hover_over_saved_position(TREE_SELECTED_ROW)
            .set_post_step_pause(SETTLE),
        shot(tag, "tree-02-row-selected-and-hovered"),
        move_mouse_away(),
        tree(
            "Fold a group",
            SshProfileTreeAction::ToggleGroup(GROUP_PRODUCTION.into()),
        ),
        shot(tag, "tree-03-group-folded"),
        tree(
            "Unfold the group",
            SshProfileTreeAction::ToggleGroup(GROUP_PRODUCTION.into()),
        ),
        on_view::<SshProfileTree, _>("Focus the filter", |tree, ctx| tree.focus_filter(ctx)),
        type_text("db"),
        shot(tag, "tree-04-filter"),
        type_text("zzz"),
        shot(tag, "tree-05-filter-without-match"),
        press(&["escape"]),
        tree(
            "Select the profile again",
            SshProfileTreeAction::ClickRow(profile_row(PROFILE_WEB_1)),
        ),
        TestStep::new("Right-click the profile")
            .with_right_click_on_saved_position(TREE_SELECTED_ROW)
            .set_post_step_pause(SETTLE),
        // The pointer rests where it clicked, on the menu's first entries.
        shot(tag, "tree-06-profile-menu"),
        // "Move to group" is the sixth entry; Right opens what it leads to.
        press(&["down", "down", "down", "down", "down", "down"]),
        press(&["right"]),
        shot(tag, "tree-06b-move-to-group-submenu"),
        close_tree_menu(),
        shot(tag, "tree-06c-menu-closed-with-escape"),
        move_mouse_away(),
        // A click on a group also folds it: the second click opens it again.
        tree(
            "Select a group",
            SshProfileTreeAction::ClickRow(group_row(GROUP_LAB)),
        ),
        tree(
            "Unfold it again",
            SshProfileTreeAction::ClickRow(group_row(GROUP_LAB)),
        ),
        TestStep::new("Right-click the group")
            .with_right_click_on_saved_position(TREE_SELECTED_ROW)
            .set_post_step_pause(SETTLE),
        shot(tag, "tree-07-group-menu"),
        close_tree_menu(),
        tree(
            "Ask to delete a profile",
            SshProfileTreeAction::AskDeleteProfile(PROFILE_WEB_1.into()),
        ),
        shot(tag, "tree-08-delete-profile-question"),
        tree(
            "Leave the question",
            SshProfileTreeAction::Confirm(ConfirmationChoice::Dismiss),
        ),
        tree(
            "Ask to open a whole group",
            SshProfileTreeAction::OpenAllInGroup(GROUP_PRODUCTION.into()),
        ),
        shot(tag, "tree-09-open-all-question"),
        tree(
            "Leave the question",
            SshProfileTreeAction::Confirm(ConfirmationChoice::Dismiss),
        ),
        tree(
            "Ask to delete a group",
            SshProfileTreeAction::AskDeleteGroup(GROUP_PRODUCTION.into()),
        ),
        shot(tag, "tree-10-delete-group-question"),
        tree(
            "Go on to its profiles",
            SshProfileTreeAction::Confirm(ConfirmationChoice::Proceed),
        ),
        shot(tag, "tree-11-delete-group-profiles-question"),
        // Leaving this question still deletes the group, so the profiles are seeded again.
        tree(
            "Leave the question",
            SshProfileTreeAction::Confirm(ConfirmationChoice::Dismiss),
        ),
        seed_profiles(),
        tree("Name a new group", SshProfileTreeAction::NewGroup),
        type_text("Clients"),
        shot(tag, "tree-12-new-group-row"),
        press(&["escape"]),
        // A question about a profile of a folded group stands at the top of the list.
        tree(
            "Fold the group of the profile",
            SshProfileTreeAction::ToggleGroup(GROUP_PRODUCTION.into()),
        ),
        tree(
            "Ask to delete a profile that is not listed",
            SshProfileTreeAction::AskDeleteProfile(PROFILE_WEB_1.into()),
        ),
        shot(tag, "tree-13-question-about-a-folded-profile"),
        tree(
            "Leave the question",
            SshProfileTreeAction::Confirm(ConfirmationChoice::Dismiss),
        ),
        tree(
            "Unfold the group",
            SshProfileTreeAction::ToggleGroup(GROUP_PRODUCTION.into()),
        ),
    ]
}

/// The left panel's tree with a menu open, for a second language. Leaves the panel open.
pub fn tree_brief_steps(tag: &str) -> Vec<TestStep> {
    vec![
        toggle_tree_panel(),
        shot(tag, "tree-01-unfolded"),
        tree(
            "Select a profile",
            SshProfileTreeAction::ClickRow(profile_row(PROFILE_WEB_1)),
        ),
        TestStep::new("Right-click the profile")
            .with_right_click_on_saved_position(TREE_SELECTED_ROW)
            .set_post_step_pause(SETTLE),
        shot(tag, "tree-06-profile-menu"),
        close_tree_menu(),
        tree(
            "Select a group",
            SshProfileTreeAction::ClickRow(group_row(GROUP_LAB)),
        ),
        tree(
            "Unfold it again",
            SshProfileTreeAction::ClickRow(group_row(GROUP_LAB)),
        ),
        TestStep::new("Right-click the group")
            .with_right_click_on_saved_position(TREE_SELECTED_ROW)
            .set_post_step_pause(SETTLE),
        shot(tag, "tree-07-group-menu"),
        close_tree_menu(),
        tree(
            "Ask to delete a profile",
            SshProfileTreeAction::AskDeleteProfile(PROFILE_WEB_1.into()),
        ),
        shot(tag, "tree-08-delete-profile-question"),
        tree(
            "Leave the question",
            SshProfileTreeAction::Confirm(ConfirmationChoice::Dismiss),
        ),
    ]
}

/// The tree and the settings page with no profile at all. The profiles stay removed.
pub fn empty_state_steps(tag: &str) -> Vec<TestStep> {
    vec![
        clear_profiles(),
        shot(tag, "empty-01-settings-page"),
        open_selector(),
        shot(tag, "empty-02-selector"),
        close_selector(),
        // The tree is in the left panel of a terminal tab.
        workspace("Show the first tab", WorkspaceAction::ActivateTab(0)),
        TestStep::new("Open the profile tree")
            .with_action(|app, window_id, _| {
                let workspace = workspace_view(app, window_id);
                workspace.update(app, |workspace, ctx| workspace.show_ssh_profile_tree(ctx));
            })
            .set_post_step_pause(SETTLE),
        shot(tag, "empty-03-tree"),
    ]
}

fn open_selector() -> TestStep {
    workspace(
        "Open the profile selector",
        WorkspaceAction::OpenSshProfileSelector,
    )
}

fn close_selector() -> TestStep {
    selector("Close the selector", SshProfileSelectorAction::Close)
}

/// The profile selector: nothing typed, a row reached with the arrow keys, a filter with
/// and without matches, an address for quick connect, and the question before a whole
/// group is opened. Leaves the selector closed.
pub fn selector_steps(tag: &str) -> Vec<TestStep> {
    vec![
        open_selector(),
        shot(tag, "selector-01-empty-filter"),
        press(&["down", "down", "down", "down"]),
        shot(tag, "selector-02-row-reached-with-arrows"),
        type_text("web"),
        shot(tag, "selector-03-filter-with-matches"),
        close_selector(),
        open_selector(),
        type_text("zzzz"),
        shot(tag, "selector-04-filter-without-match"),
        close_selector(),
        open_selector(),
        type_text("admin@203.0.113.9:2222"),
        shot(tag, "selector-05-quick-connect-address"),
        close_selector(),
        open_selector(),
        // A port that is none: Enter on the quick-connect row says so.
        type_text("admin@203.0.113.9:99999"),
        press(&["enter"]),
        shot(tag, "selector-05b-could-not-parse"),
        close_selector(),
        open_selector(),
        press(&["up"]),
        shot(tag, "selector-07-scrolled-to-the-last-row"),
        close_selector(),
        open_selector(),
        on_view::<SshProfileSelector, _>("Choose a row that opens a group", |selector, ctx| {
            if !selector.choose_first_open_group_row(ctx) {
                log::error!("ssh profiles ui: the selector lists no row that opens a group");
            }
        }),
        shot(tag, "selector-06-open-group-question"),
        selector(
            "Leave the question",
            SshProfileSelectorAction::CancelOpenGroup,
        ),
        close_selector(),
    ]
}

/// The selector with nothing typed and with its question, for a second language or size.
pub fn selector_brief_steps(tag: &str) -> Vec<TestStep> {
    vec![
        open_selector(),
        shot(tag, "selector-01-empty-filter"),
        on_view::<SshProfileSelector, _>("Choose a row that opens a group", |selector, ctx| {
            if !selector.choose_first_open_group_row(ctx) {
                log::error!("ssh profiles ui: the selector lists no row that opens a group");
            }
        }),
        shot(tag, "selector-06-open-group-question"),
        selector(
            "Leave the question",
            SshProfileSelectorAction::CancelOpenGroup,
        ),
        close_selector(),
    ]
}

fn edit_stored_profile(id: &'static str) -> TestStep {
    workspace_with("Edit a profile", move |profiles| {
        profiles.document().profile(id).cloned().map(|profile| {
            WorkspaceAction::EditSshProfile(Box::new(SshEditTarget::Profile(profile)))
        })
    })
}

fn edit_new_profile() -> TestStep {
    workspace_with("Edit a new profile", |profiles| {
        let profile = profiles.document().new_profile_from(&template_profile());
        Some(WorkspaceAction::EditSshProfile(Box::new(
            SshEditTarget::Profile(profile),
        )))
    })
}

fn edit_group(id: &'static str) -> TestStep {
    workspace_with("Edit a group", move |profiles| {
        profiles
            .document()
            .group(id)
            .cloned()
            .map(|group| WorkspaceAction::EditSshProfile(Box::new(SshEditTarget::Group(group))))
    })
}

fn edit_global_defaults() -> TestStep {
    workspace(
        "Edit the global defaults",
        WorkspaceAction::EditSshProfile(Box::new(SshEditTarget::GlobalDefaults)),
    )
}

/// Closes the editor whether or not something was changed in it.
fn close_editor() -> Vec<TestStep> {
    vec![
        editor("Cancel the editor", SshProfileEditorAction::Cancel),
        editor("Discard the changes", SshProfileEditorAction::ConfirmAccept),
    ]
}

const EDITOR_TABS: [(EditorTab, &str); 7] = [
    (EditorTab::General, "general"),
    (EditorTab::Ports, "ports"),
    (EditorTab::Advanced, "advanced"),
    (EditorTab::Ciphers, "ciphers"),
    (EditorTab::Colors, "colors"),
    (EditorTab::LoginScripts, "login-scripts"),
    (EditorTab::Input, "input"),
];

/// A picture of each tab of the editor as it is open, and of each tab again after the
/// wheel was turned over its content, for what lies below the fold.
fn editor_tab_shots(tag: &str, target: &str) -> Vec<TestStep> {
    let mut steps = Vec::new();
    for (index, (tab, name)) in EDITOR_TABS.into_iter().enumerate() {
        let number = index + 1;
        steps.push(editor(
            &format!("Show the tab {name}"),
            SshProfileEditorAction::SelectTab(tab),
        ));
        steps.push(shot(tag, &format!("editor-{target}-{number:02}-{name}")));
        steps.push(scroll_editor(SCROLLED));
        steps.push(shot(
            tag,
            &format!("editor-{target}-{number:02}-{name}-scrolled"),
        ));
        steps.push(scroll_editor(0.));
    }
    steps.push(editor(
        "Back to the first tab",
        SshProfileEditorAction::SelectTab(EditorTab::General),
    ));
    steps
}

/// The editor on a profile with everything set, tab by tab; its icon browser, shared
/// credential manager, prompts and questions; on a new profile with its mistakes shown; on
/// a group and on the global defaults. Leaves the editor closed.
pub fn editor_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = vec![edit_stored_profile(PROFILE_WEB_1)];
    steps.extend(editor_tab_shots(tag, "profile"));
    steps.extend([
        on_view::<SshProfileEditor, _>("Open the list of groups", |editor, ctx| {
            editor.toggle_group_list(ctx)
        }),
        shot(tag, "editor-profile-07b-group-list-open"),
        on_view::<SshProfileEditor, _>("Close the list of groups", |editor, ctx| {
            editor.toggle_group_list(ctx)
        }),
        editor(
            "Show the colour schemes",
            SshProfileEditorAction::SelectTab(EditorTab::Colors),
        ),
        editor(
            "Choose a colour scheme",
            SshProfileEditorAction::SetColorScheme("Dracula".into()),
        ),
        shot(tag, "editor-profile-07c-color-scheme-chosen"),
        editor(
            "Back to the app's colours",
            SshProfileEditorAction::SetColorScheme(String::new()),
        ),
        editor(
            "Back to the first tab",
            SshProfileEditorAction::SelectTab(EditorTab::General),
        ),
        editor("Open the icons", SshProfileEditorAction::ToggleIconBrowser),
        shot(tag, "editor-profile-08-icon-browser"),
        type_text("u"),
        shot(tag, "editor-profile-09-icon-browser-filtered"),
        editor("Close the icons", SshProfileEditorAction::ToggleIconBrowser),
        editor(
            "Manage the shared credentials",
            SshProfileEditorAction::ManageCredentials,
        ),
        shot(tag, "editor-profile-10-credential-manager"),
        editor(
            "Select the key credential",
            SshProfileEditorAction::CredentialSelect(1),
        ),
        shot(tag, "editor-profile-11-credential-manager-key"),
        editor(
            "Ask to delete the credential",
            SshProfileEditorAction::CredentialDelete,
        ),
        shot(tag, "editor-profile-12-credential-delete-question"),
        editor("Keep the credential", SshProfileEditorAction::ConfirmCancel),
        editor(
            "Leave the credentials",
            SshProfileEditorAction::CredentialsCancel,
        ),
        editor("Set the password", SshProfileEditorAction::SetPassword),
        type_text("hunter2"),
        shot(tag, "editor-profile-13-password-prompt"),
        editor("Leave the prompt", SshProfileEditorAction::PromptCancel),
        editor("Name a new group", SshProfileEditorAction::NewGroup),
        type_text("Clients"),
        shot(tag, "editor-profile-14-new-group-prompt"),
        editor("Leave the prompt", SshProfileEditorAction::PromptCancel),
        editor(
            "Ask to restore the defaults",
            SshProfileEditorAction::RestoreDefaults,
        ),
        shot(tag, "editor-profile-15-restore-defaults-question"),
        editor("Keep the settings", SshProfileEditorAction::ConfirmCancel),
        editor(
            "Change a setting",
            SshProfileEditorAction::Toggle(BoolField::SkipBanner),
        ),
        editor("Cancel with a change", SshProfileEditorAction::Cancel),
        shot(tag, "editor-profile-16-discard-changes-question"),
        editor("Discard the changes", SshProfileEditorAction::ConfirmAccept),
        edit_new_profile(),
        shot(tag, "editor-new-profile-01-general"),
        editor("Save without a host", SshProfileEditorAction::Save),
        shot(tag, "editor-new-profile-02-mistakes-shown"),
    ]);
    steps.extend(close_editor());
    steps.push(edit_group(GROUP_PRODUCTION));
    steps.extend(editor_tab_shots(tag, "group"));
    steps.extend(close_editor());
    steps.push(edit_global_defaults());
    steps.extend(editor_tab_shots(tag, "defaults"));
    steps.extend(close_editor());
    steps
}

/// The editor on the profile with everything set, tab by tab, and on a group's first tab:
/// for a second language or window size. Leaves the editor closed.
pub fn editor_brief_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = vec![edit_stored_profile(PROFILE_WEB_1)];
    steps.extend(editor_tab_shots(tag, "profile"));
    steps.extend([
        editor("Open the icons", SshProfileEditorAction::ToggleIconBrowser),
        shot(tag, "editor-profile-08-icon-browser"),
        editor("Close the icons", SshProfileEditorAction::ToggleIconBrowser),
        editor(
            "Manage the shared credentials",
            SshProfileEditorAction::ManageCredentials,
        ),
        shot(tag, "editor-profile-10-credential-manager"),
        editor(
            "Leave the credentials",
            SshProfileEditorAction::CredentialsCancel,
        ),
        editor(
            "Change a setting",
            SshProfileEditorAction::Toggle(BoolField::SkipBanner),
        ),
        editor("Cancel with a change", SshProfileEditorAction::Cancel),
        shot(tag, "editor-profile-16-discard-changes-question"),
        editor("Discard the changes", SshProfileEditorAction::ConfirmAccept),
        edit_group(GROUP_PRODUCTION),
        shot(tag, "editor-group-01-general"),
    ]);
    steps.extend(close_editor());
    steps
}

pub(super) fn open_settings_page() -> TestStep {
    workspace(
        "Open the settings on the SSH profiles",
        WorkspaceAction::OpenSshProfilesSettings,
    )
}

/// The settings page: the list, the "New" menu and the profiles a new one starts from, the
/// menus of a shown and a hidden profile, the row a new group is named in, a folded group,
/// the questions before deleting, and the Advanced tab with its question. Leaves the page
/// open on its first tab, and the profiles as seeded.
pub fn settings_steps(tag: &str) -> Vec<TestStep> {
    vec![
        open_settings_page(),
        shot(tag, "settings-01-profiles"),
        scroll_page(SCROLLED),
        shot(tag, "settings-02-profiles-scrolled"),
        scroll_page(0.),
        page("Open the New menu", SshProfilesPageAction::ToggleNewMenu),
        shot(tag, "settings-03-new-menu"),
        page(
            "Ask what the new profile starts from",
            SshProfilesPageAction::NewProfile,
        ),
        shot(tag, "settings-04-base-profile-picker"),
        page("Close the menus", SshProfilesPageAction::ToggleNewMenu),
        page(
            "Open a profile's menu",
            SshProfilesPageAction::ToggleProfileMenu(PROFILE_WEB_1.into()),
        ),
        shot(tag, "settings-05-profile-menu"),
        page(
            "Close it",
            SshProfilesPageAction::ToggleProfileMenu(PROFILE_WEB_1.into()),
        ),
        page(
            "Open a hidden profile's menu",
            SshProfilesPageAction::ToggleProfileMenu(PROFILE_OLD_NAS.into()),
        ),
        shot(tag, "settings-06-hidden-profile-menu"),
        page(
            "Close it",
            SshProfilesPageAction::ToggleProfileMenu(PROFILE_OLD_NAS.into()),
        ),
        on_view::<SshProfilesPageView, _>("Focus the filter", |page, ctx| page.focus_filter(ctx)),
        type_text("db"),
        shot(tag, "settings-06b-filter"),
        press(&["backspace", "backspace"]),
        page("Name a new group", SshProfilesPageAction::NewGroup),
        type_text("Clients"),
        shot(tag, "settings-07-new-group-name"),
        page("Leave the name", SshProfilesPageAction::CancelGroupName),
        page(
            "Fold a group",
            SshProfilesPageAction::ToggleGroup(GROUP_PRODUCTION.into()),
        ),
        shot(tag, "settings-08-group-folded"),
        page(
            "Unfold it",
            SshProfilesPageAction::ToggleGroup(GROUP_PRODUCTION.into()),
        ),
        page(
            "Ask to delete a profile",
            SshProfilesPageAction::DeleteProfile(PROFILE_WEB_1.into()),
        ),
        shot(tag, "settings-09-delete-profile-question"),
        page("Keep the profile", SshProfilesPageAction::ConfirmDecline),
        page(
            "Ask to delete a group",
            SshProfilesPageAction::DeleteGroup(GROUP_PRODUCTION.into()),
        ),
        shot(tag, "settings-10-delete-group-question"),
        page(
            "Go on to its profiles",
            SshProfilesPageAction::ConfirmAccept,
        ),
        shot(tag, "settings-11-delete-group-profiles-question"),
        // Declining this question still deletes the group, so the profiles are seeded again.
        page("Keep the profiles", SshProfilesPageAction::ConfirmDecline),
        seed_profiles(),
        page(
            "Show the Advanced tab",
            SshProfilesPageAction::SelectTab(PageTab::Advanced),
        ),
        shot(tag, "settings-12-advanced"),
        scroll_page(SCROLLED),
        shot(tag, "settings-13-advanced-scrolled"),
        scroll_page(0.),
        page(
            "Ask to restore the global defaults",
            SshProfilesPageAction::RestoreGlobalDefaults,
        ),
        shot(tag, "settings-14-restore-defaults-question"),
        page("Keep them", SshProfilesPageAction::ConfirmDecline),
        page(
            "Back to the Profiles tab",
            SshProfilesPageAction::SelectTab(PageTab::Profiles),
        ),
    ]
}

/// The settings page's two tabs and its "New" menu, for a second language or window size.
pub fn settings_brief_steps(tag: &str) -> Vec<TestStep> {
    vec![
        open_settings_page(),
        shot(tag, "settings-01-profiles"),
        page("Open the New menu", SshProfilesPageAction::ToggleNewMenu),
        shot(tag, "settings-03-new-menu"),
        page("Close the menus", SshProfilesPageAction::ToggleNewMenu),
        page(
            "Ask to delete a profile",
            SshProfilesPageAction::DeleteProfile(PROFILE_WEB_1.into()),
        ),
        shot(tag, "settings-09-delete-profile-question"),
        page("Keep the profile", SshProfilesPageAction::ConfirmDecline),
        page(
            "Show the Advanced tab",
            SshProfilesPageAction::SelectTab(PageTab::Advanced),
        ),
        shot(tag, "settings-12-advanced"),
        page(
            "Back to the Profiles tab",
            SshProfilesPageAction::SelectTab(PageTab::Profiles),
        ),
    ]
}

/// A question as ssh's askpass process brings it, for the profile `web-1`.
fn question(id: u64, prompt: SshPrompt, prefill: Option<&str>, remember: bool) -> Question {
    Question {
        id,
        token: "ssh-profiles-ui".into(),
        profile_name: "web-1".into(),
        prompt,
        prefill: prefill.map(str::to_string),
        // A slot of the in-memory kind is never written: every question here is declined.
        remember: remember.then(|| (PROFILE_WEB_1.to_string(), SecretKind::Password)),
    }
}

/// Has ssh ask `question`, takes the picture, types `typed` into its field and takes the
/// picture again when there is something to type, then declines the question.
fn ask_and_decline(
    tag: &str,
    name: &str,
    question: Question,
    typed: Option<&str>,
) -> Vec<TestStep> {
    let id = question.id;
    let mut steps = vec![
        TestStep::new(&format!("ssh asks: {name}"))
            .with_action(move |app, _, _| {
                let askpass = app.read(SshAskpass::handle);
                askpass.update(app, |askpass, ctx| {
                    // The answer is not waited for: the question is declined below.
                    let _ = askpass.ask_for_test(question.clone(), ctx);
                });
            })
            .set_post_step_pause(SETTLE),
        shot(tag, &format!("prompt-{name}")),
    ];
    if let Some(typed) = typed {
        steps.push(type_text(typed));
        steps.push(shot(tag, &format!("prompt-{name}-typed")));
    }
    steps.push(
        TestStep::new(&format!("Decline: {name}"))
            .with_action(move |app, _, _| {
                let askpass = app.read(SshAskpass::handle);
                askpass.update(app, |askpass, ctx| askpass.answer(id, None, false, ctx));
            })
            .set_post_step_pause(SETTLE),
    );
    steps
}

fn host_key_question(id: u64) -> Question {
    question(
        id,
        SshPrompt::HostKey {
            host: "web-1.example.com".into(),
            key_type: "ED25519".into(),
            fingerprint: "SHA256:Zx8kT1o0mJq3vN7yB2cR5dW9eF4gH6iK8lM0nP2qS4u".into(),
        },
        None,
        false,
    )
}

fn password_question(id: u64) -> Question {
    question(
        id,
        SshPrompt::Password {
            user: "deploy".into(),
            host: "web-1.example.com".into(),
        },
        None,
        true,
    )
}

fn ask_username(tag: &str) -> Vec<TestStep> {
    vec![
        on_view::<SshPromptView, _>("Ask who to log in as", |prompt, ctx| {
            let profile = SshProfiles::as_ref(ctx)
                .document()
                .profile(PROFILE_PI)
                .cloned()
                .unwrap_or_default();
            let request = UsernameRequest {
                profile_name: profile.name.clone(),
                host: profile.settings.host.clone().unwrap_or_default(),
                profile,
                note_recent: false,
                placement: Default::default(),
            };
            prompt.ask_username(request, ctx);
        }),
        shot(tag, "prompt-06-username"),
        type_text("pi"),
        shot(tag, "prompt-06-username-typed"),
        prompt("Decline to name a user", SshPromptAction::Cancel),
        // Declining tells the user that nobody was named.
        shot(tag, "prompt-07-no-username-toast"),
    ]
}

/// The dialogs for ssh's questions: an unknown host key, a password with the box that
/// remembers it, a saved password that was rejected, a passphrase, a question of
/// keyboard-interactive authentication, a yes-or-no question, and who to log in as.
pub fn prompt_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = Vec::new();
    steps.extend(ask_and_decline(
        tag,
        "01-host-key",
        host_key_question(1),
        None,
    ));
    steps.extend(ask_and_decline(
        tag,
        "02-password-with-remember",
        password_question(2),
        Some("correct horse"),
    ));
    steps.extend(ask_and_decline(
        tag,
        "02b-password-saved-one-rejected",
        question(
            3,
            SshPrompt::Password {
                user: "deploy".into(),
                host: "web-1.example.com".into(),
            },
            Some("old-password"),
            true,
        ),
        None,
    ));
    steps.extend(ask_and_decline(
        tag,
        "03-passphrase",
        question(
            4,
            SshPrompt::Passphrase {
                key: "/Users/sky/.ssh/id_ed25519".into(),
            },
            None,
            true,
        ),
        Some("open sesame"),
    ));
    steps.extend(ask_and_decline(
        tag,
        "04-keyboard-interactive",
        question(
            5,
            SshPrompt::Other {
                text: "(deploy@web-1.example.com) Verification code: ".into(),
            },
            None,
            false,
        ),
        Some("123456"),
    ));
    steps.extend(ask_and_decline(
        tag,
        "04b-keyboard-interactive-with-link",
        question(
            6,
            SshPrompt::Other {
                text: "Open https://login.example.com/device and enter the code shown there, \
                       then press Enter: "
                    .into(),
            },
            None,
            false,
        ),
        None,
    ));
    steps.extend(ask_and_decline(
        tag,
        "05-confirm",
        question(
            7,
            SshPrompt::Confirm {
                text: "Allow use of key /Users/sky/.ssh/id_ed25519?\nKey fingerprint \
                       SHA256:Zx8kT1o0mJq3vN7yB2cR5dW9eF4gH6iK8lM0nP2qS4u."
                    .into(),
            },
            None,
            false,
        ),
        None,
    ));
    steps.extend(ask_and_decline(
        tag,
        "05b-security-key",
        security_key_question(8),
        None,
    ));
    steps.extend(ask_username(tag));
    steps
}

/// ssh's request to touch the security key.
fn security_key_question(id: u64) -> Question {
    question(
        id,
        SshPrompt::SecurityKeyTouch {
            key_type: "ED25519-SK".into(),
            fingerprint: "SHA256:Zx8kT1o0mJq3vN7yB2cR5dW9eF4gH6iK8lM0nP2qS4u".into(),
        },
        None,
        false,
    )
}

/// The host-key, password and security-key dialogs, for a second language or window size.
pub fn prompt_brief_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = Vec::new();
    steps.extend(ask_and_decline(
        tag,
        "01-host-key",
        host_key_question(101),
        None,
    ));
    steps.extend(ask_and_decline(
        tag,
        "02-password-with-remember",
        password_question(102),
        None,
    ));
    steps.extend(ask_and_decline(
        tag,
        "03-security-key",
        security_key_question(103),
        None,
    ));
    steps
}

/// The dialog for a host whose key is not the one known for it. Answered with Disconnect,
/// which leaves the known key where it is.
pub fn changed_host_key_steps(tag: &str) -> Vec<TestStep> {
    vec![
        TestStep::new("ssh refuses a changed host key")
            .with_action(|app, _, _| {
                let askpass = app.read(SshAskpass::handle);
                askpass.update(app, |askpass, ctx| {
                    askpass.ask_changed_host_key(
                        ChangedHostKey {
                            host: "web-1.example.com".into(),
                            key_type: "ED25519".into(),
                            fingerprint: "SHA256:Qm4rT9w2LxA7uC1dZ6pYb3nV8sHk0eJgFiO5tRlNcXy"
                                .into(),
                            // No such file: nothing is read or removed.
                            known_hosts_file: "/nonexistent/known_hosts".into(),
                            line: 7,
                        },
                        "web-1".into(),
                        ctx,
                    );
                });
            })
            .set_post_step_pause(SETTLE),
        shot(tag, "prompt-08-changed-host-key"),
        TestStep::new("Stay disconnected")
            .with_action(|app, _, _| {
                let askpass = app.read(SshAskpass::handle);
                askpass.update(app, |askpass, ctx| {
                    if let Some(id) = askpass.first_changed_host_key().map(|question| question.id) {
                        askpass.choose_changed_host_key(id, ChangedHostKeyChoice::Disconnect, ctx);
                    }
                });
            })
            .set_post_step_pause(SETTLE),
    ]
}

pub(super) fn toolbar(name: &str, action: SshSessionToolbarAction) -> TestStep {
    act::<SshSessionToolbar>(name, action)
}

/// Does in the session toolbar what `action` gives for the host whose zmx sessions it lists.
pub(super) fn toolbar_on_listed_host(
    name: &str,
    action: impl Fn(ZmxHost) -> SshSessionToolbarAction + 'static,
) -> TestStep {
    on_view::<SshSessionToolbar, _>(name, move |toolbar, ctx| {
        if let Some(host) = toolbar.zmx_host_for_test(ctx) {
            toolbar.handle_action(&action(host), ctx);
        }
    })
}

/// The toolbar of a terminal that runs a profile's session: open and pinned, with its list
/// of forwarded ports, and after the session ended. No ssh is started: the first terminal
/// is shown as if the profile `web-1` ran in it. Expects a terminal tab in front.
pub fn session_toolbar_steps(tag: &str) -> Vec<TestStep> {
    vec![
        TestStep::new("Show a session as open in the terminal")
            .with_action(|app, window_id, _| {
                let Some(terminal) = first_view::<TerminalView>(app, window_id) else {
                    log::error!("ssh profiles ui: no terminal for the session toolbar");
                    return;
                };
                let connection = app.read(|ctx| {
                    let profile = SshProfiles::as_ref(ctx)
                        .document()
                        .profile(PROFILE_WEB_1)
                        .cloned()?;
                    prepare_connection(&profile, None, ctx).ok()
                });
                let Some((connection, _)) = connection else {
                    log::error!("ssh profiles ui: no connection for the session toolbar");
                    return;
                };
                let sessions = app.read(SshSessions::handle);
                sessions.update(app, |sessions, ctx| {
                    sessions.show_open_for_test(&terminal, connection, ctx);
                });
                let terminal_id = terminal.id();
                terminal.update(app, |view, ctx| {
                    let toolbar =
                        ctx.add_typed_action_view(|ctx| SshSessionToolbar::new(terminal_id, ctx));
                    view.set_ssh_session_toolbar(Some(toolbar), ctx);
                });
            })
            .set_post_step_pause(SETTLE),
        // The toolbar starts pinned, in a row of its own above the terminal.
        shot(tag, "session-01-toolbar-open"),
        toolbar("Open the ports", SshSessionToolbarAction::TogglePorts),
        shot(tag, "session-02-ports"),
        toolbar("Close the ports", SshSessionToolbarAction::ClosePorts),
        TestStep::new("Show the terminal as attached to a zmx session")
            .with_action(|app, window_id, _| {
                let Some(terminal) = first_view::<TerminalView>(app, window_id) else {
                    return;
                };
                let sessions = app.read(SshSessions::handle);
                sessions.update(app, |sessions, ctx| {
                    sessions.show_in_zmx_for_test(terminal.id(), "api", ctx);
                });
            })
            .set_post_step_pause(SETTLE),
        toolbar("Open the zmx sessions", SshSessionToolbarAction::ToggleZmx),
        // The listing would go over the session's connection, which the test has not.
        TestStep::new("Show the zmx sessions of the toolbar's host")
            .with_action(|app, window_id, _| {
                let Some(toolbar) = first_view::<SshSessionToolbar>(app, window_id) else {
                    log::error!("ssh profiles ui: no session toolbar for its zmx sessions");
                    return;
                };
                let Some(host) = app.read(|ctx| toolbar.as_ref(ctx).zmx_host_for_test(ctx)) else {
                    log::error!("ssh profiles ui: the session toolbar has no zmx host");
                    return;
                };
                let zmx = app.read(ZmxSessions::handle);
                let state = ZmxHostState {
                    listing: ZmxListing::Loaded(remote_zmx_sessions()),
                    ..Default::default()
                };
                zmx.update(app, |zmx, ctx| zmx.set_state_for_test(host, state, ctx));
            })
            .set_post_step_pause(SETTLE),
        shot(tag, "session-04-zmx-sessions"),
        TestStep::new("Point at a session that is not this tab's")
            .with_hover_over_saved_position(ZMX_SECOND_ROW)
            .set_post_step_pause(SETTLE),
        shot(tag, "session-05-zmx-session-hovered"),
        move_mouse_away(),
        toolbar_on_listed_host("Ask to end a session", |host| {
            SshSessionToolbarAction::AskKillZmx(host, "build".into())
        }),
        shot(tag, "session-06-zmx-kill-question"),
        toolbar("Leave the question", SshSessionToolbarAction::CancelKillZmx),
        toolbar_on_listed_host(
            "Try a name that cannot be one",
            SshSessionToolbarAction::CreateZmx,
        ),
        shot(tag, "session-07-zmx-invalid-name"),
        toolbar("Close the zmx sessions", SshSessionToolbarAction::CloseZmx),
        toolbar(
            "Open the toolbar's menu",
            SshSessionToolbarAction::ToggleMore,
        ),
        shot(tag, "session-09-toolbar-menu"),
        toolbar(
            "Close the toolbar's menu",
            SshSessionToolbarAction::ToggleMore,
        ),
        TestStep::new("Let the toolbar hide")
            .with_action(|app, _, _| {
                let settings = app.read(crate::settings::SshSettings::handle);
                settings.update(app, |settings, ctx| {
                    use ::settings::Setting as _;
                    let _ = settings.pin_session_toolbar.set_value(false, ctx);
                });
            })
            .set_post_step_pause(SETTLE),
        toolbar(
            "The pointer comes onto the tab bar",
            SshSessionToolbarAction::PointerOver(true),
        ),
        shot(tag, "session-08-toolbar-unpinned"),
        TestStep::new("The session ends")
            .with_action(|app, window_id, _| {
                let Some(terminal) = first_view::<TerminalView>(app, window_id) else {
                    return;
                };
                let sessions = app.read(SshSessions::handle);
                sessions.update(app, |sessions, ctx| {
                    sessions.show_ended_for_test(terminal.id(), ctx);
                });
            })
            .set_post_step_pause(SETTLE),
        shot(tag, "session-03-ended"),
        TestStep::new("Take the toolbar away")
            .with_action(|app, window_id, _| {
                if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                    terminal.update(app, |view, ctx| view.set_ssh_session_toolbar(None, ctx));
                }
            })
            .set_post_step_pause(SETTLE),
    ]
}

/// The position the toolbar's list saves for the row of the session `build`.
const ZMX_SECOND_ROW: &str = "ssh_toolbar_zmx_row_build";

/// The names of the zmx sessions the test creates on this computer, when it has zmx.
const LOCAL_ZMX_SESSIONS: [&str; 2] = ["zapng-shot-editor", "zapng-shot-logs"];

/// What a host's `zmx list` would give: three sessions, one with this tab and another
/// client in it, one busy with a build, one zmx cannot reach.
fn remote_zmx_sessions() -> Vec<SessionInfo> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default();
    zmx::parse_session_list(&format!(
        "\u{2192} name=api\tpid=4120\tclients=2\tcreated={}\tcwd=file://web-1/srv/api\tfg=cargo\n\
           name=build\tpid=4188\tclients=0\tcreated={}\tcwd=file://web-1/srv/api/target\tcmd=make release\n\
           name=logs\tpid=3011\tclients=1\tcreated={}\tcwd=file://web-1/var/log/nginx\tfg=tail\n\
           name=stale\terr=Timeout\tstatus=unreachable\n",
        now - 3 * 3600,
        now - 25 * 60,
        now - 2 * 86400,
    ))
}

/// Shows `sessions` as the listing of `host`, in place of what zmx would say.
fn show_zmx_sessions(host: ZmxHost, sessions: Vec<SessionInfo>) -> TestStep {
    TestStep::new("Show the zmx sessions of a host")
        .with_action(move |app, _, _| {
            let zmx = app.read(ZmxSessions::handle);
            let state = ZmxHostState {
                listing: ZmxListing::Loaded(sessions.clone()),
                ..Default::default()
            };
            let host = host.clone();
            zmx.update(app, |zmx, ctx| zmx.set_state_for_test(host, state, ctx));
        })
        .set_post_step_pause(SETTLE)
}

/// Runs `zmx` on this computer with `args`, the names taken as they are.
fn run_local_zmx(args: &[&str]) {
    let status = command::blocking::Command::new("zmx")
        .args(args)
        .env("ZMX_SESSION_PREFIX", "")
        .env_remove("ZMX_SESSION")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    if !matches!(status, Ok(status) if status.success()) {
        log::error!("ssh profiles ui: zmx {} failed: {status:?}", args.join(" "));
    }
}

/// The profile tree's zmx sessions: this computer's row with its sessions, real ones
/// created for the test when this computer has zmx, and a profile's sessions under its row,
/// shown as if listed. Expects the tree open; ends the sessions it created.
pub fn tree_zmx_steps(tag: &str) -> Vec<TestStep> {
    vec![
        on_view::<SshProfileTree, _>("Show the row of this computer", |tree, ctx| {
            tree.show_this_computer_for_test(ctx)
        }),
        TestStep::new("Create zmx sessions on this computer")
            .with_action(|_, _, _| {
                if installed_locally() {
                    for name in LOCAL_ZMX_SESSIONS {
                        run_local_zmx(&["run", name, "-d", "sleep", "600"]);
                    }
                } else {
                    log::info!("ssh profiles ui: no zmx here; this computer's sessions are shown");
                }
            })
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, "zmx-01-this-computer"),
        tree(
            "Show this computer's sessions",
            SshProfileTreeAction::ToggleZmx(ZmxHost::Local),
        )
        // A real listing runs zmx in the background.
        .set_post_step_pause(Duration::from_secs(2)),
        TestStep::new("Show sessions in place of this computer's, if it has no zmx")
            .with_action(|app, _, _| {
                if installed_locally() {
                    return;
                }
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_secs() as i64)
                    .unwrap_or_default();
                let home = std::env::var("HOME").unwrap_or_default();
                let sessions = zmx::parse_session_list(&format!(
                    "  name={}\tpid=501\tclients=1\tcreated={}\tcwd=file://here{home}/src\n\
                       name={}\tpid=502\tclients=0\tcreated={}\tcwd=file://here/var/log\n",
                    LOCAL_ZMX_SESSIONS[0],
                    now - 600,
                    LOCAL_ZMX_SESSIONS[1],
                    now - 7200,
                ));
                let zmx = app.read(ZmxSessions::handle);
                let state = ZmxHostState {
                    listing: ZmxListing::Loaded(sessions),
                    ..Default::default()
                };
                zmx.update(app, |zmx, ctx| {
                    zmx.set_state_for_test(ZmxHost::Local, state, ctx)
                });
            })
            .set_post_step_pause(SETTLE),
        shot(tag, "zmx-02-this-computer-sessions"),
        tree(
            "Show a profile's sessions",
            SshProfileTreeAction::ToggleZmx(ZmxHost::Profile(PROFILE_WEB_1.into())),
        ),
        show_zmx_sessions(
            ZmxHost::Profile(PROFILE_WEB_1.into()),
            remote_zmx_sessions(),
        ),
        shot(tag, "zmx-03-profile-sessions"),
        tree(
            "Ask to end a session",
            SshProfileTreeAction::AskKillZmx {
                host: ZmxHost::Profile(PROFILE_WEB_1.into()),
                session: "build".into(),
            },
        ),
        shot(tag, "zmx-04-kill-question"),
        tree(
            "Leave the question",
            SshProfileTreeAction::Confirm(ConfirmationChoice::Dismiss),
        ),
        tree(
            "Name a new session",
            SshProfileTreeAction::NewZmx(ZmxHost::Profile(PROFILE_WEB_1.into())),
        ),
        type_text("deploy"),
        shot(tag, "zmx-05-new-session-row"),
        press(&["escape"]),
        TestStep::new("Show a host that cannot be reached")
            .with_action(|app, _, _| {
                let zmx = app.read(ZmxSessions::handle);
                let state = ZmxHostState {
                    listing: ZmxListing::Failed(
                        "ssh: connect to host web-1.example.com port 2222: Operation timed out"
                            .into(),
                    ),
                    ..Default::default()
                };
                zmx.update(app, |zmx, ctx| {
                    zmx.set_state_for_test(ZmxHost::Profile(PROFILE_WEB_1.into()), state, ctx)
                });
            })
            .set_post_step_pause(SETTLE),
        shot(tag, "zmx-06-profile-unreachable"),
        tree(
            "Hide the profile's sessions",
            SshProfileTreeAction::ToggleZmx(ZmxHost::Profile(PROFILE_WEB_1.into())),
        ),
        tree(
            "Hide this computer's sessions",
            SshProfileTreeAction::ToggleZmx(ZmxHost::Local),
        ),
        TestStep::new("End the zmx sessions created here")
            .with_action(|_, _, _| {
                if installed_locally() {
                    for name in LOCAL_ZMX_SESSIONS {
                        run_local_zmx(&["kill", name]);
                    }
                }
            })
            .set_post_step_pause(SETTLE),
    ]
}

/// The SFTP pane after its connection failed. Nothing is connected to: the pane is opened
/// on a target without a host, which fails at once, and shown with what ssh says about a
/// host that does not answer.
pub fn sftp_failure_steps(tag: &str) -> Vec<TestStep> {
    vec![
        TestStep::new("Open an SFTP pane that cannot connect")
            .with_action(|app, window_id, _| {
                let workspace = workspace_view(app, window_id);
                workspace.update(app, |workspace, ctx| {
                    workspace.open_sftp_pane(SftpTarget::without_host(), ctx);
                });
            })
            // The toast of the failure leaves before the picture.
            .set_post_step_pause(Duration::from_secs(8)),
        on_view::<SftpBrowserView, _>("Show ssh's reason", |pane, ctx| {
            pane.connection = ConnectionState::Failed(
                "ssh: connect to host web-1.example.com port 2222: Operation timed out".into(),
            );
            ctx.notify();
        }),
        shot(tag, "sftp-01-connection-failed"),
    ]
}
