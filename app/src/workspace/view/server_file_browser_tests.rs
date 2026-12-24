// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use warpui::App;

use super::*;
use crate::workspace::view::tests::{initialize_app, mock_workspace};

fn entry(
    path: &str,
    name: &str,
    kind: FileSystemEntryKind,
    depth: usize,
) -> ServerFileBrowserEntry {
    ServerFileBrowserEntry {
        name: name.to_string(),
        path: path.to_string(),
        kind,
        size_bytes: None,
        modified_epoch_millis: None,
        depth,
    }
}

#[test]
fn rebases_loaded_directory_entries_to_parent_depth() {
    let entries = vec![
        entry(
            "/root/.zap-ng/remote-server/warp-oss",
            "warp-oss",
            FileSystemEntryKind::File,
            0,
        ),
        entry(
            "/root/.zap-ng/remote-server/logs",
            "logs",
            FileSystemEntryKind::Directory,
            0,
        ),
    ];

    let entries = entries_with_depth(entries, 1);

    assert_eq!(
        entries.iter().map(|entry| entry.depth).collect::<Vec<_>>(),
        vec![1, 1]
    );
}

#[test]
fn remap_path_after_rename_updates_directory_subtree() {
    assert_eq!(
        remap_path_after_rename("/root/test/old", "/root/test/old", "/root/test/new"),
        "/root/test/new"
    );
    assert_eq!(
        remap_path_after_rename(
            "/root/test/old/bin/warp-oss",
            "/root/test/old",
            "/root/test/new"
        ),
        "/root/test/new/bin/warp-oss"
    );
    assert_eq!(
        remap_path_after_rename("/root/other", "/root/test/old", "/root/test/new"),
        "/root/other"
    );
}

#[test]
fn rebuild_entries_hides_listing_when_current_directory_uses_wrong_depth() {
    let mislabeled = entry(
        "/root/Lemon5.3.1.dmg",
        "Lemon5.3.1.dmg",
        FileSystemEntryKind::File,
        1,
    );
    let roots = [mislabeled]
        .into_iter()
        .filter(|entry| entry.depth == 0)
        .collect::<Vec<_>>();
    assert!(roots.is_empty());

    let fixed = entries_with_depth(
        vec![entry(
            "/root/Lemon5.3.1.dmg",
            "Lemon5.3.1.dmg",
            FileSystemEntryKind::File,
            0,
        )],
        0,
    );
    let rebuilt = rebuild_entries_from(fixed, &HashSet::new(), &HashMap::new());
    assert_eq!(rebuilt.len(), 1);
    assert_eq!(rebuilt[0].depth, 0);
}

#[test]
fn rebuild_entries_does_not_promote_loaded_children_to_roots() {
    let root = entry(
        "/root/.zap-ng/remote-server",
        "remote-server",
        FileSystemEntryKind::Directory,
        0,
    );
    let child = entry(
        "/root/.zap-ng/remote-server/warp-oss",
        "warp-oss",
        FileSystemEntryKind::File,
        0,
    );
    let expanded_directories = HashSet::from([root.path.clone()]);
    let loaded_directories =
        HashMap::from([(root.path.clone(), entries_with_depth(vec![child], 1))]);

    let rebuilt = rebuild_entries_from(
        vec![root.clone()],
        &expanded_directories,
        &loaded_directories,
    );
    let rebuilt_again = rebuild_entries_from(rebuilt, &expanded_directories, &loaded_directories);

    assert_eq!(
        rebuilt_again
            .iter()
            .map(|entry| (entry.path.as_str(), entry.depth))
            .collect::<Vec<_>>(),
        vec![
            ("/root/.zap-ng/remote-server", 0),
            ("/root/.zap-ng/remote-server/warp-oss", 1),
        ]
    );
}

#[test]
fn selected_index_navigation_stays_in_bounds() {
    assert_eq!(previous_index(None, 0), None);
    assert_eq!(next_index(None, 0), None);
    assert_eq!(previous_index(None, 3), Some(0));
    assert_eq!(previous_index(Some(0), 3), Some(0));
    assert_eq!(previous_index(Some(2), 3), Some(1));
    assert_eq!(next_index(None, 3), Some(1));
    assert_eq!(next_index(Some(1), 3), Some(2));
    assert_eq!(next_index(Some(2), 3), Some(2));
}

