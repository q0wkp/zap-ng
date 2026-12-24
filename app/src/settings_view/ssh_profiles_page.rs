// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The settings page "SSH profiles": the SSH profiles in their groups, with a
//! filter and the controls that create, run, copy, hide and delete them, and the options of
//! the profile manager and of SSH connections as a whole. The page follows the profile
//! settings of Tabby (https://github.com/Eugeny/tabby).

use std::collections::HashMap;
use std::sync::Arc;

use ::settings::Setting as _;
use pathfinder_geometry::vector::vec2f;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::Fill as ThemeFill;
use warp_errors::report_if_error;
use warpui::elements::{
    ChildAnchor, ChildView, ClippedScrollStateHandle, ClippedScrollable, ConstrainedBox, Container,
    CornerRadius, CrossAxisAlignment, Dismiss, Element, Empty, Fill, Flex, Hoverable,
    MainAxisAlignment, MainAxisSize, MouseStateHandle, OffsetPositioning, ParentAnchor,
    ParentElement, ParentOffsetBounds, Radius, ScrollbarWidth, Shrinkable, Stack, Text,
};
use warpui::keymap::FixedBinding;
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;
use warpui::ui_components::button::{ButtonVariant, TextAndIcon, TextAndIconAlignment};
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::ui_components::switch::SwitchStateHandle;
use warpui::{AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle};
use zap_ng_ssh_manager::profiles::{
    BUILT_IN_GROUP_ID, BaseChoice, GroupRow, IMPORTED_GROUP_NAME, ListOptions, ListRow,
    ManagerOptions, ProfileGroup, ProfileOrigin, ProfileRow, ProfileSettings, base_profile_choices,
    list_rows,
};

use super::settings_page::{
    MatchData, PageType, SettingsPageMeta, SettingsPageViewHandle, SettingsWidget,
    render_body_item, render_page_title,
};
use super::{LocalOnlyIconState, SettingsSection, ToggleState};
use crate::editor::{
    EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions, ValidInputType,
};
use crate::menu::{Event as MenuEvent, Menu, MenuItem, MenuItemFields, MenuVariant};
use crate::search_bar::SearchBar;
use crate::settings::{
    DEFAULT_SESSION_TOOLBAR_HIDE_DELAY_MS, SESSION_TOOLBAR_HIDE_DELAY_MS_RANGE, SshSettings,
};
use crate::ssh_profiles::icons::{group_icon, icon_by_name, profile_icon, tint};
use crate::ssh_profiles::memory::memory_path_of_profile;
use crate::ssh_profiles::{LoadError, SshEditTarget, SshProfiles, SshProfilesEvent, widgets};
use crate::ui_components::buttons::icon_button_with_color;
use crate::ui_components::dialog::{Dialog, dialog_styles};
use crate::ui_components::tab_selector::{SettingsTab, render_tab_selector};
use crate::workspace::WorkspaceAction;

/// The most recent profiles the selector can be told to list.
pub(crate) const MAX_RECENT_PROFILES: usize = 99;

/// How far each level of the tree stands in from the one above it.
/// In the key bindings' context while the page asks a question.
const ASKING_CONTEXT: &str = "SshProfilesSettingsPageAsking";

/// Escape leaves a question of the page as its Cancel or Keep button does.
pub fn init(app: &mut AppContext) {
    use warpui::keymap::macros::*;

    app.register_fixed_bindings([FixedBinding::new(
        "escape",
        SshProfilesPageAction::ConfirmDecline,
        id!(SshProfilesPageView::ui_name()) & id!(ASKING_CONTEXT),
    )]);
}

const INDENT: f32 = 16.;
const ROW_ICON_SIZE: f32 = 14.;
/// The room the buttons of a row take, kept free in every row so that the row's texts do not
/// move when the buttons appear.
const ROW_BUTTONS_WIDTH: f32 = 56.;
const ROW_MENU_WIDTH: f32 = 220.;
const BASE_MENU_WIDTH: f32 = 480.;
/// Room for about ten profiles before the list scrolls.
const BASE_MENU_HEIGHT: f32 = 340.;
/// The side of the dimming layer under a question: larger than any window.
const BACKDROP_SIZE: f32 = 20000.;
const OPTION_INPUT_WIDTH: f32 = 240.;
const GROUP_NAME_INPUT_WIDTH: f32 = 280.;
const DIALOG_WIDTH: f32 = 420.;
const BUTTON_PADDING: f32 = 6.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageTab {
    Profiles,
    Advanced,
}

/// What a menu hangs from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum MenuAnchor {
    /// The "New" button.
    New,
    /// The "⋮" button of the profile with this id.
    Profile(String),
}

/// A question asked before something is deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Confirmation {
    DeleteProfile {
        id: String,
        name: String,
    },
    DeleteGroup {
        id: String,
        name: String,
    },
    /// Whether the profiles of the group being deleted go with it.
    GroupProfiles {
        id: String,
    },
    /// Emptying the defaults of every profile.
    RestoreDefaults,
}

/// An entry of a profile's "⋮" menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProfileMenuEntry {
    /// Opens the editor on the profile; only for one of the user's own.
    Edit,
    Run,
    /// Connects in a pane split off the focused one, which from here is the settings.
    RunInSplitPane,
    /// Opens the profile's SFTP file browser.
    Sftp,
    Duplicate,
    /// What "Duplicate" is named for a profile that cannot be edited itself.
    NewFromThis,
    /// Opens the memory file of the profile's host.
    Memory,
    Hide,
    Show,
    Delete,
}

/// The entries of a profile's menu, top to bottom. Only a stored profile can be deleted.
pub(crate) fn profile_menu_entries(row: &ProfileRow) -> Vec<ProfileMenuEntry> {
    let stored = row.origin == ProfileOrigin::Stored;
    let mut entries = Vec::new();
    if stored {
        entries.push(ProfileMenuEntry::Edit);
    }
    entries.extend([
        ProfileMenuEntry::Run,
        ProfileMenuEntry::RunInSplitPane,
        ProfileMenuEntry::Sftp,
        if stored {
            ProfileMenuEntry::Duplicate
        } else {
            ProfileMenuEntry::NewFromThis
        },
    ]);
    // The program's own template is no host.
    if row.origin != ProfileOrigin::BuiltIn {
        entries.push(ProfileMenuEntry::Memory);
    }
    entries.push(if row.hidden {
        ProfileMenuEntry::Show
    } else {
        ProfileMenuEntry::Hide
    });
    if stored {
        entries.push(ProfileMenuEntry::Delete);
    }
    entries
}

/// The number typed into "Show recent profiles in selector", if it is one the option takes.
pub(crate) fn parse_recent_count(text: &str) -> Option<usize> {
    let count: usize = text.trim().parse().ok()?;
    (count <= MAX_RECENT_PROFILES).then_some(count)
}

/// The wait typed into the session toolbar's hide delay, in milliseconds, if it is one the
/// setting takes.
pub(crate) fn parse_hide_delay_ms(text: &str) -> Option<u64> {
    let delay: u64 = text.trim().parse().ok()?;
    SESSION_TOOLBAR_HIDE_DELAY_MS_RANGE
        .contains(&delay)
        .then_some(delay)
}

#[derive(Clone, Debug, PartialEq)]
pub enum SshProfilesPageAction {
    SelectTab(PageTab),
    ToggleNewMenu,
    /// Ask which profile the new one starts from.
    NewProfile,
    /// Open the editor on a copy of the profile with this id.
    NewProfileFrom(String),
    /// Ask for the new group's name.
    NewGroup,
    CommitGroupName,
    CancelGroupName,
    ToggleGroup(String),
    EditGroup(String),
    DeleteGroup(String),
    ClickProfile(String),
    Launch(String),
    /// Connects to the profile of that id in a pane split off the focused one.
    LaunchInSplitPane(String),
    /// Opens the SFTP file browser of the profile of that id.
    OpenSftp(String),
    /// Opens the memory file of the host of the profile of that id.
    EditMemory(String),
    ToggleProfileMenu(String),
    SetHidden {
        id: String,
        hidden: bool,
    },
    DeleteProfile(String),
    /// The question's button that deletes.
    ConfirmAccept,
    /// The question's other button, which is also what dismissing it means.
    ConfirmDecline,
    ToggleShowBuiltinProfiles,
    ToggleWarnOnClose,
    /// Keeps the session toolbar in view, or lets it hide until the pointer is on the tab bar.
    TogglePinSessionToolbar,
    /// Whether the session toolbar slides when it comes and goes.
    ToggleAnimateSessionToolbar,
    /// Whether Reconnect in the session toolbar asks first.
    ToggleConfirmReconnect,
    /// Whether Disconnect in the session toolbar asks first.
    ToggleConfirmDisconnect,
    ToggleVerifyHostKeys,
    EditGlobalDefaults,
    RestoreGlobalDefaults,
}

