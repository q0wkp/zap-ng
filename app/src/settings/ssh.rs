// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: added settings for SSH keepalives and for opening splits of an SSH pane on the same host; added the settings of the session toolbar.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::time::Duration;

use settings::macros::define_settings_group;
use settings::{RespectUserSyncSetting, Setting as _, SupportedPlatforms, SyncToCloud};

/// How long the session toolbar stays, when it is not kept in view, after the pointer left
/// the tab bar and the toolbar: Warp's own wait before a tab bar shown on hover hides.
pub const DEFAULT_SESSION_TOOLBAR_HIDE_DELAY_MS: u64 = 500;
/// The waits the setting takes, in milliseconds.
pub const SESSION_TOOLBAR_HIDE_DELAY_MS_RANGE: RangeInclusive<u64> = 0..=10_000;

define_settings_group!(SshSettings,
    settings: [
        enable_ssh_auto_discovery: EnableSshAutoDiscovery {
            type: bool,
            default: true,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "EnableSSHAutoDiscovery",
            toml_path: "warpify.ssh.enable_ssh_auto_discovery",
            description: "Whether to auto-discover SSH hosts from ~/.ssh/config.",
        },
        default_keepalive: DefaultSshKeepalive {
            type: bool,
            default: true,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "DefaultSshKeepalive",
            toml_path: "warpify.ssh.default_keepalive",
            description: "Whether the SSH wrapper sends keepalives, with the interval and count of the default SSH profile settings, on connections whose SSH configuration leaves ServerAliveInterval at 0. A keepalive interval set in your SSH configuration or with -o is kept.",
        },
        split_pane_on_same_host: SplitPaneOnSameSshHost {
            type: bool,
            default: true,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "SplitPaneOnSameSshHost",
            toml_path: "warpify.ssh.split_pane_on_same_host",
            description: "Whether splitting a pane whose shell is in an SSH session opens the new pane on the same host, by running the same ssh command (or connecting to the same SSH profile, with its saved credentials) and then changing to the same directory there. Splitting with a chosen shell always opens a local shell.",
        },
        prefer_official_extension: PreferOfficialSshExtension {
            type: bool,
            default: false,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "PreferOfficialSshExtension",
            toml_path: "warpify.ssh.prefer_official_extension",
            description: "Whether a host that has Warp's official SSH extension installed, and not ZapNG's own, is served by the official one instead of having ZapNG's installed. What ZapNG adds to the extension (the server file browser, chunked file transfer, remote image previews) is not available then. With this off, the official extension is only what ZapNG falls back to when its own can't be installed.",
        },
        show_ssh_extension_chip: ShowSshExtensionChip {
            type: bool,
            default: false,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "ShowSshExtensionChip",
            toml_path: "warpify.ssh.show_extension_chip",
            description: "Whether the prompt of an SSH session served by ZapNG's own extension shows a chip saying so. The chip of Warp's official extension, which serves a session in the compatibility mode, is always shown.",
        },
        auto_warpify_subshells: AutoWarpifySubshells {
            type: bool,
            default: true,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "AutoWarpifySubshells",
            toml_path: "warpify.subshells.auto_warpify",
            description: "Whether a subshell started by a known command (bash, zsh, fish, docker exec, su, sudo -s and the like, and the commands added in the settings) is Warpified without asking, once its prompt waits for input. With this off, and for a shell that does not say when it waits for input (bash before 5.1), ZapNG offers to Warpify the subshell instead.",
        },
        extension_by_host: SshExtensionByHost {
            type: HashMap<String, String>,
            default: HashMap::default(),
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "SshExtensionByHost",
            toml_path: "warpify.ssh.extension_by_host",
            description: "What was chosen, with Remember for this host ticked, for a host whose SSH extension was missing: the host as user@hostname, and zap-ng (install ZapNG's own extension), warp (use Warp's official extension, which the host has) or none (continue without one). A host listed here is not asked about again.",
        },
        pin_session_toolbar: PinSshSessionToolbar {
            type: bool,
            default: true,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "PinSshSessionToolbar",
            toml_path: "warpify.ssh.session_toolbar.pinned",
            description: "Whether the toolbar of an SSH session stays in view, in a row of its own above the terminal. With this off, the toolbar lies over the top of the terminal and shows only while the pointer is on the tab bar or on the toolbar.",
        },
        session_toolbar_hide_delay_ms: SshSessionToolbarHideDelayMs {
            type: u64,
            default: DEFAULT_SESSION_TOOLBAR_HIDE_DELAY_MS,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "SshSessionToolbarHideDelayMs",
            toml_path: "warpify.ssh.session_toolbar.hide_delay_ms",
            description: "When the toolbar of an SSH session is not kept in view: milliseconds it stays after the pointer left the tab bar and the toolbar, from 0 to 10000.",
        },
        animate_session_toolbar: AnimateSshSessionToolbar {
            type: bool,
            default: true,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "AnimateSshSessionToolbar",
            toml_path: "warpify.ssh.session_toolbar.animate",
            description: "When the toolbar of an SSH session is not kept in view: whether it slides out from under the tab bar and back. With this off it shows and hides at once.",
        },
        confirm_reconnect: ConfirmSshReconnect {
            type: bool,
            default: true,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "ConfirmSshReconnect",
            toml_path: "warpify.ssh.confirm_reconnect",
            description: "Whether Reconnect in the toolbar of an SSH session asks before it closes a connection that is up.",
        },
        confirm_disconnect: ConfirmSshDisconnect {
            type: bool,
            default: true,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "ConfirmSshDisconnect",
            toml_path: "warpify.ssh.confirm_disconnect",
            description: "Whether Disconnect in the toolbar of an SSH session asks before it closes the connection.",
        },
        reuse_existing_control_master: ReuseExistingSshControlMaster {
            type: bool,
            default: false,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "ReuseExistingSshControlMaster",
            toml_path: "warpify.ssh.reuse_existing_control_master",
            description: "Whether the legacy SSH wrapper attaches to an existing SSH ControlMaster for the destination host instead of always creating its own.",
        },
    ]
);

