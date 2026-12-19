// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: pointed the documentation links at ZapNG's own docs and removed the Slack and privacy policy links; renamed the Warp and Zap names to ZapNG.

use warp_core::channel::ChannelState;

/// Where ZapNG's documentation is read: the `docs/` directory of its repository.
const DOCS_ROOT_URL: &str = "https://github.com/q0wkp/zap-ng/blob/main/docs";

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const GITHUB_ISSUES_URL: &str = "https://github.com/q0wkp/zap-ng/issues";

/// The releases, each with its notes.
pub const RELEASES_URL: &str = "https://github.com/q0wkp/zap-ng/releases";

// Warp's documentation site, Slack community and privacy policy do not apply to ZapNG, so
// nothing here points to them. An interface entry links to a page of ZapNG's own
// documentation through a `DocsLink`, or is not shown where ZapNG has no page for it: an empty
// address is never passed to `open_url`, since the system reports an error for one.

/// A place in ZapNG's documentation that the interface links to: a page of `docs/` (its file
/// name without the extension) and, optionally, an anchor that both languages of the page
/// define as `<a id="..."></a>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DocsLink {
    page: &'static str,
    anchor: Option<&'static str>,
}

impl DocsLink {
    /// The front page of the documentation.
    pub const INDEX: Self = Self::page("README");
    pub const CUSTOM_THEMES: Self = Self::anchor("configuration", "custom-themes");
    pub const SHELLS: Self = Self::anchor("terminal", "shells");
    pub const NOTIFICATIONS: Self = Self::anchor("terminal", "notifications");
    pub const LAUNCH_CONFIGURATIONS: Self = Self::anchor("terminal", "launch-configurations");
    pub const UPDATING: Self = Self::anchor("installation", "updating");
    pub const MCP_SERVERS: Self = Self::anchor("agents", "mcp-servers");
    pub const MCP_SERVERS_FROM_OTHER_AGENTS: Self =
        Self::anchor("agents", "mcp-servers-from-other-agents");
    pub const WARPIFY: Self = Self::page("warpify");
    pub const WARPIFY_SUBSHELLS: Self = Self::anchor("warpify", "subshells");
    pub const WARPIFY_SSH: Self = Self::anchor("warpify", "ssh");
    pub const DRIVE: Self = Self::page("drive");
    pub const DRIVE_IMPORT: Self = Self::anchor("drive", "import");
    pub const SLOW_SHELL_STARTUP: Self = Self::anchor("troubleshooting", "slow-shell-startup");
    pub const SHELL_EXITED: Self = Self::anchor("troubleshooting", "shell-exited");
    pub const SSH_COMPLETIONS: Self = Self::anchor("troubleshooting", "ssh-completions");
    pub const NOTIFICATIONS_TROUBLESHOOTING: Self =
        Self::anchor("troubleshooting", "notifications");
    pub const XWAYLAND_AFTER_A_CRASH: Self = Self::anchor("troubleshooting", "xwayland");

    /// Every link above, for the test that holds each to an existing page and anchor.
    #[cfg(test)]
    const ALL: &[Self] = &[
        Self::INDEX,
        Self::CUSTOM_THEMES,
        Self::SHELLS,
        Self::NOTIFICATIONS,
        Self::LAUNCH_CONFIGURATIONS,
        Self::UPDATING,
        Self::MCP_SERVERS,
        Self::MCP_SERVERS_FROM_OTHER_AGENTS,
        Self::WARPIFY,
        Self::WARPIFY_SUBSHELLS,
        Self::WARPIFY_SSH,
        Self::DRIVE,
        Self::DRIVE_IMPORT,
        Self::SLOW_SHELL_STARTUP,
        Self::SHELL_EXITED,
        Self::SSH_COMPLETIONS,
        Self::NOTIFICATIONS_TROUBLESHOOTING,
        Self::XWAYLAND_AFTER_A_CRASH,
    ];

    const fn page(page: &'static str) -> Self {
        Self { page, anchor: None }
    }

    const fn anchor(page: &'static str, anchor: &'static str) -> Self {
        Self {
            page,
            anchor: Some(anchor),
        }
    }

    /// The address to open: the Simplified Chinese page when the interface is in Chinese,
    /// else the English one.
    pub fn url(self) -> String {
        let is_chinese = crate::i18n::current_languages()
            .first()
            .is_some_and(|language| language.language.as_str() == "zh");
        self.url_for_language(is_chinese)
    }

    fn url_for_language(self, is_chinese: bool) -> String {
        let Self { page, anchor } = self;
        let path = page_path(page, is_chinese);
        match anchor {
            Some(anchor) => format!("{DOCS_ROOT_URL}/{path}#{anchor}"),
            None => format!("{DOCS_ROOT_URL}/{path}"),
        }
    }
}

/// The file of a page below `docs/` in a language: the English page as named, the Simplified
/// Chinese one at the same place under `docs/zh_CN/`, and for the front page `README/README_CN.md`
/// beside it.
fn page_path(page: &str, is_chinese: bool) -> String {
    match (is_chinese, page) {
        (false, _) => format!("{page}.md"),
        (true, "README") => "README/README_CN.md".to_owned(),
        (true, _) => format!("zh_CN/{page}.md"),
    }
}

pub fn feedback_form_url() -> String {
    let mut url = url::Url::parse("https://github.com/q0wkp/zap-ng/issues/new/choose")
        .expect("Should not fail to parse");
    if let Some(version) = ChannelState::app_version() {
        url.query_pairs_mut().append_pair("zap-ng-version", version);
    }
    url.query_pairs_mut()
        .append_pair("os-version", &os_info::get().version().to_string());
    url.to_string()
}

#[cfg(test)]
#[path = "links_tests.rs"]
mod tests;