/// What the controls of one row keep between frames.
#[derive(Clone, Default)]
struct RowStates {
    row: MouseStateHandle,
    /// Launch for a profile, edit for a group.
    first: MouseStateHandle,
    /// The menu for a profile, delete for a group.
    second: MouseStateHandle,
}

pub struct SshProfilesPageView {
    page: PageType<Self>,
    tab: PageTab,
    profiles_tab_state: MouseStateHandle,
    advanced_tab_state: MouseStateHandle,

    filter_editor: ViewHandle<EditorView>,
    filter_bar: ViewHandle<SearchBar>,
    filter: String,
    /// The list as it is shown, rebuilt when the profiles, the folded groups or the filter
    /// change.
    rows: Vec<ListRow>,
    row_states: HashMap<String, RowStates>,
    list_scroll_state: ClippedScrollStateHandle,
    advanced_scroll_state: ClippedScrollStateHandle,

    new_button_state: MouseStateHandle,
    /// The "New" menu and a profile's "⋮" menu.
    menu: ViewHandle<Menu<SshProfilesPageAction>>,
    menu_anchor: Option<MenuAnchor>,
    /// The profiles a new one can start from, the second step of "New".
    base_menu: ViewHandle<Menu<SshProfilesPageAction>>,
    base_menu_open: bool,

    /// Whether the name of a new group is being asked for.
    naming_group: bool,
    group_name_editor: ViewHandle<EditorView>,
    group_name_create_state: MouseStateHandle,
    group_name_cancel_state: MouseStateHandle,

    confirmation: Option<Confirmation>,
    confirm_accept_state: MouseStateHandle,
    confirm_decline_state: MouseStateHandle,

    recent_editor: ViewHandle<EditorView>,
    agent_path_editor: ViewHandle<EditorView>,
    x11_display_editor: ViewHandle<EditorView>,
    toolbar_hide_delay_editor: ViewHandle<EditorView>,
    pin_toolbar_switch: SwitchStateHandle,
    animate_toolbar_switch: SwitchStateHandle,
    confirm_reconnect_switch: SwitchStateHandle,
    confirm_disconnect_switch: SwitchStateHandle,
    show_builtin_switch: SwitchStateHandle,
    warn_on_close_switch: SwitchStateHandle,
    verify_host_keys_switch: SwitchStateHandle,
    defaults_button_state: MouseStateHandle,
    restore_defaults_state: MouseStateHandle,
}

fn group_key(id: &str) -> String {
    format!("g:{id}")
}

fn profile_key(id: &str) -> String {
    format!("p:{id}")
}

/// A one-line text field in the interface's font.
fn option_editor(
    placeholder: String,
    valid_input_type: ValidInputType,
    max_buffer_len: Option<usize>,
    ctx: &mut ViewContext<SshProfilesPageView>,
) -> ViewHandle<EditorView> {
    ctx.add_typed_action_view(move |ctx| {
        let options = {
            let appearance = Appearance::as_ref(ctx);
            SingleLineEditorOptions {
                text: TextOptions::ui_text(Some(appearance.ui_font_size()), appearance),
                valid_input_type,
                max_buffer_len,
                ..Default::default()
            }
        };
        let mut editor = EditorView::single_line(options, ctx);
        editor.set_placeholder_text(placeholder, ctx);
        editor
    })
}

impl SshProfilesPageView {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        ctx.subscribe_to_model(&SshProfiles::handle(ctx), |me, _, event, ctx| {
            match event {
                SshProfilesEvent::Changed => {
                    me.refresh_rows(ctx);
                    me.sync_option_editors(ctx);
                }
                SshProfilesEvent::StateChanged => me.refresh_rows(ctx),
                SshProfilesEvent::MemoryChanged => {}
            }
            ctx.notify();
        });

        let filter_editor = option_editor(
            crate::t!("ssh-profiles-settings-filter"),
            ValidInputType::All,
            None,
            ctx,
        );
        ctx.subscribe_to_view(&filter_editor, |me, _, event, ctx| {
            if let EditorEvent::Edited(_) = event {
                let filter = me.filter_editor.as_ref(ctx).buffer_text(ctx);
                if filter != me.filter {
                    me.filter = filter;
                    me.refresh_rows(ctx);
                    ctx.notify();
                }
            }
        });
        let filter_bar = {
            let editor = filter_editor.clone();
            ctx.add_typed_action_view(|_| SearchBar::new(editor))
        };

        let menu: ViewHandle<Menu<SshProfilesPageAction>> = ctx.add_typed_action_view(|_| {
            Menu::new()
                .with_width(ROW_MENU_WIDTH)
                .prevent_interaction_with_other_elements()
                .with_drop_shadow()
        });
        ctx.subscribe_to_view(&menu, |me, _, event, ctx| {
            if let MenuEvent::Close { .. } = event {
                me.menu_anchor = None;
                ctx.notify();
            }
        });
        let base_menu: ViewHandle<Menu<SshProfilesPageAction>> = ctx.add_typed_action_view(|_| {
            let mut menu = Menu::new()
                .with_width(BASE_MENU_WIDTH)
                .with_menu_variant(MenuVariant::scrollable())
                .prevent_interaction_with_other_elements()
                .with_drop_shadow();
            menu.set_height(BASE_MENU_HEIGHT);
            menu
        });
        ctx.subscribe_to_view(&base_menu, |me, _, event, ctx| {
            if let MenuEvent::Close { .. } = event {
                me.base_menu_open = false;
                ctx.notify();
            }
        });

        let group_name_editor = option_editor(
            crate::t!("ssh-profiles-settings-group-name"),
            ValidInputType::All,
            None,
            ctx,
        );
        ctx.subscribe_to_view(&group_name_editor, |me, _, event, ctx| match event {
            EditorEvent::Enter => me.commit_group_name(ctx),
            EditorEvent::Escape => me.cancel_group_name(ctx),
            _ => {}
        });

        let recent_editor = option_editor(
            ManagerOptions::default().show_recent_profiles.to_string(),
            ValidInputType::PositiveInteger,
            Some(MAX_RECENT_PROFILES.to_string().len()),
            ctx,
        );
        ctx.subscribe_to_view(&recent_editor, |me, _, event, ctx| match event {
            EditorEvent::Edited(_) => {
                let text = me.recent_editor.as_ref(ctx).buffer_text(ctx);
                if let Some(count) = parse_recent_count(&text) {
                    me.change_options(ctx, |options| options.show_recent_profiles = count);
                }
            }
            // A field left empty shows the number that is in force again.
            EditorEvent::Blurred => me.sync_option_editors(ctx),
            _ => {}
        });

        let toolbar_hide_delay_editor = option_editor(
            DEFAULT_SESSION_TOOLBAR_HIDE_DELAY_MS.to_string(),
            ValidInputType::PositiveInteger,
            Some(SESSION_TOOLBAR_HIDE_DELAY_MS_RANGE.end().to_string().len()),
            ctx,
        );
        ctx.subscribe_to_view(
            &toolbar_hide_delay_editor,
            |me, _, event, ctx| match event {
                EditorEvent::Edited(_) => {
                    let text = me.toolbar_hide_delay_editor.as_ref(ctx).buffer_text(ctx);
                    if let Some(delay) = parse_hide_delay_ms(&text)
                        && delay
                            != *SshSettings::as_ref(ctx)
                                .session_toolbar_hide_delay_ms
                                .value()
                    {
                        SshSettings::handle(ctx).update(ctx, |settings, ctx| {
                            report_if_error!(
                                settings.session_toolbar_hide_delay_ms.set_value(delay, ctx)
                            );
                        });
                    }
                }
                // A field left empty shows the wait that is in force again.
                EditorEvent::Blurred => me.sync_option_editors(ctx),
                _ => {}
            },
        );
        // The toolbar's settings also change in the settings file.
        ctx.subscribe_to_model(&SshSettings::handle(ctx), |me, _, _, ctx| {
            me.sync_option_editors(ctx);
            ctx.notify();
        });

