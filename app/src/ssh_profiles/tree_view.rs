// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The profile tree of the left panel: the SSH profiles in their groups, with a filter on
//! top. A double click on a profile connects to it; the rows' menus edit, copy, hide and
//! delete profiles and groups, and a profile is dragged onto a group to move it there.
//! Each profile unfolds into its host's zmx sessions, and a row for this computer, above
//! the groups, into this computer's: a click on one opens a tab attached to it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use pathfinder_geometry::vector::Vector2F;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::Fill;
use warp_editor::editor::NavigationKey;
use warpui::elements::{
    AcceptedByDropTarget, Border, ChildAnchor, ChildView, ClippedScrollStateHandle,
    ClippedScrollable, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Draggable,
    DraggableState, DropTarget, DropTargetData, Element, Empty, Fill as ElementFill, Flex,
    Hoverable, MainAxisAlignment, MainAxisSize, MouseStateHandle, OffsetPositioning, ParentAnchor,
    ParentElement, ParentOffsetBounds, Radius, SavePosition, ScrollTarget, ScrollToPositionMode,
    ScrollbarWidth, Shrinkable, Stack, Text, Wrap,
};
use warpui::keymap::FixedBinding;
use warpui::platform::Cursor;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::{
    AppContext, Entity, FocusContext, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};
use zap_ng_ssh_manager::profiles::{
    BUILT_IN_GROUP_ID, GroupNode, IMPORTED_GROUP_NAME, Profile, ProfileGroup, TreeGroupRow,
    TreeProfileRow, TreeRow, TreeRowId, UNGROUPED_ID, move_targets, move_tree_selection,
    parent_row, template_profile, tree_is_empty, tree_rows,
};

use super::memory::{memory_file_to_edit, memory_path_of_profile};
use super::zmx_sessions::{ZmxHost, ZmxListing, ZmxSessions, installed_locally};
use super::{SshEditTarget, SshProfiles, SshProfilesEvent, icons, widgets, zmx_view};
use crate::editor::{
    EditorView, Event as EditorEvent, PropagateAndNoOpEscapeKey, PropagateAndNoOpNavigationKeys,
    SingleLineEditorOptions, TextOptions,
};
use crate::menu::{Event as MenuEvent, Menu, MenuItem, MenuItemFields, SubMenu};
use crate::terminal::zmx::{self, SessionInfo};
use crate::ui_components::buttons::icon_button_with_color;
use crate::workspace::WorkspaceAction;

const PANEL_PADDING: f32 = 8.0;
const ROW_PADDING_VERTICAL: f32 = 3.0;
const ROW_PADDING_HORIZONTAL: f32 = 8.0;
/// Every row is this high inside its padding, with or without the buttons a hovered row
/// shows, so that hovering never moves the rows below.
const ROW_CONTENT_HEIGHT: f32 = 22.0;
const ROW_SPACING: f32 = 8.0;
const ROW_ICON_SIZE: f32 = 14.0;
const DEPTH_INDENT: f32 = 16.0;
/// The side of a row's button, with the padding around its icon inside it.
const ROW_BUTTON_SIZE: f32 = 20.0;
const ROW_BUTTON_PADDING: f32 = 3.0;
/// The side of the chevron that shows a host's zmx sessions, with its padding.
const ZMX_TOGGLE_SIZE: f32 = ROW_ICON_SIZE;
const ZMX_TOGGLE_PADDING: f32 = 1.0;
/// The side of a toolbar button, as the buttons of the left panel's own toolbar.
const TOOLBAR_BUTTON_SIZE: f32 = 24.0;
const TOOLBAR_BUTTON_PADDING: f32 = 4.0;

/// In the key bindings' context while the panel asks a question.
const ASKING_CONTEXT: &str = "SshProfileTreeAsking";
const POSITION_ID: &str = "ssh_profile_tree";
const SELECTED_ROW_POSITION_ID: &str = "ssh_profile_tree_selected_row";
const QUESTION_POSITION_ID: &str = "ssh_profile_tree_question";

pub fn init(app: &mut AppContext) {
    use warpui::keymap::macros::*;

    app.register_fixed_bindings([
        FixedBinding::new(
            "up",
            SshProfileTreeAction::MoveSelection(-1),
            id!(SshProfileTree::ui_name()),
        ),
        FixedBinding::new(
            "down",
            SshProfileTreeAction::MoveSelection(1),
            id!(SshProfileTree::ui_name()),
        ),
        FixedBinding::new(
            "left",
            SshProfileTreeAction::Fold,
            id!(SshProfileTree::ui_name()),
        ),
        FixedBinding::new(
            "right",
            SshProfileTreeAction::Unfold,
            id!(SshProfileTree::ui_name()),
        ),
        FixedBinding::new(
            "enter",
            SshProfileTreeAction::LaunchSelected,
            id!(SshProfileTree::ui_name()),
        ),
        // Escape leaves a question as a click beside it does.
        FixedBinding::new(
            "escape",
            SshProfileTreeAction::Confirm(ConfirmationChoice::Dismiss),
            id!(SshProfileTree::ui_name()) & id!(ASKING_CONTEXT),
        ),
    ]);
}

#[derive(Clone, Debug)]
pub enum SshProfileTreeAction {
    /// A click on a row: selects it, and folds or unfolds a group.
    ClickRow(TreeRowId),
    /// Connects to the profile of that id.
    Launch(String),
    /// Connects to the profile of that id in a pane split off the focused terminal.
    LaunchInSplitPane(String),
    /// Opens the SFTP file browser of the profile of that id.
    OpenSftp(String),
    LaunchSelected,
    MoveSelection(isize),
    /// Folds the selected group, or moves from a profile to its group.
    Fold,
    /// Unfolds the selected group.
    Unfold,
    OpenMenu {
        target: Option<TreeRowId>,
        position: Vector2F,
    },
    /// Opens the editor on the profile of that id.
    EditProfile(String),
    /// Opens the editor on a copy of the profile of that id.
    DuplicateProfile(String),
    /// Opens the memory file of the host of the profile of that id.
    EditMemory(String),
    HideProfile(String),
    AskDeleteProfile(String),
    ToggleGroup(String),
    OpenAllInGroup(String),
    NewProfileInGroup(String),
    EditGroup(String),
    AskDeleteGroup(String),
    NewProfile,
    /// Shows the row a new group's name is typed into.
    NewGroup,
    OpenSelector,
    ManageProfiles,
    MoveProfile {
        profile: String,
        /// The id of the group; empty for none.
        group: String,
    },
    Confirm(ConfirmationChoice),
    /// Shows or hides the zmx sessions of a host under its row.
    ToggleZmx(ZmxHost),
    RefreshZmx(ZmxHost),
    /// Opens a tab attached to the zmx session of that full name on the host, which zmx
    /// creates when there is none.
    OpenZmx {
        host: ZmxHost,
        session: String,
    },
    AskKillZmx {
        host: ZmxHost,
        session: String,
    },
    /// Detaches every client of the session.
    DetachZmx {
        host: ZmxHost,
        session: String,
    },
    /// Shows the row a new zmx session's name is typed into, under the host's sessions.
    NewZmx(ZmxHost),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmationChoice {
    /// The button that goes on with what was asked.
    Proceed,
    /// The other button.
    Decline,
    /// A click outside the question.
    Dismiss,
}

/// A question waiting for its answer.
#[derive(Clone, Debug, PartialEq)]
enum Confirmation {
    DeleteProfile {
        id: String,
        name: String,
    },
    DeleteGroup {
        id: String,
        name: String,
    },
    /// What becomes of the profiles of the group being deleted.
    DeleteGroupProfiles {
        id: String,
    },
    OpenAll {
        group: String,
        profiles: Vec<Profile>,
    },
    /// Ending a zmx session; asked under the session's row.
    KillZmx {
        host: ZmxHost,
        session: String,
    },
}

impl Confirmation {
    /// The row of a profile or a group the question is about: it is asked right under it.
    /// A question about a zmx session is asked under the session's row instead.
    fn row(&self) -> Option<TreeRowId> {
        match self {
            Confirmation::DeleteProfile { id, .. } => Some(TreeRowId::Profile(id.clone())),
            Confirmation::DeleteGroup { id, .. } | Confirmation::DeleteGroupProfiles { id } => {
                Some(TreeRowId::Group(id.clone()))
            }
            Confirmation::OpenAll { group, .. } => Some(TreeRowId::Group(group.clone())),
            Confirmation::KillZmx { .. } => None,
        }
    }

    fn is_about_zmx_session(&self, host: &ZmxHost, name: &str) -> bool {
        matches!(self, Confirmation::KillZmx { host: asked, session }
            if asked == host && session == name)
    }
}

/// What a row keeps between renders.
#[derive(Default)]
struct RowState {
    row: MouseStateHandle,
    launch_button: MouseStateHandle,
    edit_button: MouseStateHandle,
    drag: DraggableState,
}

/// Where a dragged profile is dropped: the id of a group, empty for none.
#[derive(Debug, Clone)]
struct GroupDropData {
    group: String,
}

impl DropTargetData for GroupDropData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

pub struct SshProfileTree {
    filter_editor: ViewHandle<EditorView>,
    filter: String,
    rows: Vec<TreeRow>,
    /// Whether there is nothing to list even without the filter.
    is_empty: bool,
    selected: Option<TreeRowId>,
    row_states: HashMap<TreeRowId, RowState>,

    new_profile_button: MouseStateHandle,
    new_group_button: MouseStateHandle,
    selector_button: MouseStateHandle,
    empty_new_profile_button: MouseStateHandle,
    background_state: MouseStateHandle,

    menu: ViewHandle<Menu<SshProfileTreeAction>>,
    menu_position: Option<Vector2F>,
    /// The row whose menu is open: it is marked while the menu is.
    menu_target: Option<TreeRowId>,

