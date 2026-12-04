// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: declared the new SSH connection module; renamed the Warp and Zap names to ZapNG.

//! SSH 管理器 UI(左侧 Tool Panel)。当前为骨架,内容待 Commit 2b 实现:
//! 树状文件夹/服务器列表 + 右侧详情表单。
//!
//! 数据层在独立 crate `zap_ng_ssh_manager`(`crates/zap_ng_ssh_manager/`)。

pub mod candidates;
pub mod connection;
pub mod notifier;
pub mod onekey;
pub mod panel;
pub mod password_prompt;
pub mod secret_injector;
pub mod server_view;
pub mod shell_prompt;
pub mod startup_command_injector;
pub mod su_password_injector;

// `CandidatesViewModel` 暂时只被 `panel.rs` 引用;`CandidateRow` 仅是 panel
// 内部布局用的中间表示,不需要导出。需要被外部消费时再加 re-export。
#[allow(unused_imports)]
pub use candidates::CandidatesViewModel;
pub use notifier::{SshTreeChangedEvent, SshTreeChangedNotifier};
// Re-exports for downstream UI consumers (Commit 2b).
#[allow(unused_imports)]
pub use panel::{SshManagerPanel, SshManagerPanelAction, SshManagerPanelEvent};