        let agent_placeholder = match std::env::var("SSH_AUTH_SOCK") {
            Ok(path) if !path.is_empty() => path,
            _ => "$SSH_AUTH_SOCK".to_string(),
        };
        let agent_path_editor = option_editor(
            crate::t!(
                "ssh-profiles-settings-default-placeholder",
                value = agent_placeholder
            ),
            ValidInputType::All,
            None,
            ctx,
        );
        ctx.subscribe_to_view(&agent_path_editor, |me, _, event, ctx| {
            if let EditorEvent::Edited(_) = event {
                let text = me.agent_path_editor.as_ref(ctx).buffer_text(ctx);
                me.change_options(ctx, |options| options.agent_path = text.trim().to_string());
            }
        });

        let display_placeholder = match std::env::var("DISPLAY") {
            Ok(display) if !display.is_empty() => display,
            _ => "/tmp/.X11-unix/X0".to_string(),
        };
        let x11_display_editor = option_editor(display_placeholder, ValidInputType::All, None, ctx);
        ctx.subscribe_to_view(&x11_display_editor, |me, _, event, ctx| {
            if let EditorEvent::Edited(_) = event {
                let text = me.x11_display_editor.as_ref(ctx).buffer_text(ctx);
                me.change_options(ctx, |options| options.x11_display = text.trim().to_string());
            }
        });