    /// The name of a new group is typed here; the row is shown until Enter or Escape.
    new_group_editor: ViewHandle<EditorView>,
    is_naming_new_group: bool,

    confirmation: Option<Confirmation>,
    confirmation_proceed_button: MouseStateHandle,
    confirmation_decline_button: MouseStateHandle,

    scroll_state: ClippedScrollStateHandle,

    /// The hosts whose zmx sessions are shown under their rows.
    zmx_expanded: HashSet<ZmxHost>,
    /// Whether this computer has zmx, and so a row of its own.
    zmx_local: bool,
    /// The host a new zmx session's name is being typed for.
    zmx_naming: Option<ZmxHost>,
    zmx_name_editor: ViewHandle<EditorView>,
    /// Whether the name typed was tried and cannot be one, so that it is said.
    zmx_name_tried: bool,
    /// The hover states of the zmx rows and their buttons, by a key of each; made on first
    /// use from `render` and kept, so that a hover outlives its frame.
    zmx_mouse: RefCell<HashMap<String, MouseStateHandle>>,

    /// The workspace actions dispatched, for the tests to read.
    #[cfg(test)]
    dispatched: Vec<WorkspaceAction>,
}

fn single_line_editor(
    placeholder: String,
    ctx: &mut ViewContext<SshProfileTree>,
) -> ViewHandle<EditorView> {
    ctx.add_typed_action_view(move |ctx| {
        let appearance = Appearance::as_ref(ctx);
        let mut editor = EditorView::single_line(
            SingleLineEditorOptions {
                text: TextOptions::ui_text(Some(appearance.ui_font_size()), appearance),
                propagate_and_no_op_vertical_navigation_keys:
                    PropagateAndNoOpNavigationKeys::Always,
                propagate_and_no_op_escape_key: PropagateAndNoOpEscapeKey::PropagateFirst,
                ..Default::default()
            },
            ctx,
        );
        editor.set_placeholder_text(&placeholder, ctx);
        editor
    })
}

/// The node of that id in the tree of groups.
fn find_group<'a>(nodes: &'a [GroupNode], id: &str) -> Option<&'a GroupNode> {
    nodes.iter().find_map(|node| {
        if node.id == id {
            Some(node)
        } else {
            find_group(&node.children, id)
        }
    })
}

impl SshProfileTree {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        let filter_editor =
            single_line_editor(crate::t!("ssh-profiles-tree-filter-placeholder"), ctx);
        ctx.subscribe_to_view(&filter_editor, |me, _, event, ctx| {
            me.handle_filter_editor_event(event, ctx);
        });

        let new_group_editor =
            single_line_editor(crate::t!("ssh-profiles-tree-new-group-placeholder"), ctx);
        ctx.subscribe_to_view(&new_group_editor, |me, _, event, ctx| {
            me.handle_new_group_editor_event(event, ctx);
        });

        let menu = ctx.add_typed_action_view(|_| {
            Menu::new()
                .prevent_interaction_with_other_elements()
                .with_drop_shadow()
        });
        // Only the menu closing changes what the tree draws. The menu also reports every
        // move of the pointer over its items, and drawing the tree again for each of those
        // moves the pointer over them once more, without end.
        ctx.subscribe_to_view(&menu, |me, _, event, ctx| {
            if let MenuEvent::Close { via_select_item } = event {
                me.menu_position = None;
                me.menu_target = None;
                // The keys come back to the tree, unless the item chosen gave them to
                // something else already.
                if !via_select_item || me.menu.is_focused(ctx) {
                    ctx.focus_self();
                }
                ctx.notify();
            }
        });

        ctx.subscribe_to_model(&SshProfiles::handle(ctx), |me, _, event, ctx| match event {
            SshProfilesEvent::Changed | SshProfilesEvent::StateChanged => me.refresh_rows(ctx),
            SshProfilesEvent::MemoryChanged => {}
        });

        let zmx_name_editor =
            single_line_editor(crate::t!("ssh-profiles-zmx-new-placeholder"), ctx);
        ctx.subscribe_to_view(&zmx_name_editor, |me, _, event, ctx| {
            me.handle_zmx_name_event(event, ctx);
        });
        ctx.subscribe_to_model(&ZmxSessions::handle(ctx), |_, _, _, ctx| ctx.notify());

