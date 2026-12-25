// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! SSH profiles in the application: the model that holds them, and the views that list, edit
//! and connect to them.

mod askpass;
mod askpass_directory;
pub mod connection;
pub mod editor;
pub mod editor_form;
pub mod foreground;
pub mod further_host;
pub mod icons;
pub mod launch;
pub mod memory;
mod model;
pub mod password_prompt;
pub mod port_forward_block;
pub mod port_forward_widgets;
pub mod port_forwards;
pub mod port_forwards_view;
pub mod prompt_view;
mod selector_view;
pub mod session;
pub mod session_toolbar;
pub mod shell_prompt;
pub mod su_password_injector;
#[cfg(any(test, feature = "integration_tests"))]
pub(crate) mod test_support;
pub(crate) mod toolbar_reveal;
pub mod tree_view;
pub mod widgets;
pub mod zmx_sessions;
pub mod zmx_view;

pub use askpass::{ChangedHostKeyQuestion, SshAskpass, SshAskpassEvent};
pub use editor::{SshProfileEditor, SshProfileEditorEvent};
pub use launch::{SshLaunchPlacement, SshProfileLaunch, plan_ssh_launch, plan_ssh_launch_again};
pub use model::{LoadError, SshProfiles, SshProfilesEvent};
pub use port_forwards::PortForwards;
pub use prompt_view::{SshPromptEvent, SshPromptView, UsernameRequest};
#[cfg(feature = "integration_tests")]
pub use selector_view::SshProfileSelectorAction;
pub use selector_view::{SshProfileSelector, SshProfileSelectorEvent};
pub use session::{SshSessions, backspace_bytes};
pub use session_toolbar::SshSessionToolbar;
pub(crate) use toolbar_reveal::standard_curve;
pub use zmx_sessions::ZmxSessions;

/// What the profile editor is opened on.
#[derive(Clone, Debug)]
pub enum SshEditTarget {
    /// A profile: a stored one, or a new one (not yet in the document) to be saved.
    Profile(zap_ng_ssh_manager::profiles::Profile),
    /// A group: its name, and the defaults of its profiles. A group not yet in the document
    /// is created on save.
    Group(zap_ng_ssh_manager::profiles::ProfileGroup),
    /// The defaults of every profile.
    GlobalDefaults,
}