        let mut view = Self {
            page: PageType::new_monolith(SshProfilesWidget, None, false),
            tab: PageTab::Profiles,
            profiles_tab_state: Default::default(),
            advanced_tab_state: Default::default(),
            filter_editor,
            filter_bar,
            filter: String::new(),
            rows: Vec::new(),
            row_states: HashMap::new(),
            list_scroll_state: Default::default(),
            advanced_scroll_state: Default::default(),
            new_button_state: Default::default(),
            menu,
            menu_anchor: None,
            base_menu,
            base_menu_open: false,
            naming_group: false,
            group_name_editor,
            group_name_create_state: Default::default(),
            group_name_cancel_state: Default::default(),
            confirmation: None,
            confirm_accept_state: Default::default(),
            confirm_decline_state: Default::default(),
            recent_editor,
            agent_path_editor,
            x11_display_editor,
            toolbar_hide_delay_editor,
            pin_toolbar_switch: Default::default(),
            animate_toolbar_switch: Default::default(),
            confirm_reconnect_switch: Default::default(),
            confirm_disconnect_switch: Default::default(),
            show_builtin_switch: Default::default(),
            warn_on_close_switch: Default::default(),
            verify_host_keys_switch: Default::default(),
            defaults_button_state: Default::default(),
            restore_defaults_state: Default::default(),
        };
        view.refresh_rows(ctx);
        view.sync_option_editors(ctx);
        view
    }

    /// Builds the list again from the profiles, the folded groups and the filter, keeping the
    /// mouse state of the rows that stay.
    fn refresh_rows(&mut self, ctx: &mut ViewContext<Self>) {
        let profiles = SshProfiles::as_ref(ctx);
        self.rows = list_rows(
            profiles.document(),
            profiles.builtins(),
            profiles.state(),
            ListOptions {
                filter: self.filter.trim(),
                show_hidden: true,
                keep_empty_groups: true,
            },
        );
        let keys: Vec<String> = self
            .rows
            .iter()
            .map(|row| match row {
                ListRow::Group(group) => group_key(&group.id),
                ListRow::Profile(row) => profile_key(&row.profile.id),
            })
            .collect();
        self.row_states.retain(|key, _| keys.contains(key));
        for key in keys {
            self.row_states.entry(key).or_default();
        }
    }

    /// Shows the options as they are stored in the fields the user is not typing in.
    fn sync_option_editors(&mut self, ctx: &mut ViewContext<Self>) {
        let options = SshProfiles::as_ref(ctx).document().options.clone();
        let recent = self.recent_editor.as_ref(ctx);
        if !recent.is_focused()
            && parse_recent_count(&recent.buffer_text(ctx)) != Some(options.show_recent_profiles)
        {
            let text = options.show_recent_profiles.to_string();
            self.recent_editor
                .update(ctx, |editor, ctx| editor.set_buffer_text(&text, ctx));
        }
        let delay = *SshSettings::as_ref(ctx)
            .session_toolbar_hide_delay_ms
            .value();
        let shown = self.toolbar_hide_delay_editor.as_ref(ctx);
        if !shown.is_focused() && parse_hide_delay_ms(&shown.buffer_text(ctx)) != Some(delay) {
            let text = delay.to_string();
            self.toolbar_hide_delay_editor
                .update(ctx, |editor, ctx| editor.set_buffer_text(&text, ctx));
        }
        for (editor, value) in [
            (&self.agent_path_editor, &options.agent_path),
            (&self.x11_display_editor, &options.x11_display),
        ] {
            let shown = editor.as_ref(ctx);
            if !shown.is_focused() && shown.buffer_text(ctx).trim() != value {
                editor.update(ctx, |editor, ctx| editor.set_buffer_text(value, ctx));
            }
        }
    }

    /// Changes the options and writes them, unless the change leaves them as they are.
    fn change_options(
        &mut self,
        ctx: &mut ViewContext<Self>,
        change: impl FnOnce(&mut ManagerOptions),
    ) {
        let mut options = SshProfiles::as_ref(ctx).document().options.clone();
        change(&mut options);
        if options == SshProfiles::as_ref(ctx).document().options {
            return;
        }
        SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
            profiles.update(ctx, |document| document.options = options);
        });
    }

    fn profile_row(&self, id: &str) -> Option<&ProfileRow> {
        self.rows.iter().find_map(|row| match row {
            ListRow::Profile(row) if row.profile.id == id => Some(row),
            _ => None,
        })
    }

    fn close_menus(&mut self) {
        self.menu_anchor = None;
        self.base_menu_open = false;
    }

    fn open_menu(
        &mut self,
        anchor: MenuAnchor,
        items: Vec<MenuItem<SshProfilesPageAction>>,
        ctx: &mut ViewContext<Self>,
    ) {
        self.close_menus();
        self.menu.update(ctx, |menu, ctx| {
            menu.set_items(items, ctx);
            ctx.notify();
        });
        self.menu_anchor = Some(anchor);
        ctx.focus(&self.menu);
    }

    fn new_menu_items() -> Vec<MenuItem<SshProfilesPageAction>> {
        vec![
            MenuItemFields::new(crate::t!("ssh-profiles-settings-new-profile"))
                .with_icon(Icon::Server01)
                .with_on_select_action(SshProfilesPageAction::NewProfile)
                .into_item(),
            MenuItemFields::new(crate::t!("ssh-profiles-settings-new-group"))
                .with_icon(Icon::Folder)
                .with_on_select_action(SshProfilesPageAction::NewGroup)
                .into_item(),
        ]
    }

    fn profile_menu_items(row: &ProfileRow) -> Vec<MenuItem<SshProfilesPageAction>> {
        let id = row.profile.id.clone();
        profile_menu_entries(row)
            .into_iter()
            .map(|entry| {
                let (label, icon, action) = match entry {
                    ProfileMenuEntry::Edit => (
                        crate::t!("ssh-profiles-settings-edit"),
                        Icon::Pencil,
                        SshProfilesPageAction::ClickProfile(id.clone()),
                    ),
                    ProfileMenuEntry::Run => (
                        crate::t!("ssh-profiles-settings-run"),
                        Icon::Play,
                        SshProfilesPageAction::Launch(id.clone()),
                    ),
                    // The tree's own item, under the same name.
                    ProfileMenuEntry::RunInSplitPane => (
                        crate::t!("ssh-profiles-tree-run-in-split-pane"),
                        Icon::LayoutAlt01,
                        SshProfilesPageAction::LaunchInSplitPane(id.clone()),
                    ),
                    ProfileMenuEntry::Sftp => (
                        crate::t!("ssh-profiles-sftp-open"),
                        Icon::Folder,
                        SshProfilesPageAction::OpenSftp(id.clone()),
                    ),
                    ProfileMenuEntry::Duplicate => (
                        crate::t!("ssh-profiles-settings-duplicate"),
                        Icon::Copy,
                        SshProfilesPageAction::NewProfileFrom(id.clone()),
                    ),
                    ProfileMenuEntry::NewFromThis => (
                        crate::t!("ssh-profiles-settings-new-from-this"),
                        Icon::Copy,
                        SshProfilesPageAction::NewProfileFrom(id.clone()),
                    ),
                    ProfileMenuEntry::Memory => (
                        crate::t!("ssh-profiles-edit-memory"),
                        Icon::Notebook,
                        SshProfilesPageAction::EditMemory(id.clone()),
                    ),
                    ProfileMenuEntry::Hide => (
                        crate::t!("ssh-profiles-settings-hide"),
                        Icon::EyeOff,
                        SshProfilesPageAction::SetHidden {
                            id: id.clone(),
                            hidden: true,
                        },
                    ),
                    ProfileMenuEntry::Show => (
                        crate::t!("ssh-profiles-settings-show"),
                        Icon::Eye,
                        SshProfilesPageAction::SetHidden {
                            id: id.clone(),
                            hidden: false,
                        },
                    ),
                    ProfileMenuEntry::Delete => (
                        crate::t!("common-delete"),
                        Icon::Trash,
                        SshProfilesPageAction::DeleteProfile(id.clone()),
                    ),
                };
                MenuItemFields::new(label)
                    .with_icon(icon)
                    .with_on_select_action(action)
                    .into_item()
            })
            .collect()
    }

    /// The profiles a new one can start from: the template under its heading, then the
    /// others, each with who it logs in as and, when it is in a group, the group.
    fn base_menu_items(&self, app: &AppContext) -> Vec<MenuItem<SshProfilesPageAction>> {
        let profiles = SshProfiles::as_ref(app);
        let (templates, others) = base_profile_choices(profiles.document(), profiles.builtins());
        let heading = |text: String| MenuItem::Header {
            fields: MenuItemFields::new(text).with_no_interaction_on_hover(),
            clickable: false,
            right_side_fields: None,
        };
        let item = |choice: &BaseChoice| {
            let name = if choice.profile.is_template {
                crate::t!("ssh-profiles-settings-template-name")
            } else {
                choice.profile.name.clone()
            };
            let fields = if choice.profile.is_template {
                MenuItemFields::new(name)
            } else {
                let description = choice.description.clone();
                let path: Vec<String> = choice
                    .group_path
                    .iter()
                    .map(|name| group_display_name("", name))
                    .collect();
                let label = name.clone();
                MenuItemFields::new_with_custom_label(
                    Arc::new(move |_, _, appearance, _| {
                        render_base_choice(&name, &description, &path, appearance)
                    }),
                    Some(label),
                )
            };
            fields
                .with_icon(profile_icon(&choice.profile.icon))
                .with_on_select_action(SshProfilesPageAction::NewProfileFrom(
                    choice.profile.id.clone(),
                ))
                .into_item()
        };
        let mut items = vec![heading(crate::t!("ssh-profiles-settings-base-template"))];
        items.extend(templates.iter().map(item));
        if !others.is_empty() {
            items.push(heading(crate::t!("ssh-profiles-settings-base-duplicate")));
            items.extend(others.iter().map(item));
        }
        items
    }

    fn open_base_menu(&mut self, ctx: &mut ViewContext<Self>) {
        self.close_menus();
        let items = self.base_menu_items(ctx);
        self.base_menu.update(ctx, |menu, ctx| {
            menu.set_items(items, ctx);
            ctx.notify();
        });
        self.base_menu_open = true;
        ctx.focus(&self.base_menu);
    }

    fn commit_group_name(&mut self, ctx: &mut ViewContext<Self>) {
        let name = self
            .group_name_editor
            .as_ref(ctx)
            .buffer_text(ctx)
            .trim()
            .to_string();
        if name.is_empty() {
            return;
        }
        SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
            profiles.update(ctx, |document| {
                document.write_group(ProfileGroup {
                    name,
                    ..Default::default()
                })
            });
        });
        self.cancel_group_name(ctx);
    }

    fn cancel_group_name(&mut self, ctx: &mut ViewContext<Self>) {
        self.naming_group = false;
        self.group_name_editor
            .update(ctx, |editor, ctx| editor.set_buffer_text("", ctx));
        ctx.focus_self();
        ctx.notify();
    }

    /// What the workspace is asked to do for `action`, for the actions that are the
    /// workspace's to carry out: connecting, and opening the editor.
    fn workspace_action(
        &self,
        action: &SshProfilesPageAction,
        app: &AppContext,
    ) -> Option<WorkspaceAction> {
        let profiles = SshProfiles::as_ref(app);
        let edit = |target: SshEditTarget| WorkspaceAction::EditSshProfile(Box::new(target));
        match action {
            // Connecting from the settings leaves the recent profiles as they are.
            SshProfilesPageAction::Launch(id) => {
                profiles
                    .find(id)
                    .map(|profile| WorkspaceAction::LaunchSshProfile {
                        profile: Box::new(profile.clone()),
                        note_recent: false,
                    })
            }
            SshProfilesPageAction::LaunchInSplitPane(id) => {
                profiles
                    .find(id)
                    .map(|profile| WorkspaceAction::LaunchSshProfileInSplitPane {
                        profile: Box::new(profile.clone()),
                        note_recent: false,
                    })
            }
            SshProfilesPageAction::OpenSftp(id) => profiles
                .find(id)
                .map(|profile| WorkspaceAction::OpenSshProfileSftp(Box::new(profile.clone()))),
            SshProfilesPageAction::EditMemory(id) => profiles
                .find(id)
                .and_then(|profile| memory_path_of_profile(profile, profiles))
                .map(|full_path| WorkspaceAction::OpenFileInNewTab {
                    full_path,
                    line_and_column: None,
                }),
            SshProfilesPageAction::NewProfileFrom(id) => profiles.find(id).map(|base| {
                edit(SshEditTarget::Profile(
                    profiles.document().new_profile_from(base),
                ))
            }),
            // Only a stored profile is edited in place.
            SshProfilesPageAction::ClickProfile(id) => profiles
                .document()
                .profile(id)
                .map(|profile| edit(SshEditTarget::Profile(profile.clone()))),
            SshProfilesPageAction::EditGroup(id) => profiles
                .document()
                .group(id)
                .map(|group| edit(SshEditTarget::Group(group.clone()))),
            SshProfilesPageAction::EditGlobalDefaults => Some(edit(SshEditTarget::GlobalDefaults)),
            _ => None,
        }
    }

    fn accept_confirmation(&mut self, ctx: &mut ViewContext<Self>) {
        match self.confirmation.take() {
            Some(Confirmation::DeleteProfile { id, .. }) => {
                SshProfiles::handle(ctx)
                    .update(ctx, |profiles, ctx| profiles.delete_profile(&id, ctx));
            }
            Some(Confirmation::DeleteGroup { id, .. }) => {
                let has_profiles = SshProfiles::as_ref(ctx)
                    .document()
                    .profiles
                    .iter()
                    .any(|profile| profile.group == id);
                if has_profiles {
                    self.confirmation = Some(Confirmation::GroupProfiles { id });
                } else {
                    SshProfiles::handle(ctx)
                        .update(ctx, |profiles, ctx| profiles.delete_group(&id, false, ctx));
                }
            }
            Some(Confirmation::GroupProfiles { id }) => {
                SshProfiles::handle(ctx)
                    .update(ctx, |profiles, ctx| profiles.delete_group(&id, true, ctx));
            }
            Some(Confirmation::RestoreDefaults) => {
                SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
                    profiles.update(ctx, |document| {
                        document.defaults = ProfileSettings::default();
                    });
                });
            }
            None => {}
        }
    }

    fn decline_confirmation(&mut self, ctx: &mut ViewContext<Self>) {
        // Declining to delete a group's profiles still deletes the group: the profiles are
        // left without one.
        if let Some(Confirmation::GroupProfiles { id }) = self.confirmation.take() {
            SshProfiles::handle(ctx)
                .update(ctx, |profiles, ctx| profiles.delete_group(&id, false, ctx));
        }
    }
}

impl Entity for SshProfilesPageView {
    type Event = ();
}