        let mut me = Self {
            filter_editor,
            filter: String::new(),
            rows: Vec::new(),
            is_empty: true,
            selected: None,
            row_states: HashMap::new(),
            new_profile_button: MouseStateHandle::default(),
            new_group_button: MouseStateHandle::default(),
            selector_button: MouseStateHandle::default(),
            empty_new_profile_button: MouseStateHandle::default(),
            background_state: MouseStateHandle::default(),
            menu,
            menu_position: None,
            menu_target: None,
            new_group_editor,
            is_naming_new_group: false,
            confirmation: None,
            confirmation_proceed_button: MouseStateHandle::default(),
            confirmation_decline_button: MouseStateHandle::default(),
            scroll_state: ClippedScrollStateHandle::default(),
            zmx_expanded: HashSet::new(),
            // A look into the directories of the PATH, quick enough to make here.
            zmx_local: installed_locally(),
            zmx_naming: None,
            zmx_name_editor,
            zmx_name_tried: false,
            zmx_mouse: RefCell::new(HashMap::new()),
            #[cfg(test)]
            dispatched: Vec::new(),
        };
        me.refresh_rows(ctx);
        me
    }

    /// Reads the rows again from the profiles, the folded groups and the filter.
    fn refresh_rows(&mut self, ctx: &mut ViewContext<Self>) {
        let profiles = SshProfiles::as_ref(ctx);
        let rows = tree_rows(
            profiles.document(),
            profiles.builtins(),
            profiles.state(),
            &self.filter,
        );
        self.is_empty = if self.filter.trim().is_empty() {
            tree_is_empty(&rows)
        } else {
            tree_is_empty(&tree_rows(
                profiles.document(),
                profiles.builtins(),
                profiles.state(),
                "",
            ))
        };
        self.rows = rows;

        let ids: Vec<TreeRowId> = self.rows.iter().map(TreeRow::id).collect();
        self.row_states.retain(|id, _| ids.contains(id));
        for id in &ids {
            self.row_states.entry(id.clone()).or_default();
        }
        if self
            .selected
            .as_ref()
            .is_some_and(|selected| !ids.contains(selected))
        {
            self.selected = None;
        }
        ctx.notify();
    }

    /// Gives the keys to the filter box, as a click into it does.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn focus_filter(&mut self, ctx: &mut ViewContext<Self>) {
        ctx.focus(&self.filter_editor);
    }

    /// Shows the row of this computer, as when it has zmx.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn show_this_computer_for_test(&mut self, ctx: &mut ViewContext<Self>) {
        self.zmx_local = true;
        ctx.notify();
    }

    fn row(&self, id: &TreeRowId) -> Option<&TreeRow> {
        self.rows.iter().find(|row| row.id() == *id)
    }

    fn profile_row(&self, id: &str) -> Option<&TreeProfileRow> {
        self.rows.iter().find_map(|row| match row {
            TreeRow::Profile(row) if row.profile.id == id => Some(row),
            _ => None,
        })
    }

    fn group_row(&self, id: &str) -> Option<&TreeGroupRow> {
        self.rows.iter().find_map(|row| match row {
            TreeRow::Group(group) if group.id == id => Some(group),
            _ => None,
        })
    }

    /// The group's name as the tree shows it: the made-up groups have none of the user's.
    fn group_label(group: &TreeGroupRow) -> String {
        if group.editable {
            group.name.clone()
        } else if group.id == UNGROUPED_ID {
            crate::t!("ssh-profiles-tree-ungrouped")
        } else if group.id == BUILT_IN_GROUP_ID {
            crate::t!("ssh-profiles-tree-built-in")
        } else if group.name == IMPORTED_GROUP_NAME {
            crate::t!("ssh-profiles-tree-imported")
        } else {
            group.name.clone()
        }
    }

    fn dispatch_to_workspace(&mut self, action: WorkspaceAction, ctx: &mut ViewContext<Self>) {
        #[cfg(test)]
        self.dispatched.push(action.clone());
        ctx.dispatch_typed_action_deferred(action);
    }

    fn handle_filter_editor_event(&mut self, event: &EditorEvent, ctx: &mut ViewContext<Self>) {
        match event {
            EditorEvent::Edited(_) => {
                let filter = self.filter_editor.as_ref(ctx).buffer_text(ctx);
                if filter != self.filter {
                    self.filter = filter;
                    self.refresh_rows(ctx);
                }
            }
            EditorEvent::Navigate(NavigationKey::Up) => self.move_selection(-1, ctx),
            EditorEvent::Navigate(NavigationKey::Down) => self.move_selection(1, ctx),
            EditorEvent::Enter => self.launch_selected(ctx),
            EditorEvent::Escape => {
                // The first Escape clears the filter, the next one leaves the box.
                if self.filter.is_empty() {
                    ctx.focus_self();
                } else {
                    self.filter_editor.update(ctx, |editor, ctx| {
                        editor.clear_buffer_and_reset_undo_stack(ctx);
                    });
                    self.filter.clear();
                    self.refresh_rows(ctx);
                }
            }
            _ => {}
        }
    }

    fn handle_new_group_editor_event(&mut self, event: &EditorEvent, ctx: &mut ViewContext<Self>) {
        match event {
            EditorEvent::Enter => {
                let name = self
                    .new_group_editor
                    .as_ref(ctx)
                    .buffer_text(ctx)
                    .trim()
                    .to_string();
                if name.is_empty() {
                    // Nothing typed yet: the row stays for the name.
                    return;
                }
                let id = SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
                    profiles.update(ctx, |document| {
                        document.write_group(ProfileGroup {
                            name,
                            ..Default::default()
                        })
                    })
                });
                self.close_new_group_row(ctx);
                // The rows are read again at once, so that the new group can be selected.
                self.refresh_rows(ctx);
                self.select(Some(TreeRowId::Group(id)), ctx);
            }
            EditorEvent::Escape => self.close_new_group_row(ctx),
            _ => {}
        }
    }

    fn close_new_group_row(&mut self, ctx: &mut ViewContext<Self>) {
        self.is_naming_new_group = false;
        self.new_group_editor.update(ctx, |editor, ctx| {
            editor.clear_buffer_and_reset_undo_stack(ctx);
        });
        ctx.focus_self();
        ctx.notify();
    }

    fn select(&mut self, id: Option<TreeRowId>, ctx: &mut ViewContext<Self>) {
        self.selected = id.filter(|id| self.row(id).is_some());
        if self.selected.is_some() {
            self.scroll_state.scroll_to_position(ScrollTarget {
                position_id: SELECTED_ROW_POSITION_ID.to_string(),
                mode: ScrollToPositionMode::FullyIntoView,
            });
        }
        ctx.notify();
    }

    fn move_selection(&mut self, delta: isize, ctx: &mut ViewContext<Self>) {
        let next = move_tree_selection(&self.rows, self.selected.as_ref(), delta);
        self.select(next, ctx);
    }

    fn set_collapsed(&mut self, group: &str, collapsed: bool, ctx: &mut ViewContext<Self>) {
        // While a filter is typed every listed group is shown open, and a click must not
        // change what is folded behind it.
        if !self.filter.trim().is_empty() {
            return;
        }
        SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
            profiles.update_state(ctx, |state| state.set_collapsed(group, collapsed));
        });
    }

    fn toggle_group(&mut self, group: &str, ctx: &mut ViewContext<Self>) {
        let Some(collapsed) = self.group_row(group).map(|row| row.collapsed) else {
            return;
        };
        self.set_collapsed(group, !collapsed, ctx);
    }

    fn launch(&mut self, id: &str, ctx: &mut ViewContext<Self>) {
        let Some(profile) = self.profile_row(id).map(|row| row.profile.clone()) else {
            return;
        };
        self.dispatch_to_workspace(
            WorkspaceAction::LaunchSshProfile {
                profile: Box::new(profile),
                note_recent: true,
            },
            ctx,
        );
    }

    fn launch_in_split_pane(&mut self, id: &str, ctx: &mut ViewContext<Self>) {
        let Some(profile) = self.profile_row(id).map(|row| row.profile.clone()) else {
            return;
        };
        self.dispatch_to_workspace(
            WorkspaceAction::LaunchSshProfileInSplitPane {
                profile: Box::new(profile),
                note_recent: true,
            },
            ctx,
        );
    }

    fn open_sftp(&mut self, id: &str, ctx: &mut ViewContext<Self>) {
        let Some(profile) = self.profile_row(id).map(|row| row.profile.clone()) else {
            return;
        };
        self.dispatch_to_workspace(WorkspaceAction::OpenSshProfileSftp(Box::new(profile)), ctx);
    }

    fn launch_selected(&mut self, ctx: &mut ViewContext<Self>) {
        match self.selected.clone() {
            Some(TreeRowId::Profile(id)) => self.launch(&id, ctx),
            Some(TreeRowId::Group(id)) => self.toggle_group(&id, ctx),
            None => {}
        }
    }

    fn edit(&mut self, target: SshEditTarget, ctx: &mut ViewContext<Self>) {
        self.dispatch_to_workspace(WorkspaceAction::EditSshProfile(Box::new(target)), ctx);
    }

    /// Opens the editor on a new profile made from the template, in `group` (empty for none).
    fn new_profile(&mut self, group: &str, ctx: &mut ViewContext<Self>) {
        let mut profile = SshProfiles::as_ref(ctx)
            .document()
            .new_profile_from(&template_profile());
        profile.group = group.to_string();
        self.edit(SshEditTarget::Profile(profile), ctx);
    }

    fn duplicate_profile(&mut self, id: &str, ctx: &mut ViewContext<Self>) {
        let Some(base) = self.profile_row(id).map(|row| row.profile.clone()) else {
            return;
        };
        let copy = SshProfiles::as_ref(ctx).document().new_profile_from(&base);
        self.edit(SshEditTarget::Profile(copy), ctx);
    }

    /// The profiles "Open all in group" connects to: the stored ones the tree lists in the
    /// group and in the groups below it.
    fn profiles_to_open(group: &str, profiles: &SshProfiles) -> Vec<Profile> {
        let document = profiles.document();
        let tree = document.group_tree(profiles.builtins());
        find_group(&tree, group)
            .map(|node| {
                node.all_profiles()
                    .into_iter()
                    .filter(|profile| !profile.is_builtin && !document.is_hidden(&profile.id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    fn open_profiles(&mut self, profiles: Vec<Profile>, ctx: &mut ViewContext<Self>) {
        for profile in profiles {
            self.dispatch_to_workspace(
                WorkspaceAction::LaunchSshProfile {
                    profile: Box::new(profile),
                    note_recent: true,
                },
                ctx,
            );
        }
    }

    fn zmx_mouse(&self, key: impl Into<String>) -> MouseStateHandle {
        self.zmx_mouse
            .borrow_mut()
            .entry(key.into())
            .or_default()
            .clone()
    }

    fn handle_zmx_name_event(&mut self, event: &EditorEvent, ctx: &mut ViewContext<Self>) {
        match event {
            EditorEvent::Edited(_) => {
                if self.zmx_name_tried {
                    self.zmx_name_tried = false;
                    ctx.notify();
                }
            }
            EditorEvent::Enter => {
                let Some(host) = self.zmx_naming.clone() else {
                    return;
                };
                let name = self
                    .zmx_name_editor
                    .as_ref(ctx)
                    .buffer_text(ctx)
                    .trim()
                    .to_string();
                if !zmx::is_valid_session_name(&name) {
                    self.zmx_name_tried = true;
                    ctx.notify();
                    return;
                }
                self.close_zmx_name_row(ctx);
                self.open_zmx(&host, &name, ctx);
            }
            EditorEvent::Escape => self.close_zmx_name_row(ctx),
            _ => {}
        }
    }

    fn close_zmx_name_row(&mut self, ctx: &mut ViewContext<Self>) {
        self.zmx_naming = None;
        self.zmx_name_tried = false;
        self.zmx_name_editor.update(ctx, |editor, ctx| {
            editor.clear_buffer_and_reset_undo_stack(ctx);
        });
        ctx.focus_self();
        ctx.notify();
    }

    /// Shows the zmx sessions of `host` under its row, listing them anew, or hides them.
    fn toggle_zmx(&mut self, host: &ZmxHost, ctx: &mut ViewContext<Self>) {
        if self.zmx_expanded.remove(host) {
            if self.zmx_naming.as_ref() == Some(host) {
                self.close_zmx_name_row(ctx);
            }
            if matches!(&self.confirmation, Some(Confirmation::KillZmx { host: asked, .. })
                if asked == host)
            {
                self.confirmation = None;
            }
        } else {
            self.zmx_expanded.insert(host.clone());
            self.refresh_zmx(host, ctx);
        }
        ctx.notify();
    }

    fn refresh_zmx(&mut self, host: &ZmxHost, ctx: &mut ViewContext<Self>) {
        let host = host.clone();
        ZmxSessions::handle(ctx).update(ctx, |sessions, ctx| sessions.refresh_host(host, ctx));
    }

    /// Opens a tab attached to the zmx session `session` of `host`: a tab of this
    /// computer's shell, or one connected to the profile.
    fn open_zmx(&mut self, host: &ZmxHost, session: &str, ctx: &mut ViewContext<Self>) {
        let action = match host {
            ZmxHost::Local => WorkspaceAction::OpenLocalZmxSession(session.to_string()),
            ZmxHost::Profile(id) => {
                let Some(profile) = SshProfiles::as_ref(ctx).find(id).cloned() else {
                    return;
                };
                WorkspaceAction::LaunchSshProfileInZmx {
                    profile: Box::new(profile),
                    session: session.to_string(),
                    through: Vec::new(),
                    asked_user: None,
                }
            }
            // The tree lists the profiles' hosts and this computer.
            ZmxHost::Further(_) => return,
        };
        self.dispatch_to_workspace(action, ctx);
    }

    fn ask(&mut self, confirmation: Confirmation, ctx: &mut ViewContext<Self>) {
        self.confirmation = Some(confirmation);
        self.scroll_state.scroll_to_position(ScrollTarget {
            position_id: QUESTION_POSITION_ID.to_string(),
            mode: ScrollToPositionMode::FullyIntoView,
        });
        // The keys go to the panel, so that Escape leaves the question.
        ctx.focus_self();
        ctx.notify();
    }

    fn answer(&mut self, choice: ConfirmationChoice, ctx: &mut ViewContext<Self>) {
        let Some(confirmation) = self.confirmation.take() else {
            return;
        };
        ctx.notify();
        match (confirmation, choice) {
            (Confirmation::DeleteProfile { id, .. }, ConfirmationChoice::Proceed) => {
                SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
                    profiles.delete_profile(&id, ctx);
                });
            }
            (Confirmation::DeleteGroup { id, .. }, ConfirmationChoice::Proceed) => {
                let has_profiles = SshProfiles::as_ref(ctx)
                    .document()
                    .profiles
                    .iter()
                    .any(|profile| profile.group == id);
                if has_profiles {
                    self.ask(Confirmation::DeleteGroupProfiles { id }, ctx);
                } else {
                    SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
                        profiles.delete_group(&id, false, ctx);
                    });
                }
            }
            // The group goes either way: only deleting its profiles has to be chosen, and
            // leaving the question keeps them.
            (Confirmation::DeleteGroupProfiles { id }, choice) => {
                let delete_profiles = choice == ConfirmationChoice::Proceed;
                SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
                    profiles.delete_group(&id, delete_profiles, ctx);
                });
            }
            (Confirmation::OpenAll { profiles, .. }, ConfirmationChoice::Proceed) => {
                self.open_profiles(profiles, ctx);
            }
            (Confirmation::KillZmx { host, session }, ConfirmationChoice::Proceed) => {
                ZmxSessions::handle(ctx)
                    .update(ctx, |sessions, ctx| sessions.kill_on(host, &session, ctx));
            }
            _ => {}
        }
    }

    fn move_profile(&mut self, profile: &str, group: &str, ctx: &mut ViewContext<Self>) {
        let document = SshProfiles::as_ref(ctx).document();
        let Some(stored) = document.profile(profile) else {
            return;
        };
        if stored.group == group || (!group.is_empty() && document.group(group).is_none()) {
            return;
        }
        SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
            profiles.update(ctx, |document| {
                if let Some(stored) = document
                    .profiles
                    .iter_mut()
                    .find(|stored| stored.id == profile)
                {
                    stored.group = group.to_string();
                }
            });
        });
        self.refresh_rows(ctx);
        self.select(Some(TreeRowId::Profile(profile.to_string())), ctx);
    }

    /// The groups a stored profile can be moved to, as a menu: "Ungrouped", then the user's
    /// groups as the tree nests them. The group it is in is listed and cannot be chosen.
    fn move_to_group_items(
        profile: &Profile,
        profiles: &SshProfiles,
    ) -> Vec<MenuItem<SshProfileTreeAction>> {
        let target = |label: String, icon: Icon, group: String| {
            MenuItemFields::new(label)
                .with_icon(icon)
                .with_disabled(profile.group == group)
                .with_on_select_action(SshProfileTreeAction::MoveProfile {
                    profile: profile.id.clone(),
                    group,
                })
                .into_item()
        };
        let document = profiles.document();
        let mut items = vec![target(
            crate::t!("ssh-profiles-tree-ungrouped"),
            Icon::Folder,
            String::new(),
        )];
        for (id, path) in move_targets(document) {
            let Some(group) = document.group(&id) else {
                continue;
            };
            // A group inside another stands under it, moved in by its depth.
            let indent = "    ".repeat(path.len().saturating_sub(1));
            items.push(target(
                format!("{indent}{}", group.name),
                icons::group_icon(&group.icon),
                id,
            ));
        }
        items
    }

    fn menu_items(
        &self,
        target: Option<&TreeRowId>,
        profiles: &SshProfiles,
    ) -> Vec<MenuItem<SshProfileTreeAction>> {
        let item = |label: String, icon: Option<Icon>, action: SshProfileTreeAction| {
            let mut fields = MenuItemFields::new(label).with_on_select_action(action);
            if let Some(icon) = icon {
                fields = fields.with_icon(icon);
            }
            fields
        };
        match target.and_then(|id| self.row(id)) {
            Some(TreeRow::Profile(row)) => {
                let id = row.profile.id.clone();
                let stored = !row.profile.is_builtin;
                let mut items = vec![
                    item(
                        crate::t!("ssh-profiles-tree-run"),
                        Some(Icon::Play),
                        SshProfileTreeAction::Launch(id.clone()),
                    )
                    .into_item(),
                    item(
                        crate::t!("ssh-profiles-tree-run-in-split-pane"),
                        Some(Icon::LayoutAlt01),
                        SshProfileTreeAction::LaunchInSplitPane(id.clone()),
                    )
                    .into_item(),
                    item(
                        crate::t!("ssh-profiles-sftp-open"),
                        Some(Icon::Folder),
                        SshProfileTreeAction::OpenSftp(id.clone()),
                    )
                    .into_item(),
                    // A built-in profile is not edited in place: it is duplicated instead.
                    item(
                        crate::t!("ssh-profiles-tree-edit-profile"),
                        Some(Icon::Pencil),
                        SshProfileTreeAction::EditProfile(id.clone()),
                    )
                    .with_disabled(!stored)
                    .into_item(),
                    item(
                        crate::t!("ssh-profiles-tree-duplicate"),
                        Some(Icon::Copy),
                        SshProfileTreeAction::DuplicateProfile(id.clone()),
                    )
                    .into_item(),
                    item(
                        crate::t!("ssh-profiles-edit-memory"),
                        Some(Icon::Notebook),
                        SshProfileTreeAction::EditMemory(id.clone()),
                    )
                    .with_disabled(memory_path_of_profile(&row.profile, profiles).is_none())
                    .into_item(),
                    item(
                        crate::t!("ssh-profiles-tree-hide"),
                        Some(Icon::EyeOff),
                        SshProfileTreeAction::HideProfile(id.clone()),
                    )
                    .into_item(),
                ];
                if stored {
                    items.push(MenuItem::Submenu {
                        fields: MenuItemFields::new_submenu(crate::t!(
                            "ssh-profiles-tree-move-to-group"
                        ))
                        .with_icon(Icon::Folder),
                        menu: SubMenu::new(Self::move_to_group_items(&row.profile, profiles)),
                    });
                    items.push(MenuItem::Separator);
                    items.push(
                        item(
                            crate::t!("ssh-profiles-tree-delete"),
                            Some(Icon::Trash),
                            SshProfileTreeAction::AskDeleteProfile(id),
                        )
                        .into_item(),
                    );
                }
                items
            }
            Some(TreeRow::Group(group)) => {
                let id = group.id.clone();
                // The chevron the group's row gets by it.
                let (fold_label, fold_icon) = if group.collapsed {
                    (
                        crate::t!("ssh-profiles-tree-expand-group"),
                        Icon::ChevronDown,
                    )
                } else {
                    (
                        crate::t!("ssh-profiles-tree-collapse-group"),
                        Icon::ChevronRight,
                    )
                };
                let mut items = vec![
                    item(
                        fold_label,
                        Some(fold_icon),
                        SshProfileTreeAction::ToggleGroup(id.clone()),
                    )
                    .with_disabled(!self.filter.trim().is_empty())
                    .into_item(),
                    item(
                        crate::t!("ssh-profiles-tree-open-all"),
                        Some(Icon::Play),
                        SshProfileTreeAction::OpenAllInGroup(id.clone()),
                    )
                    .with_disabled(Self::profiles_to_open(&id, profiles).is_empty())
                    .into_item(),
                    MenuItem::Separator,
                ];
                if group.editable || group.id == UNGROUPED_ID {
                    let into = if group.editable {
                        id.clone()
                    } else {
                        String::new()
                    };
                    items.push(
                        item(
                            crate::t!("ssh-profiles-tree-new-profile-in-group"),
                            Some(Icon::Plus),
                            SshProfileTreeAction::NewProfileInGroup(into),
                        )
                        .into_item(),
                    );
                }
                items.push(
                    item(
                        crate::t!("ssh-profiles-tree-edit-group"),
                        Some(Icon::Pencil),
                        SshProfileTreeAction::EditGroup(id.clone()),
                    )
                    .with_disabled(!group.editable)
                    .into_item(),
                );
                if group.editable {
                    items.push(
                        item(
                            crate::t!("ssh-profiles-tree-delete-group"),
                            Some(Icon::Trash),
                            SshProfileTreeAction::AskDeleteGroup(id),
                        )
                        .into_item(),
                    );
                }
                items
            }
            None => vec![
                item(
                    crate::t!("ssh-profiles-tree-new-profile"),
                    Some(Icon::Plus),
                    SshProfileTreeAction::NewProfile,
                )
                .into_item(),
                item(
                    crate::t!("ssh-profiles-tree-new-group"),
                    Some(Icon::Folder),
                    SshProfileTreeAction::NewGroup,
                )
                .into_item(),
                MenuItem::Separator,
                item(
                    crate::t!("ssh-profiles-tree-manage-profiles"),
                    Some(Icon::Settings),
                    SshProfileTreeAction::ManageProfiles,
                )
                .into_item(),
            ],
        }
    }

    /// An icon button `size` wide and high, its icon `padding` inside it, with a tooltip.
    fn icon_button(
        appearance: &Appearance,
        icon: Icon,
        size: f32,
        padding: f32,
        tooltip: String,
        state: MouseStateHandle,
        action: SshProfileTreeAction,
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
        .with_style(UiComponentStyles {
            width: Some(size),
            height: Some(size),
            padding: Some(Coords::uniform(padding)),
            ..Default::default()
        })
        .with_tooltip(move || tooltip)
        .build()
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
        .with_cursor(Cursor::PointingHand)
        .finish()
    }

    fn render_toolbar(&self, appearance: &Appearance) -> Box<dyn Element> {
        let button = |icon, key: String, state: &MouseStateHandle, action| {
            Self::icon_button(
                appearance,
                icon,
                TOOLBAR_BUTTON_SIZE,
                TOOLBAR_BUTTON_PADDING,
                key,
                state.clone(),
                action,
            )
        };
        let create = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(4.0)
            .with_main_axis_size(MainAxisSize::Min)
            .with_child(button(
                Icon::Plus,
                crate::t!("ssh-profiles-tree-new-profile"),
                &self.new_profile_button,
                SshProfileTreeAction::NewProfile,
            ))
            .with_child(button(
                Icon::Folder,
                crate::t!("ssh-profiles-tree-new-group"),
                &self.new_group_button,
                SshProfileTreeAction::NewGroup,
            ))
            .finish();
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(create)
            .with_child(button(
                Icon::Search,
                crate::t!("ssh-profiles-tree-select-profile"),
                &self.selector_button,
                SshProfileTreeAction::OpenSelector,
            ))
            .finish()
    }

    fn render_input(
        editor: &ViewHandle<EditorView>,
        focused_border: bool,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        appearance
            .ui_builder()
            .text_input(editor.clone())
            .with_style(widgets::input_styles(appearance.theme(), focused_border))
            .build()
            .finish()
    }

    /// The row a new group's name is typed into: a folder and the input, as the group rows
    /// are laid out.
    fn render_new_group_row(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let icon = Self::render_icon(Icon::Folder, theme.sub_text_color(theme.background()));
        Container::new(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(ROW_SPACING)
                .with_child(icon)
                .with_child(
                    Shrinkable::new(
                        1.0,
                        Self::render_input(&self.new_group_editor, true, appearance),
                    )
                    .finish(),
                )
                .finish(),
        )
        .with_padding_left(PANEL_PADDING + ROW_PADDING_HORIZONTAL)
        .with_padding_right(PANEL_PADDING)
        .with_padding_bottom(6.0)
        .finish()
    }

    fn render_icon(icon: Icon, color: Fill) -> Box<dyn Element> {
        widgets::icon(icon, color, ROW_ICON_SIZE)
    }

    fn render_indent(depth: usize) -> Box<dyn Element> {
        ConstrainedBox::new(Empty::new().finish())
            .with_width(depth as f32 * DEPTH_INDENT)
            .finish()
    }

    /// What stands before the icon of a row under a host at `depth`: the host's indent, one
    /// step more, and the place of the host's chevron, so that the rows' icons line up one
    /// step in from the host's.
    fn render_zmx_lead(depth: usize) -> Box<dyn Element> {
        ConstrainedBox::new(Empty::new().finish())
            .with_width((depth + 1) as f32 * DEPTH_INDENT + ZMX_TOGGLE_SIZE)
            .finish()
    }

    /// Wraps a row's content with its background, its clicks and its menu.
    fn render_row_frame(
        &self,
        id: TreeRowId,
        state: MouseStateHandle,
        content: impl FnOnce(bool) -> Box<dyn Element> + 'static,
        appearance: &Appearance,
    ) -> Hoverable {
        // The row is marked while it is selected, while its menu is open and while a
        // question about it is asked.
        let is_selected = self.selected.as_ref() == Some(&id)
            || self.menu_target.as_ref() == Some(&id)
            || self
                .confirmation
                .as_ref()
                .is_some_and(|confirmation| confirmation.row().as_ref() == Some(&id));
        let selected_background = widgets::row_background(appearance.theme(), true, false);
        let hovered_background = widgets::row_background(appearance.theme(), false, true);
        let click_id = id.clone();
        let double_click_id = id.clone();
        let menu_id = id;
        Hoverable::new(state, move |mouse| {
            let hovered = mouse.is_hovered();
            let mut container = Container::new(
                ConstrainedBox::new(content(hovered))
                    .with_height(ROW_CONTENT_HEIGHT)
                    .finish(),
            )
            .with_padding_top(ROW_PADDING_VERTICAL)
            .with_padding_bottom(ROW_PADDING_VERTICAL)
            .with_padding_left(ROW_PADDING_HORIZONTAL)
            .with_padding_right(ROW_PADDING_HORIZONTAL)
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.0)));
            let background = if is_selected {
                selected_background
            } else if hovered {
                hovered_background
            } else {
                None
            };
            if let Some(background) = background {
                container = container.with_background(background);
            }
            container.finish()
        })
        .with_cursor(Cursor::PointingHand)
        // A click on one of the row's buttons is the button's alone.
        .with_defer_events_to_children()
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(SshProfileTreeAction::ClickRow(click_id.clone()));
        })
        .on_double_click(move |ctx, _, _| {
            // A double click also arrives as two clicks, which only select a profile and
            // fold a group twice over: connecting is left to this handler alone.
            if let TreeRowId::Profile(profile) = &double_click_id {
                ctx.dispatch_typed_action(SshProfileTreeAction::Launch(profile.clone()));
            }
        })
        .on_right_click(move |ctx, _, position| {
            let offset = match ctx.element_position_by_id(POSITION_ID) {
                Some(bounds) => position - bounds.origin(),
                None => position,
            };
            ctx.dispatch_typed_action(SshProfileTreeAction::OpenMenu {
                target: Some(menu_id.clone()),
                position: offset,
            });
        })
    }

    fn render_group_row(&self, group: &TreeGroupRow, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let muted = theme.sub_text_color(theme.background());
        let id = TreeRowId::Group(group.id.clone());
        let Some(state) = self.row_states.get(&id) else {
            return Empty::new().finish();
        };

        let chevron = Self::render_icon(
            if group.collapsed {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            },
            muted,
        );
        // The group's own icon in its own colour; one without is a folder.
        let folder = Self::render_icon(
            icons::group_icon(&group.icon),
            icons::tint(&group.color, muted),
        );
        let name = widgets::name_text(
            Self::group_label(group),
            theme.main_text_color(theme.background()).into(),
            appearance,
        )
        .finish();
        let count = widgets::badge(group.count.to_string(), appearance);
        let content = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(ROW_SPACING)
            .with_child(Self::render_indent(group.depth))
            .with_child(chevron)
            .with_child(folder)
            .with_child(Shrinkable::new(1.0, name).finish())
            .with_child(count)
            .finish();

        let row = self
            .render_row_frame(id.clone(), state.row.clone(), move |_| content, appearance)
            .finish();
        // A profile is dropped onto a group of the user's, or onto "Ungrouped" to leave its
        // group; the made-up groups of built-in profiles take none.
        let row = if group.editable {
            DropTarget::new(
                row,
                GroupDropData {
                    group: group.id.clone(),
                },
            )
            .finish()
        } else if group.id == UNGROUPED_ID {
            DropTarget::new(
                row,
                GroupDropData {
                    group: String::new(),
                },
            )
            .finish()
        } else {
            row
        };
        self.with_question(&id, self.mark_if_selected(&id, row), appearance)
    }

    fn render_profile_row(
        &self,
        row: &TreeProfileRow,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let muted = theme.sub_text_color(theme.background());
        let profile_id = row.profile.id.clone();
        let id = TreeRowId::Profile(profile_id.clone());
        let Some(state) = self.row_states.get(&id) else {
            return Empty::new().finish();
        };
        let is_stored = !row.profile.is_builtin;

        let icon = Self::render_icon(
            icons::profile_icon(&row.profile.icon),
            icons::tint(&row.color, muted),
        );
        let name = widgets::name_text(
            row.profile.name.clone(),
            theme.main_text_color(theme.background()).into(),
            appearance,
        )
        .finish();
        let description =
            widgets::description_text(row.description.clone(), muted.into(), appearance).finish();
        let texts = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(ROW_SPACING)
            // The name gives way last: a long one keeps three quarters of the row.
            .with_child(Shrinkable::new(3.0, name).finish())
            .with_child(Shrinkable::new(1.0, description).finish())
            .finish();

        let launch_button = Self::icon_button(
            appearance,
            Icon::Play,
            ROW_BUTTON_SIZE,
            ROW_BUTTON_PADDING,
            crate::t!("ssh-profiles-tree-run"),
            state.launch_button.clone(),
            SshProfileTreeAction::Launch(profile_id.clone()),
        );
        // A built-in profile is not edited in place: its button opens the editor on a copy.
        let edit_button = if is_stored {
            Self::icon_button(
                appearance,
                Icon::Pencil,
                ROW_BUTTON_SIZE,
                ROW_BUTTON_PADDING,
                crate::t!("ssh-profiles-tree-edit-profile"),
                state.edit_button.clone(),
                SshProfileTreeAction::EditProfile(profile_id.clone()),
            )
        } else {
            Self::icon_button(
                appearance,
                Icon::Copy,
                ROW_BUTTON_SIZE,
                ROW_BUTTON_PADDING,
                crate::t!("ssh-profiles-tree-duplicate"),
                state.edit_button.clone(),
                SshProfileTreeAction::DuplicateProfile(profile_id.clone()),
            )
        };
        let depth = row.depth;
        let zmx_toggle = self.render_zmx_toggle(
            ZmxHost::Profile(profile_id.clone()),
            format!("zmx-toggle-{profile_id}"),
            appearance,
        );
        let content = move |hovered: bool| {
            let mut content = Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(ROW_SPACING)
                .with_child(Self::render_indent(depth))
                .with_child(zmx_toggle)
                .with_child(icon)
                .with_child(Shrinkable::new(1.0, texts).finish());
            if hovered {
                content.add_child(
                    Flex::row()
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_spacing(2.0)
                        .with_child(launch_button)
                        .with_child(edit_button)
                        .finish(),
                );
            }
            content.finish()
        };
        let hoverable = self
            .render_row_frame(id.clone(), state.row.clone(), content, appearance)
            .finish();

        // A stored profile is dragged onto a group to move it there.
        let row_element = if is_stored {
            let dragged = profile_id;
            let draggable = Draggable::new(state.drag.clone(), hoverable)
                .with_accepted_by_drop_target_fn(|drop_data, _| {
                    if drop_data.as_any().downcast_ref::<GroupDropData>().is_some() {
                        AcceptedByDropTarget::Yes
                    } else {
                        AcceptedByDropTarget::No
                    }
                })
                .on_drop(move |ctx, _, _, data| {
                    if let Some(drop) =
                        data.and_then(|data| data.as_any().downcast_ref::<GroupDropData>())
                    {
                        ctx.dispatch_typed_action(SshProfileTreeAction::MoveProfile {
                            profile: dragged.clone(),
                            group: drop.group.clone(),
                        });
                    }
                })
                .finish();
            // While it is dragged, the draggable reports the place it is drawn at as its
            // own; the container keeps the row's place in the list for the drop target.
            Container::new(draggable).finish()
        } else {
            hoverable
        };

        // Dropping onto a profile puts the dragged one into that profile's group.
        let group_is_users = self
            .group_row(&row.group)
            .is_some_and(|group| group.editable);
        let row_element = if group_is_users {
            DropTarget::new(
                row_element,
                GroupDropData {
                    group: row.group.clone(),
                },
            )
            .finish()
        } else if row.group == UNGROUPED_ID {
            DropTarget::new(
                row_element,
                GroupDropData {
                    group: String::new(),
                },
            )
            .finish()
        } else {
            row_element
        };
        self.with_question(&id, self.mark_if_selected(&id, row_element), appearance)
    }

    /// The chevron that shows or hides a host's zmx sessions under its row.
    fn render_zmx_toggle(
        &self,
        host: ZmxHost,
        key: String,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let expanded = self.zmx_expanded.contains(&host);
        let (icon, tooltip) = if expanded {
            (
                Icon::ChevronDown,
                crate::t!("ssh-profiles-zmx-hide-sessions"),
            )
        } else {
            (
                Icon::ChevronRight,
                crate::t!("ssh-profiles-zmx-show-sessions"),
            )
        };
        Self::icon_button(
            appearance,
            icon,
            ZMX_TOGGLE_SIZE,
            ZMX_TOGGLE_PADDING,
            tooltip,
            self.zmx_mouse(key),
            SshProfileTreeAction::ToggleZmx(host),
        )
    }

    /// The row of this computer, above the groups: its zmx sessions unfold under it.
    fn render_this_computer_row(
        &self,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let muted = theme.sub_text_color(theme.background());
        let host = ZmxHost::Local;
        let toggle = self.render_zmx_toggle(host.clone(), "zmx-toggle-local".into(), appearance);
        let name = widgets::name_text(
            crate::t!("ssh-profiles-zmx-this-computer"),
            theme.main_text_color(theme.background()).into(),
            appearance,
        )
        .finish();
        let mut content = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(ROW_SPACING)
            .with_child(toggle)
            .with_child(Self::render_icon(Icon::Laptop, muted))
            .with_child(Shrinkable::new(1.0, name).finish());
        let count = ZmxSessions::as_ref(app)
            .state(&host)
            .and_then(|state| match &state.listing {
                ZmxListing::Loaded(sessions) => Some(sessions.len()),
                _ => None,
            });
        if let Some(count) = count {
            content.add_child(widgets::badge(count.to_string(), appearance));
        }
        let content = content.finish();
        self.render_zmx_frame("zmx-row-local".into(), false, move |_| content, appearance)
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(SshProfileTreeAction::ToggleZmx(ZmxHost::Local));
            })
            .finish()
    }

    /// The frame of a row of the zmx sessions: its padding, height and background, as the
    /// other rows have them.
    fn render_zmx_frame(
        &self,
        key: String,
        marked: bool,
        content: impl FnOnce(bool) -> Box<dyn Element> + 'static,
        appearance: &Appearance,
    ) -> Hoverable {
        let selected_background = widgets::row_background(appearance.theme(), true, false);
        let hovered_background = widgets::row_background(appearance.theme(), false, true);
        Hoverable::new(self.zmx_mouse(key), move |mouse| {
            let mut container = Container::new(
                ConstrainedBox::new(content(mouse.is_hovered()))
                    .with_height(ROW_CONTENT_HEIGHT)
                    .finish(),
            )
            .with_padding_top(ROW_PADDING_VERTICAL)
            .with_padding_bottom(ROW_PADDING_VERTICAL)
            .with_padding_left(ROW_PADDING_HORIZONTAL)
            .with_padding_right(ROW_PADDING_HORIZONTAL)
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.0)));
            let background = if marked {
                selected_background
            } else if mouse.is_hovered() {
                hovered_background
            } else {
                None
            };
            if let Some(background) = background {
                container = container.with_background(background);
            }
            container.finish()
        })
        .with_cursor(Cursor::PointingHand)
        .with_defer_events_to_children()
    }

    /// A line under a host's row that says something instead of listing sessions: that
    /// they are being listed, that there are none, or why they could not be.
    fn render_zmx_message(
        &self,
        host: &ZmxHost,
        depth: usize,
        text: String,
        is_error: bool,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let color = if is_error {
            theme.ui_error_color()
        } else {
            theme.sub_text_color(theme.background()).into()
        };
        // An error is read in full, over as many lines as it takes.
        let text = if is_error {
            Text::new(text, appearance.ui_font_family(), appearance.ui_font_size())
                .with_color(color)
                .finish()
        } else {
            widgets::description_text(text, color, appearance).finish()
        };
        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(ROW_SPACING)
            .with_child(Self::render_zmx_lead(depth))
            .with_child(Shrinkable::new(1.0, text).finish());
        if is_error {
            row.add_child(Self::icon_button(
                appearance,
                Icon::Refresh,
                ROW_BUTTON_SIZE,
                ROW_BUTTON_PADDING,
                crate::t!("ssh-profiles-zmx-retry"),
                self.zmx_mouse(format!("zmx-retry-{host:?}")),
                SshProfileTreeAction::RefreshZmx(host.clone()),
            ));
        }
        let row = if is_error {
            ConstrainedBox::new(row.finish())
                .with_min_height(ROW_CONTENT_HEIGHT)
                .finish()
        } else {
            ConstrainedBox::new(row.finish())
                .with_height(ROW_CONTENT_HEIGHT)
                .finish()
        };
        Container::new(row)
            .with_padding_top(ROW_PADDING_VERTICAL)
            .with_padding_bottom(ROW_PADDING_VERTICAL)
            .with_padding_left(ROW_PADDING_HORIZONTAL)
            .with_padding_right(ROW_PADDING_HORIZONTAL)
            .finish()
    }

    /// One zmx session under its host's row: its name, its working directory, how many
    /// clients it has, and, under the pointer, the buttons that detach them and end it. A
    /// click opens a tab attached to it.
    fn render_zmx_session_row(
        &self,
        host: &ZmxHost,
        depth: usize,
        session: &SessionInfo,
        busy: bool,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let muted = theme.sub_text_color(theme.background());
        let name = session.name.clone();
        let key = format!("{host:?}-{name}");
        let home = match host {
            ZmxHost::Local => std::env::var("HOME").ok(),
            ZmxHost::Profile(_) | ZmxHost::Further(_) => None,
        };
        let name_text = widgets::name_text(
            name.clone(),
            theme.main_text_color(theme.background()).into(),
            appearance,
        )
        .finish();
        let mut texts = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(ROW_SPACING)
            .with_child(Shrinkable::new(3.0, name_text).finish());
        // The working directory stands where a profile's description does; the other
        // details are in the tooltips of the toolbar's list.
        if let Some(cwd) = &session.cwd {
            texts.add_child(
                Shrinkable::new(
                    1.0,
                    widgets::description_text(
                        zmx::short_path(cwd, home.as_deref()),
                        muted.into(),
                        appearance,
                    )
                    .finish(),
                )
                .finish(),
            );
        }
        let texts = texts.finish();
        let clients = session.clients.unwrap_or_default();
        // How many clients the session has, or that zmx cannot reach it, beside its name;
        // the other details are in the toolbar's list.
        let mut details = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(ROW_SPACING);
        for mut detail in zmx_view::details(session, zmx_view::now(), home.as_deref()) {
            // The panel is narrow: the count alone, with its icon and tooltip saying what
            // it counts, leaves the name its room.
            if detail.kind == zmx_view::DetailKind::Clients {
                detail.text = clients.to_string();
            }
            if matches!(
                detail.kind,
                zmx_view::DetailKind::Clients | zmx_view::DetailKind::Unreachable
            ) {
                let mouse = self.zmx_mouse(format!("zmx-detail-{key}-{:?}", detail.kind));
                details.add_child(zmx_view::render_detail(detail, mouse, appearance));
            }
        }
        let details = details.finish();
        let mut buttons = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(2.0);
        if busy {
            buttons.add_child(Self::render_icon(Icon::Loading, muted));
        } else {
            if clients > 0 {
                buttons.add_child(Self::icon_button(
                    appearance,
                    Icon::LogOut,
                    ROW_BUTTON_SIZE,
                    ROW_BUTTON_PADDING,
                    crate::t!("ssh-profiles-zmx-detach-all"),
                    self.zmx_mouse(format!("zmx-detach-{key}")),
                    SshProfileTreeAction::DetachZmx {
                        host: host.clone(),
                        session: name.clone(),
                    },
                ));
            }
            buttons.add_child(Self::icon_button(
                appearance,
                Icon::Trash,
                ROW_BUTTON_SIZE,
                ROW_BUTTON_PADDING,
                crate::t!("ssh-profiles-zmx-kill"),
                self.zmx_mouse(format!("zmx-kill-{key}")),
                SshProfileTreeAction::AskKillZmx {
                    host: host.clone(),
                    session: name.clone(),
                },
            ));
        }
        let buttons = buttons.finish();
        let asked = self
            .confirmation
            .as_ref()
            .is_some_and(|confirmation| confirmation.is_about_zmx_session(host, &name));
        let session_icon = Self::render_icon(Icon::LayersThree01, muted);
        let content = move |hovered: bool| {
            let mut content = Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(ROW_SPACING)
                .with_child(Self::render_zmx_lead(depth))
                .with_child(session_icon)
                .with_child(Shrinkable::new(1.0, texts).finish())
                .with_child(details);
            // The buttons stay while a change is under way or its end is asked about.
            if hovered || busy || asked {
                content.add_child(buttons);
            }
            content.finish()
        };
        let open_host = host.clone();
        let open_name = name.clone();
        let row = self
            .render_zmx_frame(format!("zmx-row-{key}"), asked, content, appearance)
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(SshProfileTreeAction::OpenZmx {
                    host: open_host.clone(),
                    session: open_name.clone(),
                });
            })
            .finish();
        match &self.confirmation {
            Some(confirmation) if asked => Flex::column()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_child(row)
                .with_child(self.render_confirmation(confirmation, appearance))
                .finish(),
            _ => row,
        }
    }

    /// The rows under a host's row while its zmx sessions are shown: the sessions, or what
    /// stands for them, and the row that starts a new one.
    fn render_zmx_rows(
        &self,
        host: &ZmxHost,
        depth: usize,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Vec<Box<dyn Element>> {
        let theme = appearance.theme();
        let muted = theme.sub_text_color(theme.background());
        let state = ZmxSessions::as_ref(app)
            .state(host)
            .cloned()
            .unwrap_or_default();
        let mut rows = Vec::new();
        if let Some(failure) = &state.failure {
            rows.push(self.render_zmx_message(host, depth, failure.clone(), true, appearance));
        }
        match &state.listing {
            ZmxListing::Loading => rows.push(self.render_zmx_message(
                host,
                depth,
                crate::t!("ssh-profiles-zmx-loading"),
                false,
                appearance,
            )),
            ZmxListing::Failed(error) => {
                rows.push(self.render_zmx_message(host, depth, error.clone(), true, appearance))
            }
            ZmxListing::Loaded(sessions) if sessions.is_empty() => {
                rows.push(self.render_zmx_message(
                    host,
                    depth,
                    crate::t!("ssh-profiles-zmx-empty"),
                    false,
                    appearance,
                ))
            }
            ZmxListing::Loaded(sessions) => {
                for session in sessions {
                    let busy = state.busy.contains(&session.name);
                    rows.push(self.render_zmx_session_row(host, depth, session, busy, appearance));
                }
            }
        }
        // A new session: its name is typed in place of the row that offers it.
        if self.zmx_naming.as_ref() == Some(host) {
            let mut input = Flex::column()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(4.0)
                .with_child(Self::render_input(&self.zmx_name_editor, true, appearance));
            if self.zmx_name_tried {
                input.add_child(
                    widgets::description_text(
                        crate::t!("ssh-profiles-zmx-invalid-name"),
                        theme.ui_error_color(),
                        appearance,
                    )
                    .finish(),
                );
            }
            rows.push(
                Container::new(
                    Flex::row()
                        .with_main_axis_size(MainAxisSize::Max)
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_spacing(ROW_SPACING)
                        .with_child(Self::render_zmx_lead(depth))
                        .with_child(Self::render_icon(Icon::Plus, muted))
                        .with_child(Shrinkable::new(1.0, input.finish()).finish())
                        .finish(),
                )
                .with_padding_top(ROW_PADDING_VERTICAL)
                .with_padding_bottom(ROW_PADDING_VERTICAL)
                .with_padding_left(ROW_PADDING_HORIZONTAL)
                .with_padding_right(ROW_PADDING_HORIZONTAL)
                .finish(),
            );
        } else if !matches!(state.listing, ZmxListing::Failed(_)) {
            let content = Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(ROW_SPACING)
                .with_child(Self::render_zmx_lead(depth))
                .with_child(Self::render_icon(Icon::Plus, muted))
                .with_child(
                    Shrinkable::new(
                        1.0,
                        widgets::description_text(
                            crate::t!("ssh-profiles-zmx-new-row"),
                            muted.into(),
                            appearance,
                        )
                        .finish(),
                    )
                    .finish(),
                )
                .finish();
            let new_host = host.clone();
            rows.push(
                self.render_zmx_frame(
                    format!("zmx-new-{host:?}"),
                    false,
                    move |_| content,
                    appearance,
                )
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(SshProfileTreeAction::NewZmx(new_host.clone()));
                })
                .finish(),
            );
        }
        rows
    }

    /// Notes where the selected row is, for scrolling it into view.
    fn mark_if_selected(&self, id: &TreeRowId, row: Box<dyn Element>) -> Box<dyn Element> {
        if self.selected.as_ref() == Some(id) {
            SavePosition::new(row, SELECTED_ROW_POSITION_ID).finish()
        } else {
            row
        }
    }

    /// The row with the question asked about it right under it, when there is one.
    fn with_question(
        &self,
        id: &TreeRowId,
        row: Box<dyn Element>,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        match &self.confirmation {
            Some(confirmation) if confirmation.row().as_ref() == Some(id) => Flex::column()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_child(row)
                .with_child(self.render_confirmation(confirmation, appearance))
                .finish(),
            _ => row,
        }
    }

    fn render_message(text: String, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        Text::new(
            text,
            appearance.ui_font_family(),
            appearance.ui_font_subheading(),
        )
        .with_color(theme.sub_text_color(theme.background()).into())
        .finish()
    }

    fn render_empty_state(&self, appearance: &Appearance) -> Box<dyn Element> {
        let button = appearance
            .ui_builder()
            .button(
                ButtonVariant::Secondary,
                self.empty_new_profile_button.clone(),
            )
            .with_text_label(crate::t!("ssh-profiles-tree-new-profile"))
            .build()
            .on_click(|ctx, _, _| ctx.dispatch_typed_action(SshProfileTreeAction::NewProfile))
            .with_cursor(Cursor::PointingHand)
            .finish();
        Container::new(
            Flex::column()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Start)
                .with_spacing(12.0)
                .with_child(Self::render_message(
                    crate::t!("ssh-profiles-tree-empty"),
                    appearance,
                ))
                .with_child(button)
                .finish(),
        )
        .with_padding_top(16.0)
        .with_padding_bottom(16.0)
        .with_padding_left(ROW_PADDING_HORIZONTAL)
        .with_padding_right(ROW_PADDING_HORIZONTAL)
        .finish()
    }

    fn render_rows(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let mut column = Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        // This computer's zmx sessions come first, while no filter is typed.
        if self.zmx_local && self.filter.trim().is_empty() {
            column.add_child(self.render_this_computer_row(appearance, app));
            if self.zmx_expanded.contains(&ZmxHost::Local) {
                for row in self.render_zmx_rows(&ZmxHost::Local, 0, appearance, app) {
                    column.add_child(row);
                }
            }
        }
        if self.is_empty {
            column.add_child(self.render_empty_state(appearance));
        } else if self.rows.is_empty() {
            column.add_child(
                Container::new(Self::render_message(
                    crate::t!("ssh-profiles-tree-no-matches"),
                    appearance,
                ))
                .with_padding_top(16.0)
                .with_padding_left(ROW_PADDING_HORIZONTAL)
                .with_padding_right(ROW_PADDING_HORIZONTAL)
                .finish(),
            );
        } else {
            // A question about a row that is not listed (its group is folded) stands first.
            if let Some(confirmation) = &self.confirmation {
                let listed = confirmation
                    .row()
                    .is_some_and(|row| self.row(&row).is_some());
                if confirmation.row().is_some() && !listed {
                    column.add_child(self.render_confirmation(confirmation, appearance));
                }
            }
            for row in &self.rows {
                column.add_child(match row {
                    TreeRow::Group(group) => self.render_group_row(group, appearance),
                    TreeRow::Profile(profile) => self.render_profile_row(profile, appearance),
                });
                if let TreeRow::Profile(profile) = row {
                    let host = ZmxHost::Profile(profile.profile.id.clone());
                    if self.zmx_expanded.contains(&host) {
                        for zmx_row in self.render_zmx_rows(&host, profile.depth, appearance, app) {
                            column.add_child(zmx_row);
                        }
                    }
                }
            }
        }
        column.finish()
    }

    fn render_confirmation(
        &self,
        confirmation: &Confirmation,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        // Each question: its text, the button that goes on (and whether it destroys
        // something), and the other button.
        let (message, proceed, proceed_variant, decline) = match confirmation {
            Confirmation::DeleteProfile { name, .. } | Confirmation::DeleteGroup { name, .. } => (
                crate::t!("ssh-profiles-tree-delete-question", name = name.clone()),
                crate::t!("ssh-profiles-tree-delete"),
                ButtonVariant::Error,
                crate::t!("ssh-profiles-tree-keep"),
            ),
            Confirmation::DeleteGroupProfiles { .. } => (
                crate::t!("ssh-profiles-tree-delete-group-profiles-question"),
                crate::t!("ssh-profiles-tree-delete"),
                ButtonVariant::Error,
                crate::t!("ssh-profiles-tree-move-to-ungrouped"),
            ),
            Confirmation::OpenAll { profiles, .. } => (
                crate::t!(
                    "ssh-profiles-tree-open-all-question",
                    count = profiles.len()
                ),
                crate::t!("ssh-profiles-tree-open"),
                ButtonVariant::Accent,
                crate::t!("ssh-profiles-tree-cancel"),
            ),
            Confirmation::KillZmx { session, .. } => (
                crate::t!("ssh-profiles-zmx-kill-question", name = session.clone()),
                crate::t!("ssh-profiles-zmx-kill"),
                ButtonVariant::Error,
                crate::t!("ssh-profiles-zmx-cancel"),
            ),
        };
        let message = Text::new(
            message,
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(theme.main_text_color(theme.surface_2()).into())
        .finish();
        let button = |variant, state: &MouseStateHandle, label: String, choice| {
            appearance
                .ui_builder()
                .button(variant, state.clone())
                .with_text_label(label)
                .build()
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(SshProfileTreeAction::Confirm(choice));
                })
                .with_cursor(Cursor::PointingHand)
                .finish()
        };
        // The buttons wrap where the panel is too narrow for both in one line.
        let buttons = Wrap::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_spacing(8.0)
            .with_run_spacing(8.0)
            .with_child(button(
                ButtonVariant::Secondary,
                &self.confirmation_decline_button,
                decline,
                ConfirmationChoice::Decline,
            ))
            .with_child(button(
                proceed_variant,
                &self.confirmation_proceed_button,
                proceed,
                ConfirmationChoice::Proceed,
            ))
            .finish();
        // The question is part of the list, as wide as the panel's rows, so it never
        // reaches past the panel.
        let panel = Container::new(
            Flex::column()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(10.0)
                .with_child(message)
                .with_child(buttons)
                .finish(),
        )
        .with_uniform_padding(12.0)
        .with_margin_top(4.0)
        .with_margin_bottom(4.0)
        .with_background(theme.surface_2())
        .with_border(Border::all(1.0).with_border_fill(theme.outline()))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.0)))
        .finish();
        SavePosition::new(panel, QUESTION_POSITION_ID).finish()
    }
}

