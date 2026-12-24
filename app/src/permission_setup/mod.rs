// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The permission setup: a dialog that asks for the macOS permissions the terminal and the
//! programs run in it need (Full Disk Access, the local network, Developer Tools,
//! notifications and, optionally, Accessibility). It opens by itself at the first launch until
//! it has been closed once, and again from the command palette or the Privacy settings page.
//! Each row shows whether its permission is granted, read again every moment the dialog is
//! open, and a button that asks the system for it or opens the pane of System Settings where
//! it is turned on.

mod permission;
mod probe;
mod view;

use std::sync::atomic::{AtomicBool, Ordering};

pub use view::{PermissionSetupEvent, PermissionSetupView};
use warp_core::channel::{Channel, ChannelState};
use warp_core::user_preferences::GetUserPreferences as _;
use warpui::AppContext;

/// Set once the dialog has been closed: it no longer opens by itself.
const COMPLETED_KEY: &str = "ZapNGPermissionSetupCompleted";
/// Set once the system has been asked for the local network. Probing the local network makes
/// macOS ask the user, so it is probed only after the user asked for it in the dialog.
const LOCAL_NETWORK_ASKED_KEY: &str = "ZapNGPermissionSetupLocalNetworkAsked";
/// Set once the system has been asked for Accessibility: the next request opens its pane.
const ACCESSIBILITY_ASKED_KEY: &str = "ZapNGPermissionSetupAccessibilityAsked";

/// Whether a window of this launch has opened the dialog by itself already.
static OPENED_AT_LAUNCH: AtomicBool = AtomicBool::new(false);

pub fn init(app: &mut AppContext) {
    view::init(app);
}

/// Whether this system has the permissions the setup asks for.
pub fn is_supported() -> bool {
    cfg!(target_os = "macos")
}

/// Whether the window being created opens the dialog by itself: on macOS, until the dialog has
/// been closed once, in the first window of a launch, never in tests.
pub fn take_first_launch_opening(ctx: &AppContext) -> bool {
    is_supported()
        && !cfg!(test)
        && ChannelState::channel() != Channel::Integration
        && !read_flag(ctx, COMPLETED_KEY)
        && !OPENED_AT_LAUNCH.swap(true, Ordering::Relaxed)
}

fn mark_completed(ctx: &AppContext) {
    write_flag(ctx, COMPLETED_KEY);
}

/// Whether the dialog was closed once, so that it no longer opens by itself.
pub fn was_closed(ctx: &AppContext) -> bool {
    read_flag(ctx, COMPLETED_KEY)
}

/// Has the dialog open by itself again, in the first window of the next launch.
pub fn open_by_itself_again(ctx: &AppContext) {
    if let Err(error) = ctx.private_user_preferences().remove_value(COMPLETED_KEY) {
        log::warn!("Could not remove {COMPLETED_KEY}: {error}");
    }
}

fn local_network_was_asked(ctx: &AppContext) -> bool {
    read_flag(ctx, LOCAL_NETWORK_ASKED_KEY)
}

fn mark_local_network_asked(ctx: &AppContext) {
    write_flag(ctx, LOCAL_NETWORK_ASKED_KEY);
}

fn accessibility_was_asked(ctx: &AppContext) -> bool {
    read_flag(ctx, ACCESSIBILITY_ASKED_KEY)
}

fn mark_accessibility_asked(ctx: &AppContext) {
    write_flag(ctx, ACCESSIBILITY_ASKED_KEY);
}

fn read_flag(ctx: &AppContext, key: &str) -> bool {
    ctx.private_user_preferences()
        .read_value(key)
        .ok()
        .flatten()
        .and_then(|value| serde_json::from_str::<bool>(&value).ok())
        .unwrap_or(false)
}

fn write_flag(ctx: &AppContext, key: &str) {
    if let Err(error) = ctx.private_user_preferences().write_value(
        key,
        serde_json::to_string(&true).expect("bool serializes to JSON"),
    ) {
        log::warn!("Could not save {key}: {error}");
    }
}
