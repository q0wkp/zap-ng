// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::path::PathBuf;

use super::*;

/// The breadcrumb's segments keep their mouse states from one render to the next: a change
/// of path only adds or drops the states at the end.
#[test]
fn test_set_current_path_keeps_a_mouse_state_per_breadcrumb_segment() {
    warpui::App::test((), |mut app| async move {
        crate::test_util::settings::initialize_settings_for_tests(&mut app);
        app.add_singleton_model(|_| Appearance::mock());
        app.add_singleton_model(|_| {
            crate::settings_view::keybindings::KeybindingChangedNotifier::mock()
        });
        app.add_singleton_model(|_| crate::workspace::ToastStack);
        // The browser resolves its profile and routes ssh's questions through these.
        crate::sftp_manager::register_profile_models_for_test(&mut app);

        let (_, view) = app.add_window(warpui::platform::WindowStyle::NotStealFocus, |ctx| {
            SftpBrowserView::new(SftpTarget::without_host(), ctx)
        });
        view.update(&mut app, |view, _| {
            assert!(view.breadcrumb_segment_states.is_empty());

            view.set_current_path(PathBuf::from("/home/user"));
            assert_eq!(view.breadcrumb_segment_states.len(), 2);
            let home = view.breadcrumb_segment_states[0].clone();

            view.set_current_path(PathBuf::from("/home/user/docs"));
            assert_eq!(view.breadcrumb_segment_states.len(), 3);
            assert!(Arc::ptr_eq(&home, &view.breadcrumb_segment_states[0]));

            view.set_current_path(PathBuf::from("/"));
            assert!(view.breadcrumb_segment_states.is_empty());
        });
    });
}

// ============================================================
// normalize_remote_path 测试
// ============================================================

/// 测试反斜杠替换为正斜杠
#[test]
fn test_normalize_remote_path_backslash() {
    let path = PathBuf::from(r"home\user\docs");
    let result = normalize_remote_path(&path);
    assert_eq!(result, PathBuf::from("home/user/docs"));
}

/// 测试纯正斜杠路径不变
#[test]
fn test_normalize_remote_path_forward_slash() {
    let path = PathBuf::from("/home/user/docs");
    let result = normalize_remote_path(&path);
    assert_eq!(result, PathBuf::from("/home/user/docs"));
}

/// 测试根路径
#[test]
fn test_normalize_remote_path_root() {
    let path = PathBuf::from("/");
    let result = normalize_remote_path(&path);
    assert_eq!(result, PathBuf::from("/"));
}

/// 测试空路径
#[test]
fn test_normalize_remote_path_empty() {
    let path = PathBuf::from("");
    let result = normalize_remote_path(&path);
    assert_eq!(result, PathBuf::from(""));
}

/// 测试混合斜杠路径
#[test]
fn test_normalize_remote_path_mixed() {
    let path = PathBuf::from(r"home/user\docs/file.txt");
    let result = normalize_remote_path(&path);
    assert_eq!(result, PathBuf::from("home/user/docs/file.txt"));
}

// ============================================================
// build_rename_path 测试
// ============================================================

/// 测试重命名路径构建
#[test]
fn test_build_rename_path_basic() {
    let original = PathBuf::from("/home/user/old.txt");
    let result = build_rename_path(&original, "new.txt");
    assert_eq!(result, Some(PathBuf::from("/home/user/new.txt")));
}

/// 测试重命名路径无父目录
#[test]
fn test_build_rename_path_no_parent() {
    let original = PathBuf::from("old.txt");
    let result = build_rename_path(&original, "new.txt");
    assert_eq!(result, Some(PathBuf::from("new.txt")));
}

/// 测试重命名路径含反斜杠规范化
#[test]
fn test_build_rename_path_normalizes() {
    let original = PathBuf::from("/home/user/old.txt");
    let result = build_rename_path(&original, "new.txt").unwrap();
    assert!(!result.to_string_lossy().contains('\\'));
}