impl Entity for SshProfileTree {
    type Event = ();
}

impl TypedActionView for SshProfileTree {
    type Action = SshProfileTreeAction;

    fn handle_action(&mut self, action: &SshProfileTreeAction, ctx: &mut ViewContext<Self>) {
        match action {
            SshProfileTreeAction::ClickRow(id) => {
                // A click beside a question leaves it, as Escape does.
                self.answer(ConfirmationChoice::Dismiss, ctx);
                ctx.focus_self();
                self.select(Some(id.clone()), ctx);
                if let TreeRowId::Group(group) = id {
                    self.toggle_group(group, ctx);
                }
            }
            SshProfileTreeAction::Launch(id) => self.launch(id, ctx),
            SshProfileTreeAction::LaunchInSplitPane(id) => self.launch_in_split_pane(id, ctx),
            SshProfileTreeAction::OpenSftp(id) => self.open_sftp(id, ctx),
            SshProfileTreeAction::LaunchSelected => self.launch_selected(ctx),
            SshProfileTreeAction::MoveSelection(delta) => self.move_selection(*delta, ctx),
            SshProfileTreeAction::Fold => match self.selected.clone() {
                Some(TreeRowId::Group(group))
                    if self.group_row(&group).is_some_and(|row| !row.collapsed)
                        && self.filter.trim().is_empty() =>
                {
                    self.set_collapsed(&group, true, ctx);
                }
                Some(id) => {
                    if let Some(parent) = parent_row(&self.rows, &id) {
                        self.select(Some(parent), ctx);
                    }
                }
                None => {}
            },
            SshProfileTreeAction::Unfold => {
                if let Some(TreeRowId::Group(group)) = self.selected.clone() {
                    self.set_collapsed(&group, false, ctx);
                }
            }
            SshProfileTreeAction::OpenMenu { target, position } => {
                let items = self.menu_items(target.as_ref(), SshProfiles::as_ref(ctx));
                self.answer(ConfirmationChoice::Dismiss, ctx);
                self.menu_position = Some(*position);
                self.menu_target = target.clone().filter(|id| self.row(id).is_some());
                self.menu.update(ctx, |menu, ctx| {
                    menu.set_items(items, ctx);
                    ctx.notify();
                });
                // The menu takes the keys: the arrows move through it, Escape closes it.
                ctx.focus(&self.menu);
                ctx.notify();
            }
            SshProfileTreeAction::EditProfile(id) => {
                // Only a stored profile is edited in place.
                let stored = SshProfiles::as_ref(ctx).document().profile(id).cloned();
                if let Some(profile) = stored {
                    self.edit(SshEditTarget::Profile(profile), ctx);
                }
            }
            SshProfileTreeAction::DuplicateProfile(id) => self.duplicate_profile(id, ctx),
            SshProfileTreeAction::EditMemory(id) => {
                let profiles = SshProfiles::as_ref(ctx);
                let path = profiles
                    .find(id)
                    .and_then(|profile| memory_file_to_edit(profile, profiles));
                if let Some(full_path) = path {
                    self.dispatch_to_workspace(
                        WorkspaceAction::OpenFileInNewTab {
                            full_path,
                            line_and_column: None,
                        },
                        ctx,
                    );
                }
            }
            SshProfileTreeAction::HideProfile(id) => {
                SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
                    profiles.update(ctx, |document| document.set_hidden(id, true));
                });
            }
            SshProfileTreeAction::AskDeleteProfile(id) => {
                let stored = SshProfiles::as_ref(ctx).document().profile(id).cloned();
                if let Some(profile) = stored {
                    self.ask(
                        Confirmation::DeleteProfile {
                            id: profile.id,
                            name: profile.name,
                        },
                        ctx,
                    );
                }
            }
            SshProfileTreeAction::ToggleGroup(id) => self.toggle_group(id, ctx),
            SshProfileTreeAction::OpenAllInGroup(id) => {
                let profiles = Self::profiles_to_open(id, SshProfiles::as_ref(ctx));
                // More than one tab is opened only after asking.
                if profiles.len() > 1 {
                    self.ask(
                        Confirmation::OpenAll {
                            group: id.clone(),
                            profiles,
                        },
                        ctx,
                    );
                } else {
                    self.open_profiles(profiles, ctx);
                }
            }
            SshProfileTreeAction::NewProfileInGroup(id) => self.new_profile(id, ctx),
            SshProfileTreeAction::EditGroup(id) => {
                let group = SshProfiles::as_ref(ctx).document().group(id).cloned();
                if let Some(group) = group {
                    self.edit(SshEditTarget::Group(group), ctx);
                }
            }
            SshProfileTreeAction::AskDeleteGroup(id) => {
                let group = SshProfiles::as_ref(ctx).document().group(id).cloned();
                if let Some(group) = group {
                    self.ask(
                        Confirmation::DeleteGroup {
                            id: group.id,
                            name: group.name,
                        },
                        ctx,
                    );
                }
            }
            SshProfileTreeAction::NewProfile => self.new_profile("", ctx),
            SshProfileTreeAction::NewGroup => {
                self.is_naming_new_group = true;
                ctx.focus(&self.new_group_editor);
                ctx.notify();
            }
            SshProfileTreeAction::OpenSelector => {
                self.dispatch_to_workspace(WorkspaceAction::OpenSshProfileSelector, ctx);
            }
            SshProfileTreeAction::ManageProfiles => {
                self.dispatch_to_workspace(WorkspaceAction::OpenSshProfilesSettings, ctx);
            }
            SshProfileTreeAction::MoveProfile { profile, group } => {
                self.move_profile(profile, group, ctx);
            }
            SshProfileTreeAction::Confirm(choice) => self.answer(*choice, ctx),
            SshProfileTreeAction::ToggleZmx(host) => self.toggle_zmx(host, ctx),
            SshProfileTreeAction::RefreshZmx(host) => self.refresh_zmx(host, ctx),
            SshProfileTreeAction::OpenZmx { host, session } => {
                self.answer(ConfirmationChoice::Dismiss, ctx);
                self.open_zmx(host, session, ctx);
            }
            SshProfileTreeAction::AskKillZmx { host, session } => self.ask(
                Confirmation::KillZmx {
                    host: host.clone(),
                    session: session.clone(),
                },
                ctx,
            ),
            SshProfileTreeAction::DetachZmx { host, session } => {
                let host = host.clone();
                ZmxSessions::handle(ctx)
                    .update(ctx, |sessions, ctx| sessions.detach_on(host, session, ctx));
            }
            SshProfileTreeAction::NewZmx(host) => {
                self.zmx_naming = Some(host.clone());
                self.zmx_name_tried = false;
                ctx.focus(&self.zmx_name_editor);
                ctx.notify();
            }
        }
    }
}

