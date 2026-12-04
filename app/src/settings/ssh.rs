// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: added settings for SSH keepalives and for opening splits of an SSH pane on the same host.

use std::collections::HashMap;

use settings::macros::define_settings_group;
use settings::{RespectUserSyncSetting, Setting as _, SupportedPlatforms, SyncToCloud};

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
            description: "Whether the SSH wrapper sends keepalives (ServerAliveInterval=30, ServerAliveCountMax=6) on connections whose SSH configuration leaves ServerAliveInterval at 0, so that idle sessions survive NAT and firewall timeouts. A keepalive interval set in your SSH configuration or with -o is kept.",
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
            description: "Whether splitting a pane whose shell is in an SSH session opens the new pane on the same host, by running the same ssh command (or connecting through the SSH manager with the server's saved credentials) and then changing to the same directory there. Splitting with a chosen shell always opens a local shell.",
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
            description: "Whether a host that has Warp's official SSH extension installed, and not ZapNG's own (zapify), is served by the official one instead of having zapify installed. What ZapNG adds to the extension (the server file browser, chunked file transfer, remote image previews) is not available then. With this off, the official extension is only what ZapNG falls back to when zapify can't be installed.",
        },
        show_zapify_chip: ShowZapifyChip {
            type: bool,
            default: false,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "ShowZapifyChip",
            toml_path: "warpify.ssh.show_zapify_chip",
            description: "Whether the prompt of an SSH session served by ZapNG's own extension, zapify, shows a chip saying so. The chip of Warp's official extension, which serves a session in the compatibility mode, is always shown.",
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
            description: "What was chosen, with Remember for this host ticked, for a host whose SSH extension was missing: the host as user@hostname, and zapify (install ZapNG's own extension), warpify (use Warp's official extension, which the host has) or none (continue without one). A host listed here is not asked about again.",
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
    /// Install ZapNG's own extension, zapify.
    Zapify,
    /// Use Warp's official extension, which the host has: the compatibility mode.
    Warpify,
    /// Continue without an extension.
    None,
}

impl SshExtensionChoice {
    /// The name the choice is saved under.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Zapify => "zapify",
            Self::Warpify => "warpify",
            Self::None => "none",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "zapify" => Some(Self::Zapify),
            "warpify" => Some(Self::Warpify),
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
            log::warn!("Can't save the SSH extension chosen for {host}: {error:#}");
        }
    }
}