/// 测试重命名路径拒绝路径注入
#[test]
fn test_build_rename_path_rejects_traversal() {
    let original = PathBuf::from("/home/user/old.txt");
    assert_eq!(build_rename_path(&original, "../etc/passwd"), None);
    assert_eq!(build_rename_path(&original, "/etc/passwd"), None);
    assert_eq!(build_rename_path(&original, "sub/name"), None);
    assert_eq!(build_rename_path(&original, ""), None);
}

// ============================================================
// build_new_folder_path 测试
// ============================================================

/// 测试新建文件夹路径构建
#[test]
fn test_build_new_folder_path_basic() {
    let parent = PathBuf::from("/home/user");
    let result = build_new_folder_path(&parent, "new_dir");
    assert_eq!(result, Some(PathBuf::from("/home/user/new_dir")));
}

/// 测试新建文件夹路径含反斜杠规范化
#[test]
fn test_build_new_folder_path_normalizes() {
    let parent = PathBuf::from("/home/user");
    let result = build_new_folder_path(&parent, "test").unwrap();
    assert!(!result.to_string_lossy().contains('\\'));
}

/// 测试新建文件夹路径拒绝路径注入
#[test]
fn test_build_new_folder_path_rejects_traversal() {
    let parent = PathBuf::from("/home/user");
    assert_eq!(build_new_folder_path(&parent, "../etc"), None);
    assert_eq!(build_new_folder_path(&parent, "/etc"), None);
    assert_eq!(build_new_folder_path(&parent, "sub/name"), None);
    assert_eq!(build_new_folder_path(&parent, ""), None);
}

// ============================================================
// build_upload_remote_path 测试
// ============================================================

/// 测试上传远程路径构建
#[test]
fn test_build_upload_remote_path_basic() {
    let current = PathBuf::from("/home/user");
    let result = build_upload_remote_path(&current, "upload.txt");
    assert_eq!(result, Some(PathBuf::from("/home/user/upload.txt")));
}

/// 测试上传远程路径含反斜杠规范化
#[test]
fn test_build_upload_remote_path_normalizes() {
    let current = PathBuf::from("/home/user");
    let result = build_upload_remote_path(&current, "file.txt");
    assert!(result.is_some());
    assert!(!result.unwrap().to_string_lossy().contains('\\'));
}

/// 测试上传远程路径拒绝危险文件名
#[test]
fn test_build_upload_remote_path_rejects_dangerous() {
    let current = PathBuf::from("/home/user");
    // file_name() 从 "../etc/passwd" 中提取 "passwd"，路径安全
    assert_eq!(
        build_upload_remote_path(&current, "../etc/passwd"),
        Some(PathBuf::from("/home/user/passwd"))
    );
    assert_eq!(build_upload_remote_path(&current, ""), None);
    // file_name() 从 "/etc/passwd" 中提取 "passwd"，路径安全
    assert_eq!(
        build_upload_remote_path(&current, "/etc/passwd"),
        Some(PathBuf::from("/home/user/passwd"))
    );
}

// ============================================================
// SftpBrowserAction 枚举测试
// ============================================================

/// 测试 SftpBrowserAction::CancelTransfer 变体
#[test]
fn test_action_cancel_transfer() {
    let action = SftpBrowserAction::CancelTransfer(42);
    assert!(matches!(action, SftpBrowserAction::CancelTransfer(42)));
}

/// 测试 SftpBrowserAction::ConfirmMove 变体
#[test]
fn test_action_confirm_move() {
    let action = SftpBrowserAction::ConfirmMove;
    assert!(matches!(action, SftpBrowserAction::ConfirmMove));
}

/// 测试 SftpBrowserAction::SetSearchFilter 变体
#[test]
fn test_action_set_search_filter() {
    let action = SftpBrowserAction::SetSearchFilter("test".into());
    assert!(matches!(action, SftpBrowserAction::SetSearchFilter(_)));
}

