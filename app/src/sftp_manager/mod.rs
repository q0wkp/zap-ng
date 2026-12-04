//! SFTP 文件浏览器模块
//!
//! 提供 SFTP 连接管理、远程文件浏览、上传下载等功能。
//! author: logic
//! date: 2026-05-26

pub mod breadcrumb;
pub mod browser;
pub mod context_menu;
pub mod dialogs;
pub mod drop_target;
pub mod file_list;
pub mod sftp_backend;
pub mod sftp_ops;
pub mod transfer_panel;
pub mod types;

#[cfg(test)]
#[path = "browser_tests.rs"]
mod browser_tests;

#[cfg(test)]
#[path = "browser_integration_tests.rs"]
mod browser_integration_tests;

#[allow(unused_imports)]
pub use browser::{SftpBrowserAction, SftpBrowserView, SftpTarget};

/// Registers the models a browser reads when it is built: the SSH profiles, empty and on
/// files of their own, and the model ssh's questions go to.
#[cfg(test)]
pub(crate) fn register_profile_models_for_test(app: &mut warpui::App) {
    app.add_singleton_model(|_| crate::ssh_profiles::SshProfiles::mock());
    app.add_singleton_model(crate::ssh_profiles::SshAskpass::new);
}
#[allow(unused_imports)]
pub use types::*;