impl TypedActionView for SshProfilesPageView {
    type Action = SshProfilesPageAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        if let Some(workspace_action) = self.workspace_action(action, ctx) {
            self.close_menus();
            ctx.dispatch_typed_action_deferred(workspace_action);
            ctx.notify();
            return;
        }
        match action {
            SshProfilesPageAction::SelectTab(tab) => {
                self.close_menus();
                self.tab = *tab;
            }
            SshProfilesPageAction::ToggleNewMenu => {
                if self.menu_anchor == Some(MenuAnchor::New) || self.base_menu_open {
                    self.close_menus();
                } else {
                    self.open_menu(MenuAnchor::New, Self::new_menu_items(), ctx);
                }
            }
            SshProfilesPageAction::NewProfile => self.open_base_menu(ctx),
            SshProfilesPageAction::NewGroup => {
                self.close_menus();
                self.naming_group = true;
                ctx.focus(&self.group_name_editor);
            }
            SshProfilesPageAction::CommitGroupName => self.commit_group_name(ctx),
            SshProfilesPageAction::CancelGroupName => self.cancel_group_name(ctx),
            SshProfilesPageAction::ToggleGroup(id) => {
                // While a filter is typed every group is shown open, and a click would change
                // a folded state that cannot be seen.
                if self.filter.trim().is_empty() {
                    SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
                        let collapsed = !profiles.state().is_collapsed(id);
                        profiles.update_state(ctx, |state| state.set_collapsed(id, collapsed));
                    });
                }
            }
            SshProfilesPageAction::DeleteGroup(id) => {
                let name = SshProfiles::as_ref(ctx)
                    .document()
                    .group(id)
                    .map(|group| group.name.clone());
                if let Some(name) = name {
                    self.confirmation = Some(Confirmation::DeleteGroup {
                        id: id.clone(),
                        name,
                    });
                }
            }
            SshProfilesPageAction::ClickProfile(id)
            | SshProfilesPageAction::ToggleProfileMenu(id) => {
                // A profile that cannot be edited in place answers a click with its menu,
                // which offers a new profile made from it.
                let anchor = MenuAnchor::Profile(id.clone());
                if self.menu_anchor.as_ref() == Some(&anchor) {
                    self.close_menus();
                } else if let Some(items) = self.profile_row(id).map(Self::profile_menu_items) {
                    self.open_menu(anchor, items, ctx);
                }
            }
            SshProfilesPageAction::SetHidden { id, hidden } => {
                self.close_menus();
                SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
                    profiles.update(ctx, |document| document.set_hidden(id, *hidden));
                });
            }
            SshProfilesPageAction::DeleteProfile(id) => {
                self.close_menus();
                let name = SshProfiles::as_ref(ctx)
                    .document()
                    .profile(id)
                    .map(|profile| profile.name.clone());
                if let Some(name) = name {
                    self.confirmation = Some(Confirmation::DeleteProfile {
                        id: id.clone(),
                        name,
                    });
                }
            }
            SshProfilesPageAction::ConfirmAccept => self.accept_confirmation(ctx),
            SshProfilesPageAction::ConfirmDecline => self.decline_confirmation(ctx),
            SshProfilesPageAction::ToggleShowBuiltinProfiles => {
                self.change_options(ctx, |options| {
                    options.show_builtin_profiles = !options.show_builtin_profiles
                });
            }
            SshProfilesPageAction::TogglePinSessionToolbar => {
                let pinned = !*SshSettings::as_ref(ctx).pin_session_toolbar.value();
                SshSettings::handle(ctx).update(ctx, |settings, ctx| {
                    report_if_error!(settings.pin_session_toolbar.set_value(pinned, ctx));
                });
            }
            SshProfilesPageAction::ToggleAnimateSessionToolbar => {
                let animates = !*SshSettings::as_ref(ctx).animate_session_toolbar.value();
                SshSettings::handle(ctx).update(ctx, |settings, ctx| {
                    report_if_error!(settings.animate_session_toolbar.set_value(animates, ctx));
                });
            }
            SshProfilesPageAction::ToggleConfirmReconnect => {
                let asks = !*SshSettings::as_ref(ctx).confirm_reconnect.value();
                SshSettings::handle(ctx).update(ctx, |settings, ctx| {
                    report_if_error!(settings.confirm_reconnect.set_value(asks, ctx));
                });
            }
            SshProfilesPageAction::ToggleConfirmDisconnect => {
                let asks = !*SshSettings::as_ref(ctx).confirm_disconnect.value();
                SshSettings::handle(ctx).update(ctx, |settings, ctx| {
                    report_if_error!(settings.confirm_disconnect.set_value(asks, ctx));
                });
            }
            SshProfilesPageAction::ToggleWarnOnClose => {
                self.change_options(ctx, |options| {
                    options.warn_on_close = !options.warn_on_close
                });
            }
            SshProfilesPageAction::ToggleVerifyHostKeys => {
                self.change_options(ctx, |options| {
                    options.verify_host_keys = !options.verify_host_keys
                });
            }
            SshProfilesPageAction::RestoreGlobalDefaults => {
                self.confirmation = Some(Confirmation::RestoreDefaults);
            }
            // Carried out by the workspace above, when what they name still exists.
            SshProfilesPageAction::Launch(_)
            | SshProfilesPageAction::LaunchInSplitPane(_)
            | SshProfilesPageAction::OpenSftp(_)
            | SshProfilesPageAction::EditMemory(_)
            | SshProfilesPageAction::NewProfileFrom(_)
            | SshProfilesPageAction::EditGroup(_)
            | SshProfilesPageAction::EditGlobalDefaults => self.close_menus(),
        }
        if self.confirmation.is_some() {
            // The keys go to the page, so that Escape leaves the question.
            ctx.focus_self();
        }
        ctx.notify();
    }
}

impl View for SshProfilesPageView {
    fn ui_name() -> &'static str {
        "SshProfilesSettingsPage"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        self.page.render(self, app)
    }

    fn keymap_context(&self, _: &AppContext) -> warpui::keymap::Context {
        let mut context = Self::default_keymap_context();
        if self.confirmation.is_some() {
            context.set.insert(ASKING_CONTEXT);
        }
        context
    }
}

impl SettingsPageMeta for SshProfilesPageView {
    fn section() -> SettingsSection {
        SettingsSection::SshProfiles
    }

    fn on_page_selected(&mut self, _allow_steal_focus: bool, ctx: &mut ViewContext<Self>) {
        // The hosts of ~/.ssh/config may have changed since they were read.
        SshProfiles::handle(ctx).update(ctx, |profiles, ctx| profiles.refresh_builtins(ctx));
    }

    fn should_render(&self, _ctx: &AppContext) -> bool {
        true
    }

    fn update_filter(&mut self, query: &str, ctx: &mut ViewContext<Self>) -> MatchData {
        self.page
            .index_shown_text(self, &Self::section().to_string(), query, ctx);
        self.page.update_filter(query, ctx)
    }

    fn scroll_to_widget(&mut self, widget_id: &'static str) {
        self.page.scroll_to_widget(widget_id)
    }

    fn clear_highlighted_widget(&mut self) {
        self.page.clear_highlighted_widget();
    }
}

impl From<ViewHandle<SshProfilesPageView>> for SettingsPageViewHandle {
    fn from(view_handle: ViewHandle<SshProfilesPageView>) -> Self {
        SettingsPageViewHandle::SshProfiles(view_handle)
    }
}

/// The name a group is shown under: the made-up groups carry names of the program's own,
/// which are shown in the interface's language.
fn group_display_name(id: &str, name: &str) -> String {
    if id == BUILT_IN_GROUP_ID {
        crate::t!("ssh-profiles-settings-built-in-group")
    } else if name == IMPORTED_GROUP_NAME {
        crate::t!("ssh-profiles-settings-imported-group")
    } else if name.is_empty() {
        crate::t!("ssh-profiles-settings-ungrouped")
    } else {
        name.to_string()
    }
}

/// A profile in the list a new one starts from: its name and who it logs in as, as in
/// every list of profiles, and at the right the groups it is in, from the top down, each
/// name an element of its own with a chevron between two.
fn render_base_choice(
    name: &str,
    description: &str,
    path: &[String],
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let main = theme.main_text_color(theme.surface_2());
    let muted = theme.sub_text_color(theme.surface_2());
    let texts = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(
            Shrinkable::new(
                3.,
                widgets::description_text(name.to_string(), main.into(), appearance).finish(),
            )
            .finish(),
        )
        .with_child(
            Shrinkable::new(
                1.,
                Text::new_inline(
                    description.to_string(),
                    appearance.ui_font_family(),
                    appearance.ui_font_footnote(),
                )
                .with_color(muted.into())
                .with_clip(ClipConfig::ellipsis())
                .finish(),
            )
            .finish(),
        )
        .finish();
    let mut groups = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(4.);
    for (index, group) in path.iter().enumerate() {
        if index > 0 {
            groups.add_child(
                ConstrainedBox::new(Icon::ChevronRight.to_warpui_icon(muted).finish())
                    .with_width(10.)
                    .with_height(10.)
                    .finish(),
            );
        }
        groups.add_child(
            Text::new_inline(
                group.clone(),
                appearance.ui_font_family(),
                appearance.ui_font_footnote(),
            )
            .with_color(muted.into())
            .finish(),
        );
    }
    Shrinkable::new(
        4.,
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(12.)
            .with_child(Shrinkable::new(1., texts).finish())
            .with_child(groups.finish())
            .finish(),
    )
    .finish()
}

