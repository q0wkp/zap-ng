// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The settings ZapNG has and Warp doesn't are kept in a file of their own, `zap-ng.toml`, next
//! to `settings.toml`, which so holds only what Warp's own settings file holds.
//!
//! A setting is still defined like any other, with a `toml_path`. Listing that path in
//! [`ZAP_NG_SETTINGS`] moves the setting to `zap-ng.toml`, under the path given beside it.

use std::path::PathBuf;

use warpui_extras::user_preferences::split_toml::Route;

/// The settings kept in `zap-ng.toml`: the `toml_path` each is defined with, and its path in
/// that file.
pub const ZAP_NG_SETTINGS: &[Route] = &[
    // Model providers and the requests sent to them.
    ("agents.warp_agent.providers", "providers"),
    ("agents.byop.last_used_model_id", "byop.last_used_model_id"),
    (
        "agents.byop.last_used_reasoning",
        "byop.last_used_reasoning",
    ),
    (
        "agents.byop.models_dev.download",
        "byop.models_dev.download",
    ),
    ("agents.byop.models_dev.url", "byop.models_dev.url"),
    ("agents.byop_compaction.auto", "byop.compaction.auto"),
    (
        "agents.byop_compaction.headroom_tokens",
        "byop.compaction.headroom_tokens",
    ),
    (
        "agents.byop_compaction.model.model_id",
        "byop.compaction.model.model_id",
    ),
    (
        "agents.byop_compaction.model.provider_id",
        "byop.compaction.model.provider_id",
    ),
    (
        "agents.byop_compaction.retain_ratio",
        "byop.compaction.retain_ratio",
    ),
    ("agents.byop_compaction.prune", "byop.compaction.prune"),
    (
        "agents.byop_compaction.threshold_ratio",
        "byop.compaction.threshold_ratio",
    ),
    // The agent's interface.
    ("agents.warp_agent.default_agent", "agent.default_agent"),
    (
        "agents.warp_agent.appearance.hide_completed_tool_cards",
        "agent.appearance.hide_completed_tool_cards",
    ),
    (
        "agents.warp_agent.input.show_zero_state_hints",
        "agent.input.show_zero_state_hints",
    ),
    (
        "general.persist_conversations",
        "agent.persist_conversations",
    ),
    // Which commands the agent may run.
    (
        "agents.warp_agent.permissions.command_allow_list",
        "agent.command_allow_list",
    ),
    (
        "agents.warp_agent.permissions.command_ask_list",
        "agent.command_ask_list",
    ),
    (
        "agents.warp_agent.permissions.command_deny_list",
        "agent.command_deny_list",
    ),
    (
        "agents.warp_agent.permissions.command_deny_list_allowed_in_sandbox",
        "agent.command_deny_list_allowed_in_sandbox",
    ),
    // Other vendors' CLI agents.
    ("agents.third_party.default_cli_agent", "cli_agents.default"),
    ("agents.third_party.per_agent", "cli_agents.per_agent"),
    // Appearance.
    ("appearance.language", "appearance.language"),
    (
        "appearance.language_restart_notice",
        "appearance.language_restart_notice",
    ),
    (
        "appearance.text.ui_font_name",
        "appearance.text.ui_font_name",
    ),
    (
        "appearance.text.ui_font_size",
        "appearance.text.ui_font_size",
    ),
    (
        "appearance.text.fallback_font_names",
        "appearance.text.fallback_font_names",
    ),
    (
        "appearance.text.ui_fallback_font_names",
        "appearance.text.ui_fallback_font_names",
    ),
    (
        "appearance.text.markdown_heading_h1_scale",
        "appearance.markdown.heading_h1_scale",
    ),
    (
        "appearance.text.markdown_heading_h2_scale",
        "appearance.markdown.heading_h2_scale",
    ),
    (
        "appearance.text.markdown_heading_h3_scale",
        "appearance.markdown.heading_h3_scale",
    ),
    (
        "appearance.text.markdown_heading_h4_scale",
        "appearance.markdown.heading_h4_scale",
    ),
    (
        "appearance.text.markdown_heading_h5_scale",
        "appearance.markdown.heading_h5_scale",
    ),
    (
        "appearance.text.markdown_heading_h6_scale",
        "appearance.markdown.heading_h6_scale",
    ),
    (
        "appearance.tabs.confirm_quick_close",
        "appearance.tabs.confirm_quick_close",
    ),
    (
        "appearance.tabs.quick_close_threshold_ms",
        "appearance.tabs.quick_close_threshold_ms",
    ),
    (
        "appearance.vertical_tabs.show_title_bar_search_bar",
        "appearance.vertical_tabs.show_title_bar_search_bar",
    ),
    // The terminal.
    (
        "terminal.input.show_alias_preview",
        "terminal.input.show_alias_preview",
    ),
    (
        "terminal.input.multiline_command_confirmation_threshold",
        "terminal.input.multiline_command_confirmation_threshold",
    ),
    (
        "terminal.input.tab_long_press_ms",
        "terminal.input.tab_long_press_ms",
    ),
    (
        "terminal.input.shell_completions_while_typing",
        "terminal.input.shell_completions_while_typing",
    ),
    // The network proxy.
    ("network.proxy_mode", "network.proxy.mode"),
    ("network.proxy_url", "network.proxy.url"),
    ("network.proxy_username", "network.proxy.username"),
    ("network.proxy_no_proxy", "network.proxy.no_proxy"),
    // The SSH manager.
    ("warpify.ssh.default_keepalive", "ssh.default_keepalive"),
    (
        "warpify.ssh.enable_ssh_auto_discovery",
        "ssh.auto_discovery",
    ),
    (
        "warpify.ssh.split_pane_on_same_host",
        "ssh.split_pane_on_same_host",
    ),
    (
        "warpify.ssh.prefer_official_extension",
        "ssh.prefer_official_extension",
    ),
    ("warpify.ssh.extension_by_host", "ssh.extension_by_host"),
    ("warpify.ssh.show_extension_chip", "ssh.show_extension_chip"),
    ("warpify.ssh.confirm_reconnect", "ssh.confirm_reconnect"),
    ("warpify.ssh.confirm_disconnect", "ssh.confirm_disconnect"),
    (
        "warpify.ssh.session_toolbar.pinned",
        "ssh.session_toolbar.pinned",
    ),
    (
        "warpify.ssh.session_toolbar.animate",
        "ssh.session_toolbar.animate",
    ),
    (
        "warpify.ssh.session_toolbar.hide_delay_ms",
        "ssh.session_toolbar.hide_delay_ms",
    ),
    ("warpify.subshells.auto_warpify", "warpify.auto_subshells"),
    // Settings sync and updates.
    ("cloud_sync.auto_sync", "sync.auto_sync"),
    ("cloud_sync.sync_platform", "sync.platform"),
    // Drive sync through the user's own storage.
    ("cloud_sync.drive_sync.enabled", "sync.drive.enabled"),
    ("cloud_sync.drive_sync.backend", "sync.drive.backend"),
    (
        "cloud_sync.drive_sync.s3_endpoint",
        "sync.drive.s3.endpoint",
    ),
    ("cloud_sync.drive_sync.s3_region", "sync.drive.s3.region"),
    ("cloud_sync.drive_sync.s3_bucket", "sync.drive.s3.bucket"),
    ("cloud_sync.drive_sync.s3_prefix", "sync.drive.s3.prefix"),
    (
        "cloud_sync.drive_sync.s3_path_style",
        "sync.drive.s3.path_style",
    ),
    (
        "cloud_sync.drive_sync.s3_access_key_id",
        "sync.drive.s3.access_key_id",
    ),
    ("cloud_sync.drive_sync.webdav_url", "sync.drive.webdav.url"),
    (
        "cloud_sync.drive_sync.webdav_username",
        "sync.drive.webdav.username",
    ),
    (
        "cloud_sync.drive_sync.gist_platform",
        "sync.drive.gist.platform",
    ),
    (
        "updates.automatic_updates_enabled",
        "updates.automatic_updates_enabled",
    ),
    // What the import of a Zap install keeps of the user's answers.
    ("zap_import.synced_gist", "zap_import.synced_gist"),
];