/// 测试 SftpBrowserAction::ClearSearchFilter 变体
#[test]
fn test_action_clear_search_filter() {
    let action = SftpBrowserAction::ClearSearchFilter;
    assert!(matches!(action, SftpBrowserAction::ClearSearchFilter));
}

/// 测试 SftpBrowserAction::DownloadSaveAs 变体
#[test]
fn test_action_download_save_as() {
    let action = SftpBrowserAction::DownloadSaveAs {
        index: 3,
        local_path: "/tmp/file.txt".into(),
    };
    assert!(matches!(
        action,
        SftpBrowserAction::DownloadSaveAs { index: 3, .. }
    ));
}

/// A browser opened on a profile that cannot be connected to says why and starts nothing.
#[test]
fn test_a_profile_without_a_host_fails_with_the_reason() {
    warpui::App::test((), |mut app| async move {
        crate::test_util::settings::initialize_settings_for_tests(&mut app);
        app.add_singleton_model(|_| Appearance::mock());
        app.add_singleton_model(|_| {
            crate::settings_view::keybindings::KeybindingChangedNotifier::mock()
        });
        app.add_singleton_model(|_| crate::workspace::ToastStack);
        crate::sftp_manager::register_profile_models_for_test(&mut app);

        let (_, view) = app.add_window(warpui::platform::WindowStyle::NotStealFocus, |ctx| {
            SftpBrowserView::new(SftpTarget::without_host(), ctx)
        });
        view.read(&app, |view, _| {
            assert!(
                matches!(&view.connection, ConnectionState::Failed(reason) if reason == "No host")
            );
            assert!(view._session.is_none());
            assert!(!view.is_loading);
        });
    });
}

/// The ssh a browser starts asks for the SFTP subsystem of the profile's host as the user
/// named, and puts its questions to ZapNG's dialogs.
#[test]
fn test_the_launch_names_the_profiles_host_user_and_askpass() {
    warpui::App::test((), |mut app| async move {
        crate::test_util::settings::initialize_settings_for_tests(&mut app);
        app.add_singleton_model(|_| Appearance::mock());
        app.add_singleton_model(|_| {
            crate::settings_view::keybindings::KeybindingChangedNotifier::mock()
        });
        app.add_singleton_model(|_| crate::workspace::ToastStack);
        crate::sftp_manager::register_profile_models_for_test(&mut app);

        let (_, view) = app.add_window(warpui::platform::WindowStyle::NotStealFocus, |ctx| {
            SftpBrowserView::new(SftpTarget::without_host(), ctx)
        });
        let mut profile = Profile {
            id: "p1".into(),
            name: "web".into(),
            ..Default::default()
        };
        profile.settings.host = Some("web.lan".into());
        profile.settings.user = Some("deploy".into());
        profile.settings.port = Some(2222);

        let named = SftpTarget {
            profile: profile.clone(),
            user: None,
        };
        let launch = view
            .update(&mut app, |_, ctx| SftpBrowserView::sftp_launch(&named, ctx))
            .expect("a launch");
        let tail = &launch.args[launch.args.len() - 8..];
        assert_eq!(
            tail,
            ["-p", "2222", "-l", "deploy", "-s", "--", "web.lan", "sftp"]
        );
        // The connection is the one the profile's terminal sessions share.
        assert!(launch.args.iter().any(|arg| arg == "ControlMaster=auto"));
        // ssh asks through ZapNG, or, where that cannot be set up, not at all.
        let asks_zap_ng = launch
            .env
            .iter()
            .any(|(name, value)| name == "SSH_ASKPASS_REQUIRE" && value == "force");
        let asks_nobody = launch.args[..2] == ["-o", "BatchMode=yes"];
        assert!(asks_zap_ng != asks_nobody);

        // A user the dialog was given stands in for the profile's.
        let asked = SftpTarget {
            profile,
            user: Some("root".into()),
        };
        let launch = view
            .update(&mut app, |_, ctx| SftpBrowserView::sftp_launch(&asked, ctx))
            .expect("a launch");
        assert!(launch.args.windows(2).any(|pair| pair == ["-l", "root"]));
    });
}
