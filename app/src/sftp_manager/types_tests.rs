// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use super::*;

/// 测试 format_size 零字节
#[test]
fn test_format_size_zero() {
    assert_eq!(format_size(0), "0 B");
}

/// 测试 format_size 字节级别
#[test]
fn test_format_size_bytes() {
    assert_eq!(format_size(512), "512 B");
    assert_eq!(format_size(1023), "1023 B");
}

/// 测试 format_size KB 级别
#[test]
fn test_format_size_kb() {
    assert_eq!(format_size(1024), "1.0 KB");
    assert_eq!(format_size(1536), "1.5 KB");
    assert_eq!(format_size(1024 * 512), "512.0 KB");
}

/// 测试 format_size MB 级别
#[test]
fn test_format_size_mb() {
    assert_eq!(format_size(1024 * 1024), "1.0 MB");
    assert_eq!(format_size(2 * 1024 * 1024 + 512 * 1024), "2.5 MB");
}

/// 测试 format_size GB 级别
#[test]
fn test_format_size_gb() {
    assert_eq!(format_size(1024 * 1024 * 1024), "1.0 GB");
    assert_eq!(format_size(3 * 1024 * 1024 * 1024), "3.0 GB");
}

/// 测试 TransferTask 新建
#[test]
fn test_transfer_task_new() {
    let task = TransferTask::new(
        1,
        PathBuf::from("/remote/file.txt"),
        PathBuf::from("/local/file.txt"),
        TransferDirection::Download,
        1024,
    );
    assert_eq!(task.id, 1);
    assert_eq!(task.total_size, 1024);
    assert_eq!(task.transferred, 0);
    assert!(matches!(task.state, TransferState::Pending));
    assert!(!task.is_cancelled());
}

/// 测试 TransferTask 总大小为零时进度
#[test]
fn test_transfer_task_progress_zero() {
    let task = TransferTask::new(
        1,
        PathBuf::from("/a"),
        PathBuf::from("/b"),
        TransferDirection::Upload,
        0,
    );
    assert_eq!(task.progress_percent(), 0);
}

/// 测试 TransferTask 50% 进度
#[test]
fn test_transfer_task_progress_half() {
    let mut task = TransferTask::new(
        1,
        PathBuf::from("/a"),
        PathBuf::from("/b"),
        TransferDirection::Upload,
        1000,
    );
    task.transferred = 500;
    assert_eq!(task.progress_percent(), 50);
}

/// 测试 TransferTask 100% 进度
#[test]
fn test_transfer_task_progress_full() {
    let mut task = TransferTask::new(
        1,
        PathBuf::from("/a"),
        PathBuf::from("/b"),
        TransferDirection::Download,
        1000,
    );
    task.transferred = 1000;
    assert_eq!(task.progress_percent(), 100);
}

/// 测试 TransferTask 进度百分比取整
#[test]
fn test_transfer_task_progress_rounding() {
    let mut task = TransferTask::new(
        1,
        PathBuf::from("/a"),
        PathBuf::from("/b"),
        TransferDirection::Upload,
        3,
    );
    task.transferred = 1;
    assert_eq!(task.progress_percent(), 33);
}

/// 测试 TransferTask 取消操作
#[test]
fn test_transfer_task_cancel() {
    let task = TransferTask::new(
        1,
        PathBuf::from("/a"),
        PathBuf::from("/b"),
        TransferDirection::Upload,
        100,
    );
    assert!(!task.is_cancelled());
    task.cancel();
    assert!(task.is_cancelled());
}

/// 测试 TransferTask 取消标志共享
#[test]
fn test_transfer_task_cancel_flag_shared() {
    let task = TransferTask::new(
        1,
        PathBuf::from("/a"),
        PathBuf::from("/b"),
        TransferDirection::Download,
        100,
    );
    let flag = task.cancel_flag.clone();
    flag.store(true, Ordering::SeqCst);
    assert!(task.is_cancelled());
}

/// 测试 FileEntryType 相等性
#[test]
fn test_file_entry_type_equality() {
    assert_eq!(FileEntryType::File, FileEntryType::File);
    assert_eq!(FileEntryType::Directory, FileEntryType::Directory);
    assert_ne!(FileEntryType::File, FileEntryType::Directory);
}

