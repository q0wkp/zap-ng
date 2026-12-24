// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What the rows of a third-party agent's file edits show, and what takes the edits of ZapNG's
//! own agent, for the tests that tell the two apart.

use settings::Setting as _;
use warpui::{App, SingletonEntity, ViewHandle, WindowId};

use crate::ai::blocklist::BlocklistAIHistoryModel;
use crate::ai::blocklist::inline_action::code_diff_view::CodeDiffView;
use crate::ai::blocklist::inline_action::external_edit_view::ExternalEditView;
use crate::code::view::CodeView;
use crate::integration_testing::view_getters::single_terminal_view_for_tab;
use crate::util::file::external_editor::EditorSettings;
use crate::util::file::external_editor::settings::EditorChoice;

/// The row of one file, as the user sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownEdit {
    /// The words that say what became of the edit.
    pub status: String,
    pub file: String,
    /// Whether the changes are shown below the row.
    pub is_expanded: bool,
}

fn edit_views(app: &App, window_id: WindowId) -> Vec<ViewHandle<ExternalEditView>> {
    let mut views = app
        .views_of_type::<ExternalEditView>(window_id)
        .unwrap_or_default();
    views.sort_by_key(|view| view.id());
    views
}

/// Every file a third-party agent changed in this window, in the order it did.
pub fn shown_edits(app: &App, window_id: WindowId) -> Vec<ShownEdit> {
    edit_views(app, window_id)
        .iter()
        .flat_map(|view| view.read(app, |view, ctx| view.shown_rows(ctx)))
        .map(|(status, file, is_expanded)| ShownEdit {
            status,
            file,
            is_expanded,
        })
        .collect()
}

fn position_id(
    app: &App,
    window_id: WindowId,
    file: &str,
    id: impl Fn(&ExternalEditView, usize) -> String,
) -> String {
    edit_views(app, window_id)
        .iter()
        .find_map(|view| {
            view.read(app, |view, ctx| {
                let index = view
                    .shown_rows(ctx)
                    .iter()
                    .position(|(_, name, _)| name == file)?;
                Some(id(view, index))
            })
        })
        .unwrap_or_else(|| panic!("no row shows {file}"))
}

/// The saved position of the name in the row of `file`.
pub fn name_position_id(app: &App, window_id: WindowId, file: &str) -> String {
    position_id(app, window_id, file, ExternalEditView::name_position_id)
}

/// The saved position of the row of `file`.
pub fn row_position_id(app: &App, window_id: WindowId, file: &str) -> String {
    position_id(app, window_id, file, ExternalEditView::header_position_id)
}

/// How many rows of the kind that waits for the user, with the buttons to accept, refine and
/// edit, the window holds.
pub fn own_edit_count(app: &App, window_id: WindowId) -> usize {
    app.views_of_type::<CodeDiffView>(window_id)
        .map_or(0, |views| views.len())
}

/// Has files opened in ZapNG's own editor rather than in the program the system chooses.
pub fn open_files_in_own_editor(app: &mut App) {
    app.update(|ctx| {
        EditorSettings::handle(ctx).update(ctx, |settings, ctx| {
            settings
                .open_file_editor
                .set_value(EditorChoice::Warp, ctx)
                .expect("the editor to open files in is set");
        });
    });
}

/// The names of the files open in the window's editors.
pub fn open_files(app: &App, window_id: WindowId) -> Vec<String> {
    app.views_of_type::<CodeView>(window_id)
        .unwrap_or_default()
        .iter()
        .filter_map(|view| view.read(app, |view, ctx| view.local_path(ctx)))
        .filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
        .collect()
}

/// Opens the active conversation of the first tab once more from what is saved of it.
pub fn reopen_conversation(app: &mut App, window_id: WindowId) {
    let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
    let tasks = app.read(|ctx| {
        let history = BlocklistAIHistoryModel::as_ref(ctx);
        let id = history
            .active_conversation_id(terminal_view.id())
            .expect("a conversation is active");
        history
            .conversation(&id)
            .expect("the active conversation exists")
            .all_tasks()
            .filter_map(|task| task.source().cloned())
            .collect()
    });
    terminal_view.update(app, |view, ctx| {
        view.load_conversation_from_tasks(
            warp_multi_agent_api::ConversationData {
                tasks,
                ..Default::default()
            },
            ctx,
        );
    });
}