fn render_icon(icon: Icon, color: ThemeFill) -> Box<dyn Element> {
    widgets::icon(icon, color, ROW_ICON_SIZE)
}

fn render_scrollable(
    state: &ClippedScrollStateHandle,
    content: Box<dyn Element>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    ClippedScrollable::vertical(
        state.clone(),
        content,
        ScrollbarWidth::Auto,
        theme.disabled_text_color(theme.background()).into(),
        theme.main_text_color(theme.background()).into(),
        Fill::None,
    )
    .finish()
}

fn menu_below(anchor: ParentAnchor, child: ChildAnchor) -> OffsetPositioning {
    OffsetPositioning::offset_from_parent(
        vec2f(0., 4.),
        ParentOffsetBounds::WindowByPosition,
        anchor,
        child,
    )
}

/// The whole page: its title, the two tabs and the tab that is open.
struct SshProfilesWidget;

impl SettingsWidget for SshProfilesWidget {
    type View = SshProfilesPageView;

    fn search_terms(&self) -> &str {
        "ssh profiles connections hosts servers groups remote login agent x11 host keys \
         known hosts recent built-in 配置 连接 主机 服务器 分组"
    }

    fn render(
        &self,
        view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let profiles_label = crate::t!("ssh-profiles-settings-tab-profiles");
        let advanced_label = crate::t!("ssh-profiles-settings-tab-advanced");
        let selected = match view.tab {
            PageTab::Profiles => profiles_label.clone(),
            PageTab::Advanced => advanced_label.clone(),
        };
        let tabs = {
            let profiles_label = profiles_label.clone();
            render_tab_selector(
                vec![
                    SettingsTab::new(profiles_label.clone(), view.profiles_tab_state.clone()),
                    SettingsTab::new(advanced_label, view.advanced_tab_state.clone()),
                ],
                &selected,
                move |label, ctx| {
                    let tab = if label == profiles_label {
                        PageTab::Profiles
                    } else {
                        PageTab::Advanced
                    };
                    ctx.dispatch_typed_action(SshProfilesPageAction::SelectTab(tab));
                },
                appearance,
            )
        };

        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(render_page_title(
                &crate::t!("ssh-profiles-settings-title"),
                appearance,
            ));
        if let Some(error) = SshProfiles::as_ref(app).load_error() {
            column.add_child(
                Container::new(
                    Text::new(
                        match error {
                            LoadError::Unreadable(error) => {
                                crate::t!(
                                    "ssh-profiles-settings-load-error",
                                    error = error.as_str()
                                )
                            }
                            LoadError::NotConverted(error) => crate::t!(
                                "ssh-profiles-settings-not-converted",
                                error = error.as_str()
                            ),
                        },
                        appearance.ui_font_family(),
                        appearance.ui_font_size(),
                    )
                    .with_color(appearance.theme().ui_error_color())
                    .finish(),
                )
                .with_margin_bottom(12.)
                .finish(),
            );
        }
        if let Some(error) = SshProfiles::as_ref(app).conversion_error() {
            column.add_child(
                Container::new(
                    Text::new(
                        crate::t!("ssh-profiles-settings-partly-converted", error = error),
                        appearance.ui_font_family(),
                        appearance.ui_font_size(),
                    )
                    .with_color(appearance.theme().ui_error_color())
                    .finish(),
                )
                .with_margin_bottom(12.)
                .finish(),
            );
        }
        for unreadable in SshProfiles::as_ref(app).unreadable() {
            column.add_child(
                Container::new(
                    Text::new(
                        crate::t!(
                            "ssh-profiles-settings-unreadable-profile",
                            directory = unreadable.directory.as_str(),
                            error = unreadable.reason.as_str()
                        ),
                        appearance.ui_font_family(),
                        appearance.ui_font_size(),
                    )
                    .with_color(appearance.theme().ui_error_color())
                    .finish(),
                )
                .with_margin_bottom(12.)
                .finish(),
            );
        }
        column.add_child(tabs);
        column.add_child(
            Shrinkable::new(
                1.,
                match view.tab {
                    PageTab::Profiles => view.render_profiles_tab(appearance),
                    PageTab::Advanced => view.render_advanced_tab(appearance, app),
                },
            )
            .finish(),
        );

        let Some(dialog) = view.render_confirmation(appearance) else {
            return column.finish();
        };
        let mut stack = Stack::new();
        stack.add_child(column.finish());
        // The window under the question is dimmed, as under the app's own dialogs: the layer
        // is laid out as large as the window and moved to lie inside it.
        stack.add_positioned_overlay_child(
            ConstrainedBox::new(
                Container::new(Empty::new().finish())
                    .with_background_color(pathfinder_color::ColorU::new(0, 0, 0, 128))
                    .finish(),
            )
            .with_width(BACKDROP_SIZE)
            .with_height(BACKDROP_SIZE)
            .finish(),
            OffsetPositioning::offset_from_parent(
                vec2f(0., 0.),
                ParentOffsetBounds::WindowByPosition,
                ParentAnchor::Center,
                ChildAnchor::Center,
            ),
        );
        stack.add_positioned_overlay_child(
            dialog,
            OffsetPositioning::offset_from_parent(
                vec2f(0., 0.),
                ParentOffsetBounds::WindowByPosition,
                ParentAnchor::Center,
                ChildAnchor::Center,
            ),
        );
        stack.finish()
    }
}