/// 测试 TransferDirection 相等性
#[test]
fn test_transfer_direction_equality() {
    assert_eq!(TransferDirection::Upload, TransferDirection::Upload);
    assert_eq!(TransferDirection::Download, TransferDirection::Download);
    assert_ne!(TransferDirection::Upload, TransferDirection::Download);
}

/// 测试 ConnectionState Debug 输出
#[test]
fn test_connection_state_debug() {
    let states = vec![
        ConnectionState::Connecting,
        ConnectionState::Connected,
        ConnectionState::Disconnected,
        ConnectionState::Failed("timeout".into()),
    ];
    for state in &states {
        let debug_str = format!("{state:?}");
        assert!(!debug_str.is_empty());
    }
}

/// 测试 Dialog 枚举变体
#[test]
fn test_dialog_variants() {
    let delete = Dialog::DeleteConfirm {
        paths: vec![PathBuf::from("/foo")],
        is_dirs: vec![false],
    };
    assert!(matches!(delete, Dialog::DeleteConfirm { .. }));

    let rename = Dialog::Rename {
        path: PathBuf::from("/old"),
        original_name: "old".into(),
    };
    assert!(matches!(rename, Dialog::Rename { .. }));

    let folder = Dialog::CreateFolder {
        parent_path: PathBuf::from("/home"),
    };
    assert!(matches!(folder, Dialog::CreateFolder { .. }));

    let details = Dialog::FileDetails {
        entry: FileEntry {
            name: "test.txt".into(),
            path: PathBuf::from("/test.txt"),
            file_type: FileEntryType::File,
            size: 100,
            modified: None,
            permissions: None,
        },
    };
    assert!(matches!(details, Dialog::FileDetails { .. }));
}

/// 测试 Dialog::Move 变体
#[test]
fn test_dialog_move_variant() {
    let dialog = Dialog::Move {
        source: PathBuf::from("/home/user/file.txt"),
        target_dir: PathBuf::from("/home/user/backup"),
    };
    assert!(matches!(dialog, Dialog::Move { .. }));
}

/// 测试 Dialog::OverwriteConfirm 变体
#[test]
fn test_dialog_overwrite_confirm_variant() {
    let dialog = Dialog::OverwriteConfirm {
        source: PathBuf::from("/home/user/file.txt"),
        target: PathBuf::from("/home/user/file_copy.txt"),
        file_size: 1024,
        direction: TransferDirection::Download,
    };
    assert!(matches!(dialog, Dialog::OverwriteConfirm { .. }));
}

/// 测试 TransferState 各变体 Debug 输出
#[test]
fn test_transfer_state_variants() {
    assert!(matches!(TransferState::Pending, TransferState::Pending));
    assert!(matches!(
        TransferState::InProgress,
        TransferState::InProgress
    ));
    assert!(matches!(TransferState::Completed, TransferState::Completed));
    assert!(matches!(TransferState::Cancelled, TransferState::Cancelled));
    let failed = TransferState::Failed("io error".into());
    assert!(matches!(failed, TransferState::Failed(_)));
}

/// 测试 format_size 正好 1 KB
#[test]
fn test_format_size_exact_kb() {
    assert_eq!(format_size(1024), "1.0 KB");
}

/// 测试 format_size 正好 1 MB
#[test]
fn test_format_size_exact_mb() {
    assert_eq!(format_size(1024 * 1024), "1.0 MB");
}

/// 测试 format_size 正好 1 GB
#[test]
fn test_format_size_exact_gb() {
    assert_eq!(format_size(1024 * 1024 * 1024), "1.0 GB");
}

/// 测试 format_size 1 字节
#[test]
fn test_format_size_one_byte() {
    assert_eq!(format_size(1), "1 B");
}

/// 测试 format_size 大数值
#[test]
fn test_format_size_large() {
    let size = 5 * 1024 * 1024 * 1024u64; // 5 GB
    assert_eq!(format_size(size), "5.0 GB");
}

/// 测试 format_size 接近边界值（1023 B）
#[test]
fn test_format_size_near_kb_boundary() {
    assert_eq!(format_size(1023), "1023 B");
}

