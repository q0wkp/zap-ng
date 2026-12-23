// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: kept the cancel button's mouse state in each transfer task so its hover state survives re-rendering; renamed the Warp and Zap names to ZapNG; kept what a failed operation or transfer shows and what its copy button copies.

//! SFTP 管理器 UI 层类型定义
//!
//! author: logic
//! date: 2026-05-26

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use warpui::elements::MouseStateHandle;

/// 文件条目类型（UI 层）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileEntryType {
    File,
    Directory,
    Symlink,
    Other,
}

/// 文件条目（UI 展示用）
#[derive(Debug, Clone)]
pub struct FileEntry {
    /// 文件名
    pub name: String,
    /// 完整路径
    pub path: PathBuf,
    /// 文件类型
    pub file_type: FileEntryType,
    /// 文件大小（字节）
    pub size: u64,
    /// 修改时间
    pub modified: Option<String>,
    /// 权限字符串
    pub permissions: Option<String>,
}

/// 传输方向
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    Upload,
    Download,
}

/// 传输状态
#[derive(Debug, Clone)]
pub enum TransferState {
    Pending,
    InProgress,
    Completed,
    Failed(String),
    Cancelled,
}

/// 传输任务
#[derive(Debug, Clone)]
pub struct TransferTask {
    /// 任务 ID
    pub id: usize,
    /// 源路径
    pub source_path: PathBuf,
    /// 目标路径
    pub target_path: PathBuf,
    /// 传输方向
    pub direction: TransferDirection,
    /// 总大小（字节）
    pub total_size: u64,
    /// 已传输大小（字节）
    pub transferred: u64,
    /// 传输状态
    pub state: TransferState,
    /// 取消标志
    pub cancel_flag: Arc<AtomicBool>,
    /// Mouse state of the task's cancel button in the transfer panel. It is kept with the task
    /// because a state made anew on every render reports a hover change each frame while the
    /// pointer is over the button, which re-renders without end.
    pub cancel_btn_state: MouseStateHandle,
    /// What the copy button of a failed task copies: the whole error and the two paths. The
    /// reason the row shows is in [`TransferState::Failed`].
    pub failure_detail: Option<String>,
    /// Mouse state of that copy button, kept with the task as the cancel button's is.
    pub copy_btn_state: MouseStateHandle,
}

impl TransferTask {
    /// 创建新的传输任务
    pub fn new(
        id: usize,
        source_path: PathBuf,
        target_path: PathBuf,
        direction: TransferDirection,
        total_size: u64,
    ) -> Self {
        Self {
            id,
            source_path,
            target_path,
            direction,
            total_size,
            transferred: 0,
            state: TransferState::Pending,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            cancel_btn_state: MouseStateHandle::default(),
            failure_detail: None,
            copy_btn_state: MouseStateHandle::default(),
        }
    }

    /// 计算进度百分比 (0-100)，超过 100 时限制为 100
    pub fn progress_percent(&self) -> u8 {
        if self.total_size == 0 {
            return 0;
        }
        let calculated = ((self.transferred as f64 / self.total_size as f64) * 100.0) as u8;
        calculated.min(100)
    }

    /// 取消传输
    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
    }

    /// 检查是否已取消
    pub fn is_cancelled(&self) -> bool {
        self.cancel_flag.load(Ordering::SeqCst)
    }
}

/// 对话框类型
#[derive(Debug, Clone)]
pub enum Dialog {
    DeleteConfirm {
        paths: Vec<PathBuf>,
        /// 每个路径是否为目录，与 paths 一一对应
        is_dirs: Vec<bool>,
    },
    Rename {
        path: PathBuf,
        original_name: String,
    },
    CreateFolder {
        parent_path: PathBuf,
    },
    Move {
        source: PathBuf,
        target_dir: PathBuf,
    },
    OverwriteConfirm {
        source: PathBuf,
        target: PathBuf,
        file_size: u64,
        direction: TransferDirection,
    },
    FileDetails {
        entry: FileEntry,
    },
    /// 关闭传输面板确认（有活跃传输时）
    CloseTransferPanelConfirm,
}

/// 连接状态
#[derive(Debug)]
pub enum ConnectionState {
    Connecting,
    Connected,
    Disconnected,
    Failed(String),
}

/// An operation on the panel's directory that failed (listing it, deleting, renaming, moving,
/// creating a folder), as the panel shows it until the next operation or until it is dismissed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The line the panel shows: the operation and the reason, in the server's words.
    pub summary: String,
    /// What the copy button copies: the whole error and the paths the operation was given.
    pub detail: String,
    /// Whether the directory could not be listed, so that the panel has no entries to show
    /// and shows the failure in their place.
    pub listing: bool,
}

/// The failure a copy button copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureSource {
    /// The connection that could not be made.
    Connection,
    /// The panel's last failed operation.
    Operation,
    /// The failed transfer with this id.
    Transfer(usize),
}

/// The text a failure's copy button copies: the whole message, then a line for each path
/// the operation was given.
pub fn failure_detail(message: &str, paths: &[String]) -> String {
    let mut detail = message.trim_end().to_string();
    for path in paths {
        detail.push('\n');
        detail.push_str(path);
    }
    detail
}

/// The line of a failure's detail that names where something was to go from and to.
pub fn from_to(from: &std::path::Path, to: &std::path::Path) -> String {
    format!("{} -> {}", from.display(), to.display())
}

/// 格式化文件大小为人类可读字符串
pub fn format_size(size: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;
    if size >= GB {
        format!("{:.1} GB", size as f64 / GB as f64)
    } else if size >= MB {
        format!("{:.1} MB", size as f64 / MB as f64)
    } else if size >= KB {
        format!("{:.1} KB", size as f64 / KB as f64)
    } else {
        format!("{size} B")
    }
}

#[cfg(test)]
#[path = "types_tests.rs"]
mod tests;