impl SshProfilesPageView {
    /// Puts the keys into the filter above the list.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn focus_filter(&mut self, ctx: &mut ViewContext<Self>) {
        ctx.focus(&self.filter_editor);
    }

    /// Scrolls the list and the Advanced tab to `start` pixels from their top.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn scroll_tabs_to(&mut self, start: f32, ctx: &mut ViewContext<Self>) {
        let start = warpui::units::Pixels::new(start);
        self.list_scroll_state.scroll_to(start);
        self.advanced_scroll_state.scroll_to(start);
        ctx.notify();
    }

    fn render_profiles_tab(&self, appearance: &Appearance) -> Box<dyn Element> {
        let mut list = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        // Nothing of the user's yet: say how to start, where the list would be.
        let nothing_yet = self.filter.is_empty()
            && self.rows.iter().all(|row| match row {
                ListRow::Group(group) => !group.editable && group.count == 0,
                ListRow::Profile(_) => false,
            });
        if nothing_yet {
            let theme = appearance.theme();
            list.add_child(
                Container::new(
                    Flex::column()
                        .with_cross_axis_alignment(CrossAxisAlignment::Start)
                        .with_spacing(4.)
                        .with_child(
                            widgets::name_text(
                                crate::t!("ssh-profiles-settings-empty-title"),
                                theme.main_text_color(theme.background()).into(),
                                appearance,
                            )
                            .finish(),
                        )
                        .with_child(
                            Text::new(
                                crate::t!("ssh-profiles-settings-empty-hint"),
                                appearance.ui_font_family(),
                                appearance.ui_font_size(),
                            )
                            .with_color(theme.sub_text_color(theme.background()).into())
                            .finish(),
                        )
                        .finish(),
                )
                .with_vertical_padding(16.)
                .with_horizontal_padding(8.)
                .finish(),
            );
        }
        for row in self.rows.iter().filter(|_| !nothing_yet) {
            list.add_child(match row {
                ListRow::Group(group) => self.render_group_row(group, appearance),
                ListRow::Profile(row) => self.render_profile_row(row, appearance),
            });
        }
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(self.render_toolbar(appearance));
        if self.naming_group {
            column.add_child(self.render_group_name_input(appearance));
        }
        column
            .with_child(
                Shrinkable::new(
                    1.,
                    render_scrollable(&self.list_scroll_state, list.finish(), appearance),
                )
                .finish(),
            )
            .finish()
    }

    /// The filter and the "New" button with its menus.
    fn render_toolbar(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let text_color = theme.main_text_color(theme.background());
        let new_button = appearance
            .ui_builder()
            .button(ButtonVariant::Secondary, self.new_button_state.clone())
            .with_text_and_icon_label(TextAndIcon::new(
                TextAndIconAlignment::IconFirst,
                crate::t!("ssh-profiles-settings-new"),
                Icon::Plus.to_warpui_icon(text_color),
                MainAxisSize::Min,
                MainAxisAlignment::Center,
                vec2f(ROW_ICON_SIZE, ROW_ICON_SIZE),
            ))
            .with_style(UiComponentStyles::default().set_padding(Coords::uniform(8.)))
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(SshProfilesPageAction::ToggleNewMenu);
            })
            .finish();
        let mut new_stack = Stack::new();
        new_stack.add_child(new_button);
        if self.menu_anchor == Some(MenuAnchor::New) {
            new_stack.add_positioned_overlay_child(
                ChildView::new(&self.menu).finish(),
                menu_below(ParentAnchor::BottomRight, ChildAnchor::TopRight),
            );
        }
        if self.base_menu_open {
            new_stack.add_positioned_overlay_child(
                ChildView::new(&self.base_menu).finish(),
                menu_below(ParentAnchor::BottomRight, ChildAnchor::TopRight),
            );
        }
        Container::new(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(12.)
                .with_child(Shrinkable::new(1., ChildView::new(&self.filter_bar).finish()).finish())
                .with_child(new_stack.finish())
                .finish(),
        )
        .with_margin_bottom(12.)
        .finish()
    }

    /// The field that asks for a new group's name, with its two buttons.
    fn render_group_name_input(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let input = appearance
            .ui_builder()
            .text_input(self.group_name_editor.clone())
            .with_style(widgets::input_styles(theme, false))
            .build()
            .finish();
        let button = |variant, state: &MouseStateHandle, label, action: SshProfilesPageAction| {
            appearance
                .ui_builder()
                .button(variant, state.clone())
                .with_text_label(label)
                .with_style(
                    UiComponentStyles::default().set_padding(Coords::uniform(BUTTON_PADDING)),
                )
                .build()
                .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
                .finish()
        };
        Container::new(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.)
                .with_child(render_icon(
                    Icon::Folder,
                    theme.sub_text_color(theme.background()),
                ))
                .with_child(
                    ConstrainedBox::new(input)
                        .with_width(GROUP_NAME_INPUT_WIDTH)
                        .finish(),
                )
                .with_child(button(
                    ButtonVariant::Accent,
                    &self.group_name_create_state,
                    crate::t!("common-create"),
                    SshProfilesPageAction::CommitGroupName,
                ))
                .with_child(button(
                    ButtonVariant::Secondary,
                    &self.group_name_cancel_state,
                    crate::t!("common-cancel"),
                    SshProfilesPageAction::CancelGroupName,
                ))
                .finish(),
        )
        .with_margin_bottom(12.)
        .finish()
    }

    /// A row's frame: the indent, the content, and at the right the buttons that show while
    /// the pointer is over the row.
    #[expect(
        clippy::too_many_arguments,
        reason = "Keep the existing call signature."
    )]
    fn render_row(
        &self,
        state: MouseStateHandle,
        depth: usize,
        content: Vec<Box<dyn Element>>,
        buttons: Option<Box<dyn Element>>,
        keep_buttons: bool,
        click: SshProfilesPageAction,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        Hoverable::new(state, move |mouse| {
            // What the row says at the left, its buttons at the row's right end.
            let mut row = Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.);
            row.add_child(
                Shrinkable::new(
                    1.,
                    Flex::row()
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_spacing(8.)
                        .with_child(
                            ConstrainedBox::new(Empty::new().finish())
                                .with_width(depth as f32 * INDENT)
                                .finish(),
                        )
                        .with_children(content)
                        .finish(),
                )
                .finish(),
            );
            let shown = mouse.is_hovered() || keep_buttons;
            let buttons = match buttons {
                Some(buttons) if shown => buttons,
                _ => Empty::new().finish(),
            };
            row.add_child(
                ConstrainedBox::new(buttons)
                    .with_width(ROW_BUTTONS_WIDTH)
                    .with_height(24.)
                    .finish(),
            );
            let mut container = Container::new(row.finish())
                .with_vertical_padding(4.)
                .with_horizontal_padding(8.)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)));
            if let Some(background) =
                widgets::row_background(theme, keep_buttons, mouse.is_hovered())
            {
                container = container.with_background(background);
            }
            container.finish()
        })
        .with_cursor(Cursor::PointingHand)
        // A click on one of the row's buttons is the button's alone.
        .with_defer_events_to_children()
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(click.clone()))
        .finish()
    }

    fn render_row_button(
        &self,
        icon: Icon,
        state: MouseStateHandle,
        tooltip: String,
        action: SshProfilesPageAction,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let tooltip = appearance.ui_builder().tool_tip(tooltip).build().finish();
        icon_button_with_color(
            appearance,
            icon,
            false,
            state,
            theme.sub_text_color(theme.background()),
        )
        .with_tooltip(move || tooltip)
        .build()
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
        .with_cursor(Cursor::PointingHand)
        .finish()
    }

    fn render_group_row(&self, group: &GroupRow, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let muted = theme.sub_text_color(theme.background());
        let states = self
            .row_states
            .get(&group_key(&group.id))
            .cloned()
            .unwrap_or_default();
        let chevron = if group.collapsed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        };
        // The group's own icon; one without is a folder. The chevron alone says whether
        // the group is folded.
        let folder = icon_by_name(&group.icon).unwrap_or(group_icon(""));
        let name = widgets::name_text(
            group_display_name(&group.id, &group.name),
            theme.main_text_color(theme.background()).into(),
            appearance,
        )
        .finish();
        let content = vec![
            render_icon(chevron, muted),
            render_icon(folder, tint(&group.color, muted)),
            name,
            widgets::badge(group.count.to_string(), appearance),
        ];
        // The made-up groups are neither edited nor deleted.
        let buttons = group.editable.then(|| {
            Flex::row()
                .with_main_axis_alignment(MainAxisAlignment::End)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(self.render_row_button(
                    Icon::Pencil,
                    states.first.clone(),
                    crate::t!("ssh-profiles-settings-edit-group"),
                    SshProfilesPageAction::EditGroup(group.id.clone()),
                    appearance,
                ))
                .with_child(self.render_row_button(
                    Icon::Trash,
                    states.second.clone(),
                    crate::t!("common-delete"),
                    SshProfilesPageAction::DeleteGroup(group.id.clone()),
                    appearance,
                ))
                .finish()
        });
        self.render_row(
            states.row,
            group.depth,
            content,
            buttons,
            false,
            SshProfilesPageAction::ToggleGroup(group.id.clone()),
            appearance,
        )
    }

    fn render_profile_row(&self, row: &ProfileRow, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let muted = theme.sub_text_color(theme.background());
        let disabled = theme.disabled_text_color(theme.background());
        let id = row.profile.id.clone();
        let states = self
            .row_states
            .get(&profile_key(&id))
            .cloned()
            .unwrap_or_default();
        // A hidden profile is listed here all the same, dimmed.
        let name_color = if row.hidden {
            disabled
        } else {
            theme.main_text_color(theme.background())
        };
        let icon_color = if row.hidden {
            disabled
        } else {
            tint(&row.color, muted)
        };
        let description_color = if row.hidden { disabled } else { muted };
        let mut content = vec![
            render_icon(profile_icon(&row.profile.icon), icon_color),
            widgets::name_text(row.profile.name.clone(), name_color.into(), appearance).finish(),
            widgets::description_text(
                row.description.clone(),
                description_color.into(),
                appearance,
            )
            .finish(),
        ];
        match row.origin {
            ProfileOrigin::Stored => {}
            ProfileOrigin::Imported => content.push(widgets::badge(
                crate::t!("ssh-profiles-settings-badge-imported"),
                appearance,
            )),
            ProfileOrigin::BuiltIn => content.push(widgets::badge(
                crate::t!("ssh-profiles-settings-badge-built-in"),
                appearance,
            )),
        }
        if row.hidden {
            content.push(widgets::badge(
                crate::t!("ssh-profiles-settings-badge-hidden"),
                appearance,
            ));
        }

        let menu_open = self.menu_anchor == Some(MenuAnchor::Profile(id.clone()));
        let mut menu_stack = Stack::new();
        menu_stack.add_child(self.render_row_button(
            Icon::DotsVertical,
            states.second.clone(),
            crate::t!("ssh-profiles-settings-more"),
            SshProfilesPageAction::ToggleProfileMenu(id.clone()),
            appearance,
        ));
        if menu_open {
            menu_stack.add_positioned_overlay_child(
                ChildView::new(&self.menu).finish(),
                menu_below(ParentAnchor::BottomRight, ChildAnchor::TopRight),
            );
        }
        let buttons = Flex::row()
            .with_main_axis_alignment(MainAxisAlignment::End)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(self.render_row_button(
                Icon::Play,
                states.first.clone(),
                crate::t!("ssh-profiles-settings-run"),
                SshProfilesPageAction::Launch(id.clone()),
                appearance,
            ))
            .with_child(menu_stack.finish())
            .finish();
        self.render_row(
            states.row,
            row.depth,
            content,
            Some(buttons),
            menu_open,
            SshProfilesPageAction::ClickProfile(id),
            appearance,
        )
    }

    /// A text field of the Advanced tab, as wide as the others.
    fn render_option_input(
        &self,
        editor: &ViewHandle<EditorView>,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        ConstrainedBox::new(
            appearance
                .ui_builder()
                .text_input(editor.clone())
                .with_style(widgets::input_styles(theme, false))
                .build()
                .finish(),
        )
        .with_width(OPTION_INPUT_WIDTH)
        .finish()
    }

    fn render_advanced_tab(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let profiles = SshProfiles::as_ref(app);
        let options = &profiles.document().options;
        let item = |label: String, description: Option<String>, control: Box<dyn Element>| {
            render_body_item::<SshProfilesPageAction>(
                label,
                None,
                LocalOnlyIconState::Hidden,
                ToggleState::Enabled,
                appearance,
                control,
                description,
            )
        };
        let switch = |state: &SwitchStateHandle, checked: bool, action: SshProfilesPageAction| {
            appearance
                .ui_builder()
                .switch(state.clone())
                .check(checked)
                .build()
                .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
                .finish()
        };

        let mut column = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        // What the selector lists besides the user's own profiles matters only once there
        // are some.
        if !profiles.document().profiles.is_empty() {
            column.add_child(item(
                crate::t!("ssh-profiles-settings-show-recent"),
                Some(crate::t!("ssh-profiles-settings-show-recent-description")),
                self.render_option_input(&self.recent_editor, appearance),
            ));
            column.add_child(item(
                crate::t!("ssh-profiles-settings-show-builtin"),
                Some(crate::t!("ssh-profiles-settings-show-builtin-description")),
                switch(
                    &self.show_builtin_switch,
                    options.show_builtin_profiles,
                    SshProfilesPageAction::ToggleShowBuiltinProfiles,
                ),
            ));
        }

        let theme = appearance.theme();
        let defaults_button = appearance
            .ui_builder()
            .button(ButtonVariant::Secondary, self.defaults_button_state.clone())
            .with_text_label(crate::t!("ssh-profiles-settings-defaults-ssh"))
            .with_style(UiComponentStyles::default().set_padding(Coords::uniform(BUTTON_PADDING)))
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(SshProfilesPageAction::EditGlobalDefaults);
            })
            .finish();
        let restore_tooltip = appearance
            .ui_builder()
            .tool_tip(crate::t!("ssh-profiles-settings-restore-defaults"))
            .build()
            .finish();
        let restore_button = icon_button_with_color(
            appearance,
            Icon::RefreshCcw,
            false,
            self.restore_defaults_state.clone(),
            theme.sub_text_color(theme.background()),
        )
        .with_tooltip(move || restore_tooltip)
        .build()
        .on_click(|ctx, _, _| {
            ctx.dispatch_typed_action(SshProfilesPageAction::RestoreGlobalDefaults);
        })
        .with_cursor(Cursor::PointingHand)
        .finish();
        let mut defaults_controls = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.);
        // Nothing to restore while the defaults are the built-in ones.
        if !profiles.document().defaults.is_empty() {
            defaults_controls.add_child(restore_button);
        }
        defaults_controls.add_child(defaults_button);
        column.add_child(item(
            crate::t!("ssh-profiles-settings-defaults"),
            Some(crate::t!("ssh-profiles-settings-defaults-description")),
            defaults_controls.finish(),
        ));

        let pinned = *SshSettings::as_ref(app).pin_session_toolbar.value();
        column.add_child(item(
            crate::t!("ssh-profiles-settings-pin-toolbar"),
            None,
            switch(
                &self.pin_toolbar_switch,
                pinned,
                SshProfilesPageAction::TogglePinSessionToolbar,
            ),
        ));
        // The wait matters only for a toolbar that hides.
        if !pinned {
            column.add_child(item(
                crate::t!("ssh-profiles-settings-toolbar-hide-delay"),
                None,
                self.render_option_input(&self.toolbar_hide_delay_editor, appearance),
            ));
            column.add_child(item(
                crate::t!("ssh-profiles-settings-animate-toolbar"),
                None,
                switch(
                    &self.animate_toolbar_switch,
                    *SshSettings::as_ref(app).animate_session_toolbar.value(),
                    SshProfilesPageAction::ToggleAnimateSessionToolbar,
                ),
            ));
        }
        column.add_child(item(
            crate::t!("ssh-profiles-settings-confirm-reconnect"),
            None,
            switch(
                &self.confirm_reconnect_switch,
                *SshSettings::as_ref(app).confirm_reconnect.value(),
                SshProfilesPageAction::ToggleConfirmReconnect,
            ),
        ));
        column.add_child(item(
            crate::t!("ssh-profiles-settings-confirm-disconnect"),
            None,
            switch(
                &self.confirm_disconnect_switch,
                *SshSettings::as_ref(app).confirm_disconnect.value(),
                SshProfilesPageAction::ToggleConfirmDisconnect,
            ),
        ));
        column.add_child(item(
            crate::t!("ssh-profiles-settings-warn-on-close"),
            None,
            switch(
                &self.warn_on_close_switch,
                options.warn_on_close,
                SshProfilesPageAction::ToggleWarnOnClose,
            ),
        ));
        column.add_child(item(
            crate::t!("ssh-profiles-settings-verify-host-keys"),
            None,
            switch(
                &self.verify_host_keys_switch,
                options.verify_host_keys,
                SshProfilesPageAction::ToggleVerifyHostKeys,
            ),
        ));
        column.add_child(item(
            crate::t!("ssh-profiles-settings-agent-path"),
            Some(crate::t!("ssh-profiles-settings-agent-path-description")),
            self.render_option_input(&self.agent_path_editor, appearance),
        ));
        column.add_child(item(
            crate::t!("ssh-profiles-settings-x11-display"),
            Some(crate::t!("ssh-profiles-settings-x11-display-description")),
            self.render_option_input(&self.x11_display_editor, appearance),
        ));
        render_scrollable(&self.advanced_scroll_state, column.finish(), appearance)
    }

    /// The question that is open, as a dialog over the window.
    fn render_confirmation(&self, appearance: &Appearance) -> Option<Box<dyn Element>> {
        let confirmation = self.confirmation.as_ref()?;
        let (title, accept, decline) = match confirmation {
            Confirmation::DeleteProfile { name, .. } | Confirmation::DeleteGroup { name, .. } => (
                crate::t!("ssh-profiles-settings-confirm-delete", name = name.as_str()),
                crate::t!("common-delete"),
                crate::t!("ssh-profiles-settings-keep"),
            ),
            Confirmation::GroupProfiles { .. } => (
                crate::t!("ssh-profiles-settings-confirm-group-profiles"),
                crate::t!("common-delete"),
                crate::t!("ssh-profiles-settings-move-to-ungrouped"),
            ),
            Confirmation::RestoreDefaults => (
                crate::t!("ssh-profiles-settings-confirm-restore-defaults"),
                crate::t!("common-restore"),
                crate::t!("ssh-profiles-settings-keep"),
            ),
        };
        let button = |variant, state: &MouseStateHandle, label, action: SshProfilesPageAction| {
            appearance
                .ui_builder()
                .button(variant, state.clone())
                .with_text_label(label)
                .with_style(UiComponentStyles {
                    font_size: Some(appearance.ui_font_body()),
                    padding: Some(Coords::uniform(BUTTON_PADDING)),
                    ..Default::default()
                })
                .build()
                .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
                .finish()
        };
        let dialog = Dialog::new(title, None, dialog_styles(appearance))
            .with_bottom_row_child(button(
                ButtonVariant::Secondary,
                &self.confirm_decline_state,
                decline,
                SshProfilesPageAction::ConfirmDecline,
            ))
            .with_bottom_row_child(
                Container::new(button(
                    ButtonVariant::Error,
                    &self.confirm_accept_state,
                    accept,
                    SshProfilesPageAction::ConfirmAccept,
                ))
                .with_margin_left(12.)
                .finish(),
            )
            .with_width(DIALOG_WIDTH)
            .build()
            .finish();
        Some(
            Dismiss::new(dialog)
                .prevent_interaction_with_other_elements()
                .on_dismiss(|ctx, _app| {
                    ctx.dispatch_typed_action(SshProfilesPageAction::ConfirmDecline);
                })
                .finish(),
        )
    }
}

#[cfg(test)]
#[path = "ssh_profiles_page_tests.rs"]
mod tests;