/// The file the settings in [`ZAP_NG_SETTINGS`] are kept in.
pub fn zap_ng_settings_file_path() -> PathBuf {
    warp_core::paths::config_local_dir().join("zap-ng.toml")
}

/// The limits on the log files' size, from the `[logging]` table of `zap-ng.toml`:
///
/// ```toml
/// [logging]
/// max_file_size_mb = 50
/// max_total_size_mb = 500
/// ```
///
/// They are read once, before logging starts, so a change takes effect at the next start.
/// Zero turns a limit off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogLimits {
    /// The size the log file is rotated at while running.
    pub max_file_size_bytes: u64,
    /// The disk space the log files may take together.
    pub max_total_size_bytes: u64,
}

impl Default for LogLimits {
    fn default() -> Self {
        Self {
            max_file_size_bytes: warp_logging::DEFAULT_MAX_FILE_SIZE_BYTES,
            max_total_size_bytes: warp_logging::DEFAULT_MAX_TOTAL_SIZE_BYTES,
        }
    }
}

impl LogLimits {
    /// Reads the limits from `zap-ng.toml`. Whatever is missing or can't be read keeps its
    /// default: logging hasn't started, so there is nowhere to report it.
    pub fn read() -> Self {
        std::fs::read_to_string(zap_ng_settings_file_path())
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    fn parse(text: &str) -> Self {
        const BYTES_PER_MB: u64 = 1024 * 1024;

        let mut limits = Self::default();
        let Ok(table) = text.parse::<toml::Table>() else {
            return limits;
        };
        let Some(logging) = table.get("logging").and_then(toml::Value::as_table) else {
            return limits;
        };
        let megabytes = |key: &str| {
            logging
                .get(key)
                .and_then(toml::Value::as_integer)
                .and_then(|megabytes| u64::try_from(megabytes).ok())
                .map(|megabytes| megabytes.saturating_mul(BYTES_PER_MB))
        };
        if let Some(bytes) = megabytes("max_file_size_mb") {
            limits.max_file_size_bytes = bytes;
        }
        if let Some(bytes) = megabytes("max_total_size_mb") {
            limits.max_total_size_bytes = bytes;
        }
        limits
    }
}

#[cfg(test)]
#[path = "zap_ng_file_tests.rs"]
mod tests;