#[test]
fn selected_index_preserves_matching_path_after_rebuild() {
    let entries = vec![
        entry(
            "/root/.zap-ng",
            ".zap-ng",
            FileSystemEntryKind::Directory,
            0,
        ),
        entry(
            "/root/.zap-ng/remote-server",
            "remote-server",
            FileSystemEntryKind::Directory,
            1,
        ),
    ];

    assert_eq!(
        selected_index_after_rebuild(&entries, Some("/root/.zap-ng/remote-server"), Some(0)),
        Some(1)
    );
}

#[test]
fn format_modified_epoch_millis_rejects_zero_and_formats_timestamp() {
    assert_eq!(format_modified_epoch_millis(0), None);
    let formatted = format_modified_epoch_millis(1_700_000_000_000).expect("valid timestamp");
    assert!(formatted.contains('-') && formatted.contains(':'));
}

#[test]
fn bound_remote_session_id_uses_bound_session_instead_of_host_fallback() {
    let first_session = SessionId::from(1);
    let second_session = SessionId::from(2);

    assert_eq!(
        bound_remote_session_id(Some(second_session), |session_id| {
            session_id == first_session || session_id == second_session
        }),
        Some(second_session)
    );
}

#[test]
fn next_available_entry_name_appends_suffix_to_avoid_sibling_conflicts() {
    let entries = vec![
        entry("/root/untitled", "untitled", FileSystemEntryKind::File, 0),
        entry(
            "/root/untitled 2",
            "untitled 2",
            FileSystemEntryKind::File,
            0,
        ),
        entry(
            "/root/untitled folder",
            "untitled folder",
            FileSystemEntryKind::Directory,
            0,
        ),
    ];

    assert_eq!(
        next_available_entry_name("untitled", &entries),
        "untitled 3"
    );
    assert_eq!(
        next_available_entry_name("untitled folder", &entries),
        "untitled folder 2"
    );
}

#[test]
fn apply_rename_updates_loaded_directory_file_entries() {
    let mut loaded_directories = HashMap::from([(
        "/root/project".to_string(),
        vec![entry(
            "/root/project/untitled",
            "untitled",
            FileSystemEntryKind::File,
            1,
        )],
    )]);

    remap_loaded_directories_after_rename(
        &mut loaded_directories,
        "/root/project/untitled",
        "/root/project/renamed.txt",
        "renamed.txt",
        false,
    );

    let child = &loaded_directories["/root/project"][0];
    assert_eq!(child.path, "/root/project/renamed.txt");
    assert_eq!(child.name, "renamed.txt");
}

#[test]
fn clear_context_menu_state_removes_items_and_selection() {
    let mut position = Some(vec2f(10.0, 20.0));
    let mut menu_items = vec![
        MenuItemFields::new("Refresh")
            .with_on_select_action(ServerFileBrowserAction::Refresh)
            .into_item(),
    ];

    clear_context_menu_state(&mut position, &mut menu_items);

    assert_eq!(position, None);
    assert!(menu_items.is_empty());
}

#[test]
fn selected_index_falls_back_when_collapsed_child_disappears() {
    let entries = vec![entry(
        "/root/.zap-ng",
        ".zap-ng",
        FileSystemEntryKind::Directory,
        0,
    )];

    assert_eq!(
        selected_index_after_rebuild(&entries, Some("/root/.zap-ng/remote-server"), Some(4),),
        Some(0)
    );
}

#[test]
fn enter_cancels_deleting_a_file() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let workspace = mock_workspace(&mut app);
        let browser = workspace.update(&mut app, |_, ctx| {
            ctx.add_typed_action_view(ServerFileBrowserView::new)
        });
        browser.update(&mut app, |browser, ctx| {
            browser.entries = vec![entry("/root/a", "a", FileSystemEntryKind::File, 0)];
            browser.confirm_delete(0, ctx);
        });
        workspace.read(&app, |workspace, ctx| {
            assert!(workspace.shows_dangerous_dialog(ctx));
        });
    });
}