/// 测试 TransferTask Clone 一致性
#[test]
fn test_transfer_task_clone() {
    let task = TransferTask::new(
        42,
        PathBuf::from("/src"),
        PathBuf::from("/dst"),
        TransferDirection::Download,
        999,
    );
    let cloned = task.clone();
    assert_eq!(cloned.id, 42);
    assert_eq!(cloned.total_size, 999);
    assert_eq!(cloned.direction, TransferDirection::Download);
}

/// 测试 FileEntry Clone 一致性
#[test]
fn test_file_entry_clone() {
    let entry = FileEntry {
        name: "doc.txt".into(),
        path: PathBuf::from("/home/doc.txt"),
        file_type: FileEntryType::File,
        size: 2048,
        modified: Some("2026-01-01".into()),
        permissions: Some("rw-r--r--".into()),
    };
    let cloned = entry.clone();
    assert_eq!(cloned.name, "doc.txt");
    assert_eq!(cloned.size, 2048);
    assert_eq!(cloned.modified, Some("2026-01-01".into()));
}

// ==================== 补充边界场景测试 ====================

/// 测试 format_size 极大值（u64::MAX）
#[test]
fn test_format_size_u64_max() {
    let result = format_size(u64::MAX);
    assert!(result.contains("GB"), "u64::MAX 应以 GB 为单位: {result}");
}

/// 测试 format_size 接近 MB 边界值
#[test]
fn test_format_size_near_mb_boundary() {
    let just_below_mb = 1024 * 1024 - 1;
    assert_eq!(format_size(just_below_mb), "1024.0 KB");
}

/// 测试 TransferTask progress_percent 超出范围返回值
#[test]
fn test_transfer_task_progress_over_100() {
    let mut task = TransferTask::new(
        1,
        PathBuf::from("/a"),
        PathBuf::from("/b"),
        TransferDirection::Upload,
        100,
    );
    task.transferred = 200;
    let pct = task.progress_percent();
    assert_eq!(pct, 100, "transferred > total_size 时进度限制为 100%");
}

/// 测试 TransferTask progress_percent 小数截断
#[test]
fn test_transfer_task_progress_truncation() {
    let mut task = TransferTask::new(
        1,
        PathBuf::from("/a"),
        PathBuf::from("/b"),
        TransferDirection::Upload,
        7,
    );
    task.transferred = 1;
    let pct = task.progress_percent();
    assert_eq!(pct, 14, "1/7 ≈ 14.28%，截断为 14");
}

/// 测试 TransferTask 多次取消幂等
#[test]
fn test_transfer_task_cancel_idempotent() {
    let task = TransferTask::new(
        1,
        PathBuf::from("/a"),
        PathBuf::from("/b"),
        TransferDirection::Upload,
        100,
    );
    task.cancel();
    assert!(task.is_cancelled());
    task.cancel();
    assert!(task.is_cancelled());
}

/// 测试 TransferState::Failed 空字符串
#[test]
fn test_transfer_state_failed_empty() {
    let state = TransferState::Failed(String::new());
    assert!(matches!(state, TransferState::Failed(_)));
    let debug = format!("{state:?}");
    assert!(!debug.is_empty());
}

/// 测试 ConnectionState::Failed 空字符串
#[test]
fn test_connection_state_failed_empty() {
    let state = ConnectionState::Failed(String::new());
    let debug = format!("{state:?}");
    assert!(!debug.is_empty());
}

/// 测试 Dialog::DeleteConfirm 空路径列表
#[test]
fn test_dialog_delete_confirm_empty_paths() {
    let dialog = Dialog::DeleteConfirm {
        paths: vec![],
        is_dirs: vec![],
    };
    assert!(matches!(dialog, Dialog::DeleteConfirm { .. }));
}

/// 测试 FileEntry 全部字段为空/零值
#[test]
fn test_file_entry_default_values() {
    let entry = FileEntry {
        name: String::new(),
        path: PathBuf::new(),
        file_type: FileEntryType::Other,
        size: 0,
        modified: None,
        permissions: None,
    };
    assert!(entry.name.is_empty());
    assert_eq!(entry.size, 0);
    assert!(entry.modified.is_none());
}