impl View for SshProfileTree {
    fn ui_name() -> &'static str {
        "SshProfileTree"
    }

    fn on_focus(&mut self, _focus_ctx: &FocusContext, _ctx: &mut ViewContext<Self>) {}

    fn keymap_context(&self, _: &AppContext) -> warpui::keymap::Context {
        let mut context = Self::default_keymap_context();
        if self.confirmation.is_some() {
            context.set.insert(ASKING_CONTEXT);
        }
        context
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();

        let toolbar = Container::new(self.render_toolbar(appearance))
            .with_uniform_padding(PANEL_PADDING)
            .finish();
        let filter = Container::new(Self::render_input(&self.filter_editor, false, appearance))
            .with_padding_left(PANEL_PADDING)
            .with_padding_right(PANEL_PADDING)
            .with_padding_bottom(PANEL_PADDING)
            .finish();

        // A right click below the last row opens the menu of the tree itself.
        let rows = Hoverable::new(self.background_state.clone(), {
            let rows = self.render_rows(appearance, app);
            move |_| rows
        })
        // A right click on a row is the row's alone.
        .with_defer_events_to_children()
        .on_right_click(|ctx, _, position| {
            let offset = match ctx.element_position_by_id(POSITION_ID) {
                Some(bounds) => position - bounds.origin(),
                None => position,
            };
            ctx.dispatch_typed_action(SshProfileTreeAction::OpenMenu {
                target: None,
                position: offset,
            });
        })
        .finish();
        let rows = Container::new(rows)
            .with_padding_left(PANEL_PADDING - ROW_PADDING_HORIZONTAL)
            .with_padding_right(PANEL_PADDING - ROW_PADDING_HORIZONTAL)
            .finish();
        let scrollable = ClippedScrollable::vertical_centered(
            self.scroll_state.clone(),
            rows,
            ScrollbarWidth::Custom(4.0),
            theme.nonactive_ui_detail().into(),
            theme.active_ui_detail().into(),
            ElementFill::None,
        )
        .with_overlayed_scrollbar()
        .finish();

        let mut column = Flex::column()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(toolbar)
            .with_child(filter);
        if self.is_naming_new_group {
            column.add_child(self.render_new_group_row(appearance));
        }
        column.add_child(Shrinkable::new(1.0, scrollable).finish());

        let mut stack = Stack::new();
        stack.add_child(SavePosition::new(column.finish(), POSITION_ID).finish());
        if let Some(position) = self.menu_position {
            stack.add_positioned_overlay_child(
                ChildView::new(&self.menu).finish(),
                OffsetPositioning::offset_from_parent(
                    position,
                    ParentOffsetBounds::WindowByPosition,
                    ParentAnchor::TopLeft,
                    ChildAnchor::TopLeft,
                ),
            );
        }
        stack.finish()
    }
}

#[cfg(test)]
#[path = "tree_view_tests.rs"]
mod tests;
