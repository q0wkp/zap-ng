// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::settings::zap_ng_file::ZAP_NG_SETTINGS;

/// The path in `zap-ng.toml` of the setting defined with `toml_path`.
fn zap_ng_path(toml_path: Option<&'static str>) -> Option<&'static str> {
    let toml_path = toml_path?;
    ZAP_NG_SETTINGS
        .iter()
        .find(|(setting_path, _)| *setting_path == toml_path)
        .map(|(_, file_path)| *file_path)
}

#[test]
fn the_session_toolbar_starts_in_view_and_its_settings_are_stored_in_zap_ng_toml() {
    assert!(*PinSshSessionToolbar::new(None).value());
    assert_eq!(
        zap_ng_path(PinSshSessionToolbar::toml_path()),
        Some("ssh.session_toolbar.pinned")
    );
    assert_eq!(
        *SshSessionToolbarHideDelayMs::new(None).value(),
        DEFAULT_SESSION_TOOLBAR_HIDE_DELAY_MS
    );
    assert!(SESSION_TOOLBAR_HIDE_DELAY_MS_RANGE.contains(&DEFAULT_SESSION_TOOLBAR_HIDE_DELAY_MS));
    assert_eq!(
        zap_ng_path(SshSessionToolbarHideDelayMs::toml_path()),
        Some("ssh.session_toolbar.hide_delay_ms")
    );
}

#[test]
fn reconnect_asks_until_told_otherwise_and_the_answer_is_stored_in_zap_ng_toml() {
    assert!(*ConfirmSshReconnect::new(None).value());
    assert_eq!(
        zap_ng_path(ConfirmSshReconnect::toml_path()),
        Some("ssh.confirm_reconnect")
    );
}

#[test]
fn disconnect_asks_until_told_otherwise_and_the_answer_is_stored_in_zap_ng_toml() {
    assert!(*ConfirmSshDisconnect::new(None).value());
    assert_eq!(
        zap_ng_path(ConfirmSshDisconnect::toml_path()),
        Some("ssh.confirm_disconnect")
    );
}

#[test]
fn the_session_toolbar_slides_until_told_otherwise_and_that_is_stored_in_zap_ng_toml() {
    assert!(*AnimateSshSessionToolbar::new(None).value());
    assert_eq!(
        zap_ng_path(AnimateSshSessionToolbar::toml_path()),
        Some("ssh.session_toolbar.animate")
    );
}