/// What to do about a host whose SSH extension is missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SshExtensionChoice {
    /// Install ZapNG's own extension.
    ZapNg,
    /// Use Warp's official extension, which the host has: the compatibility mode.
    Warp,
    /// Continue without an extension.
    None,
}

impl SshExtensionChoice {
    /// The name the choice is saved under.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ZapNg => "zap-ng",
            Self::Warp => "warp",
            Self::None => "none",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "zap-ng" => Some(Self::ZapNg),
            "warp" => Some(Self::Warp),
            "none" => Some(Self::None),
            _ => Option::None,
        }
    }
}

/// The name a host's choice is remembered under.
pub fn ssh_extension_host_key(user: &str, hostname: &str) -> String {
    format!("{user}@{hostname}")
}

impl SshSettings {
    /// How long the session toolbar stays after the pointer left the tab bar and the toolbar.
    pub fn session_toolbar_hide_delay(&self) -> Duration {
        Duration::from_millis((*self.session_toolbar_hide_delay_ms).clamp(
            *SESSION_TOOLBAR_HIDE_DELAY_MS_RANGE.start(),
            *SESSION_TOOLBAR_HIDE_DELAY_MS_RANGE.end(),
        ))
    }

    /// What was remembered for a host whose SSH extension is missing.
    pub fn extension_choice_for_host(&self, host: &str) -> Option<SshExtensionChoice> {
        self.extension_by_host
            .value()
            .get(host)
            .and_then(|name| SshExtensionChoice::parse(name))
    }

    /// Remembers `choice` for a host, or with `None` forgets what was remembered.
    pub fn remember_extension_choice(
        &mut self,
        host: &str,
        choice: Option<SshExtensionChoice>,
        ctx: &mut warpui::ModelContext<Self>,
    ) {
        let mut by_host = self.extension_by_host.value().clone();
        match choice {
            Some(choice) => {
                by_host.insert(host.to_owned(), choice.as_str().to_owned());
            }
            Option::None => {
                by_host.remove(host);
            }
        }
        if let Err(error) = self.extension_by_host.set_value(by_host, ctx) {
            log::warn!("Can't save the SSH extension chosen for a host: {error:#}");
        }
    }
}

#[cfg(test)]
#[path = "ssh_tests.rs"]
mod tests;
