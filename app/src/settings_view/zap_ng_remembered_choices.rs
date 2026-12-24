// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What ZapNG remembers of the user's "don't ask again", "don't show again" and "always allow":
//! one table, [`ALL`], that the settings page "Confirmations & tips" lists.
//!
//! An entry reads and writes the value the rest of ZapNG reads (a setting, a key of the private
//! store, an execution profile), never a copy of it. A new remembered choice is one more entry
//! of the table: a setting takes one line with [`setting!`], anything else a
//! [`RememberedChoice`] written out.

use cloud_object_models::{
    AIExecutionProfile, ActionPermission, AskUserQuestionPermission, WriteToPtyPermission,
};
use settings::Setting as _;
use warp_core::user_preferences::GetUserPreferences as _;
use warp_errors::report_if_error;
use warpui::{AppContext, Entity, SingletonEntity, ViewContext};

use super::zap_ng_remembered_choices_page::RememberedChoicesPageView;
use crate::ai::execution_profiles::profiles::AIExecutionProfilesModel;
use crate::banner::BannerState;
use crate::settings::language::LanguageSettings;
use crate::settings::zap_import::{ZapImportSettings, ZapImportSyncedGist};
use crate::settings::{
    AISettings, CodeSettings, EmacsBindingsSettings, InputSettings, SshSettings, VimBannerSettings,
};
use crate::terminal::general_settings::GeneralSettings;
use crate::terminal::session_settings::{NotificationsMode, SessionSettings};
use crate::terminal::settings::{Osc52ClipboardAccess, TerminalSettings};
use crate::workspace::tab_settings::TabSettings;

/// The groups the page lists the entries under, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Confirmations,
    Permissions,
    PerHost,
    BannersAndTips,
}

impl Group {
    pub const ALL: [Group; 4] = [
        Group::Confirmations,
        Group::Permissions,
        Group::PerHost,
        Group::BannersAndTips,
    ];

    pub fn title(self) -> String {
        match self {
            Group::Confirmations => crate::t!("settings-remembered-group-confirmations"),
            Group::Permissions => crate::t!("settings-remembered-group-permissions"),
            Group::PerHost => crate::t!("settings-remembered-group-per-host"),
            Group::BannersAndTips => crate::t!("settings-remembered-group-banners"),
        }
    }
}

/// What kind of thing an entry turns off, which sets the words of its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Something ZapNG asks: restoring has it asked again.
    Question,
    /// Something ZapNG shows: restoring has it shown again.
    Notice,
}

/// What an entry holds now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The entry does not exist here: another system's, or its plugin is missing.
    Absent,
    /// Nothing is remembered: ZapNG asks, or shows.
    Open,
    /// A choice is remembered. The text, if any, says which or how many.
    Kept(Option<String>),
}

impl State {
    fn kept_if(kept: bool) -> Self {
        if kept { State::Kept(None) } else { State::Open }
    }

    pub fn is_kept(&self) -> bool {
        matches!(self, State::Kept(_))
    }
}

/// One remembered choice.
pub struct RememberedChoice {
    /// A name of its own, for tests and logs.
    pub id: &'static str,
    pub group: Group,
    pub kind: Kind,
    /// What the row is called: the label the thing has elsewhere in the settings, where it
    /// has one.
    pub label: fn(&AppContext) -> String,
    pub state: fn(&AppContext) -> State,
    /// Forgets the choice: ZapNG asks or shows again.
    pub restore: fn(&mut AppContext),
    /// Has the page drawn again when the stored value changes elsewhere.
    pub watch: fn(&mut ViewContext<RememberedChoicesPageView>),
}

fn watch_nothing(_: &mut ViewContext<RememberedChoicesPageView>) {}

/// Has the page read every entry again when the model `M` says that it changed.
fn watch_model<M>(ctx: &mut ViewContext<RememberedChoicesPageView>)
where
    M: SingletonEntity,
    <M as Entity>::Event: 'static,
{
    ctx.subscribe_to_model(&M::handle(ctx), |page, _, _, ctx| page.refresh(ctx));
}

/// An entry kept in a setting. `state` tells from the setting's value what is remembered, and
/// `restored` gives, from that value, the one that remembers nothing.
macro_rules! setting {
    (
        $id:literal, $group:expr, $kind:expr, $label:literal,
        $settings:ty, $field:ident,
        state: $state:expr,
        restored: $restored:expr $(,)?
    ) => {
        RememberedChoice {
            id: $id,
            group: $group,
            kind: $kind,
            label: |_| crate::t!($label),
            state: |app| {
                let state: fn(&_) -> State = $state;
                state(<$settings>::as_ref(app).$field.value())
            },
            restore: |app| {
                <$settings>::handle(app).update(app, |settings, ctx| {
                    let restored: fn(&_) -> _ = $restored;
                    let value = restored(settings.$field.value());
                    report_if_error!(settings.$field.set_value(value, ctx));
                });
            },
            watch: watch_model::<$settings>,
        }
    };
}

/// An entry kept in a switch: `kept_when` is the switch's value once the choice was made.
macro_rules! switch {
    (
        $id:literal, $group:expr, $kind:expr, $label:literal,
        $settings:ty, $field:ident, kept_when: $kept:literal $(,)?
    ) => {
        setting!(
            $id, $group, $kind, $label, $settings, $field,
            state: |value: &bool| State::kept_if(*value == $kept),
            restored: |_: &bool| !$kept,
        )
    };
}

/// An entry kept as a banner's state.
macro_rules! banner {
    ($id:literal, $label:literal, $settings:ty, $field:ident $(,)?) => {
        setting!(
            $id, Group::BannersAndTips, Kind::Notice, $label, $settings, $field,
            state: |value: &BannerState| State::kept_if(*value == BannerState::Dismissed),
            restored: |_: &BannerState| BannerState::NotDismissed,
        )
    };
}

/// An entry kept as a key of the private store that holds `true` once the choice was made.
macro_rules! private_key {
    ($id:literal, $group:expr, $kind:expr, $label:literal, $key:expr $(,)?) => {
        RememberedChoice {
            id: $id,
            group: $group,
            kind: $kind,
            label: |_| crate::t!($label),
            state: |app| State::kept_if(private_key_is_set(app, $key)),
            restore: |app| clear_private_key(app, $key),
            watch: watch_nothing,
        }
    };
}

fn private_key_is_set(app: &AppContext, key: &str) -> bool {
    app.private_user_preferences()
        .read_value(key)
        .ok()
        .flatten()
        .is_some_and(|value| value == "true")
}

fn clear_private_key(app: &AppContext, key: &str) {
    if let Err(error) = app.private_user_preferences().remove_value(key) {
        log::warn!("Can't remove {key} from the private store: {error}");
    }
}

/// How many of something a choice is remembered for, in the interface's words.
fn count_of_hosts(count: usize) -> State {
    if count == 0 {
        State::Open
    } else {
        State::Kept(Some(crate::t!(
            "settings-remembered-count-hosts",
            count = count
        )))
    }
}

// The questions of the plugin that imports a Zap install are settings of its manifest, which
// the plugin settings list too.

const ZAP_IMPORT_PLUGIN: &str = "import-zap";

fn plugin_setting(key: &str) -> Option<crate::plugins::SettingInfo> {
    let (plugins, _) = crate::plugins::list();
    plugins
        .into_iter()
        .find(|plugin| plugin.id == ZAP_IMPORT_PLUGIN)?
        .settings
        .into_iter()
        .find(|setting| setting.key == key)
}

fn plugin_setting_label(key: &str) -> String {
    plugin_setting(key)
        .map(|setting| setting.title)
        .unwrap_or_default()
}

fn plugin_setting_state(key: &str) -> State {
    match plugin_setting(key) {
        Some(setting) => State::kept_if(!setting.enabled),
        None => State::Absent,
    }
}

fn restore_plugin_setting(key: &str, app: &mut AppContext) {
    if let Err(error) = crate::plugins::set_setting(ZAP_IMPORT_PLUGIN, key, true) {
        log::warn!("{error:#}");
        return;
    }
    // The settings hold the changed file in memory, and would write their copy over it.
    if let Err(error) = settings::PublicPreferences::as_ref(app).reload_from_disk() {
        log::warn!("Can't read the settings again: {error}");
    }
}

/// An entry kept as a setting of the import plugin's manifest, off once the choice was made.
macro_rules! plugin_question {
    ($id:literal, $key:literal) => {
        RememberedChoice {
            id: $id,
            group: Group::Confirmations,
            kind: Kind::Question,
            label: |_| plugin_setting_label($key),
            state: |_| plugin_setting_state($key),
            restore: |app| restore_plugin_setting($key, app),
            watch: watch_model::<crate::user_config::WarpConfig>,
        }
    };
}

// What the agent may do without asking is kept in each execution profile, which the profile
// editor shows too.

/// The profiles that `remembers` holds for.
fn profiles_that(
    app: &AppContext,
    remembers: fn(&AIExecutionProfile) -> bool,
) -> Vec<crate::ai::execution_profiles::ExecutionProfileId> {
    let model = AIExecutionProfilesModel::as_ref(app);
    model
        .get_all_profile_ids()
        .into_iter()
        .filter(|id| {
            model
                .get_profile_by_id(id, app)
                .is_some_and(|profile| remembers(profile.data()))
        })
        .collect()
}

fn count_of_profiles(app: &AppContext, remembers: fn(&AIExecutionProfile) -> bool) -> State {
    match profiles_that(app, remembers).len() {
        0 => State::Open,
        count => State::Kept(Some(crate::t!(
            "settings-remembered-count-profiles",
            count = count
        ))),
    }
}

fn reads_files_without_asking(profile: &AIExecutionProfile) -> bool {
    profile.read_files == ActionPermission::AlwaysAllow
}

fn writes_to_commands_without_asking(profile: &AIExecutionProfile) -> bool {
    profile.write_to_pty == WriteToPtyPermission::AlwaysAllow
}

fn never_asks_questions(profile: &AIExecutionProfile) -> bool {
    profile.ask_user_question == AskUserQuestionPermission::Never
}

/// An entry kept in the execution profiles: `remembers` tells a profile that holds the choice,
/// and `restore` sets one profile back to asking.
macro_rules! profile_permission {
    ($id:literal, $label:literal, $remembers:expr, $restore:expr $(,)?) => {
        RememberedChoice {
            id: $id,
            group: Group::Permissions,
            kind: Kind::Question,
            label: |_| crate::t!($label),
            state: |app| count_of_profiles(app, $remembers),
            restore: |app| {
                let profiles = profiles_that(app, $remembers);
                AIExecutionProfilesModel::handle(app).update(app, |model, ctx| {
                    for id in &profiles {
                        $restore(model, id, ctx);
                    }
                });
            },
            watch: watch_model::<AIExecutionProfilesModel>,
        }
    };
}

/// Every remembered choice the settings list, in the order they are listed within a group.
pub static ALL: &[RememberedChoice] = &[
    // Confirmations.
    switch!(
        "quit-warning", Group::Confirmations, Kind::Question,
        "settings-features-show-quit-warning",
        GeneralSettings, show_warning_before_quitting, kept_when: false,
    ),
    switch!(
        "quick-tab-close", Group::Confirmations, Kind::Question,
        "settings-appearance-tab-confirm-quick-close-label",
        TabSettings, confirm_quick_tab_close, kept_when: false,
    ),
    switch!(
        "ssh-reconnect", Group::Confirmations, Kind::Question,
        "ssh-profiles-settings-confirm-reconnect",
        SshSettings, confirm_reconnect, kept_when: false,
    ),
    switch!(
        "ssh-disconnect", Group::Confirmations, Kind::Question,
        "ssh-profiles-settings-confirm-disconnect",
        SshSettings, confirm_disconnect, kept_when: false,
    ),
    plugin_question!("zap-import", "ask_to_import"),
    plugin_question!("zap-import-update", "ask_to_update"),
    setting!(
        "zap-import-synced-gist", Group::Confirmations, Kind::Question,
        "settings-remembered-zap-import-synced-gist",
        ZapImportSettings, synced_gist,
        state: |value: &ZapImportSyncedGist| State::kept_if(*value != ZapImportSyncedGist::Ask),
        restored: |_: &ZapImportSyncedGist| ZapImportSyncedGist::Ask,
    ),
    switch!(
        "language-restart-notice", Group::Confirmations, Kind::Notice,
        "settings-remembered-language-restart-notice",
        LanguageSettings, show_restart_notice, kept_when: false,
    ),
    // Permissions.
    setting!(
        "osc52-clipboard-access", Group::Permissions, Kind::Question,
        "settings-features-osc52-clipboard-access",
        TerminalSettings, osc52_clipboard_access,
        state: |value: &Osc52ClipboardAccess| match value {
            Osc52ClipboardAccess::Deny => State::Open,
            Osc52ClipboardAccess::WriteOnly => {
                State::Kept(Some(crate::t!("settings-features-osc52-write-only")))
            }
            Osc52ClipboardAccess::ReadWrite => {
                State::Kept(Some(crate::t!("settings-features-osc52-read-write")))
            }
        },
        restored: |_: &Osc52ClipboardAccess| Osc52ClipboardAccess::Deny,
    ),
    profile_permission!(
        "agent-read-files",
        "settings-remembered-agent-read-files",
        reads_files_without_asking,
        |model: &mut AIExecutionProfilesModel, id, ctx| {
            model.set_read_files(id, &ActionPermission::AlwaysAsk, ctx)
        },
    ),
    profile_permission!(
        "agent-write-to-commands",
        "settings-remembered-agent-write-to-commands",
        writes_to_commands_without_asking,
        |model: &mut AIExecutionProfilesModel, id, ctx| {
            model.set_write_to_pty(id, &WriteToPtyPermission::AlwaysAsk, ctx)
        },
    ),
    profile_permission!(
        "agent-ask-questions",
        "settings-remembered-agent-ask-questions",
        never_asks_questions,
        |model: &mut AIExecutionProfilesModel, id, ctx| {
            model.set_ask_user_question(id, AskUserQuestionPermission::AlwaysAsk, ctx)
        },
    ),
    switch!(
        "aws-bedrock-auto-login", Group::Permissions, Kind::Question,
        "settings-remembered-aws-bedrock-auto-login",
        AISettings, aws_bedrock_auto_login, kept_when: true,
    ),
    // Choices made host by host.
    setting!(
        "ssh-extension-by-host", Group::PerHost, Kind::Question,
        "settings-warpify-remembered-hosts",
        SshSettings, extension_by_host,
        state: |value: &std::collections::HashMap<String, String>| count_of_hosts(value.len()),
        restored: |_: &std::collections::HashMap<String, String>| Default::default(),
    ),
    setting!(
        "cli-agent-plugin-install", Group::PerHost, Kind::Notice,
        "settings-remembered-cli-agent-plugin-install",
        AISettings, plugin_install_chip_dismissed_map,
        state: |value: &std::collections::HashMap<String, bool>| count_of_hosts(value.len()),
        restored: |_: &std::collections::HashMap<String, bool>| Default::default(),
    ),
    setting!(
        "cli-agent-plugin-update", Group::PerHost, Kind::Notice,
        "settings-remembered-cli-agent-plugin-update",
        AISettings, plugin_update_chip_dismissed_for_version_map,
        state: |value: &std::collections::HashMap<String, String>| count_of_hosts(value.len()),
        restored: |_: &std::collections::HashMap<String, String>| Default::default(),
    ),
    // Banners and tips.
    switch!(
        "terminal-help-block", Group::BannersAndTips, Kind::Notice,
        "settings-features-show-help-block-in-new-sessions",
        TerminalSettings, show_terminal_zero_state_block, kept_when: false,
    ),
    switch!(
        "agent-shortcut-hints", Group::BannersAndTips, Kind::Notice,
        "settings-ai-show-agent-zero-state-hints",
        InputSettings, show_agent_zero_state_hints, kept_when: false,
    ),
    switch!(
        "use-agent-footer", Group::BannersAndTips, Kind::Notice,
        "settings-ai-show-use-agent-footer",
        AISettings, should_render_use_agent_footer_for_user_commands, kept_when: false,
    ),
    switch!(
        "suggested-rules", Group::BannersAndTips, Kind::Notice,
        "settings-ai-suggested-rules-label",
        AISettings, rule_suggestions_enabled_internal, kept_when: false,
    ),
    switch!(
        "suggested-code-banners", Group::BannersAndTips, Kind::Notice,
        "settings-ai-suggested-code-banners-label",
        AISettings, code_suggestions_enabled_internal, kept_when: false,
    ),
    private_key!(
        "osc52-blocked-banner",
        Group::BannersAndTips,
        Kind::Notice,
        "settings-remembered-osc52-blocked-banner",
        crate::terminal::view::OSC52_CLIPBOARD_BANNER_SUPPRESSED_KEY,
    ),
    private_key!(
        "ssh-completions-banner",
        Group::BannersAndTips,
        Kind::Notice,
        "settings-remembered-ssh-completions-banner",
        crate::terminal::view::CONTROL_MASTER_BANNER_SUPPRESSED_KEY,
    ),
    banner!(
        "default-shell-banner",
        "settings-remembered-default-shell-banner",
        GeneralSettings,
        user_default_shell_unsupported_banner_state,
    ),
    banner!(
        "vim-keybindings-banner",
        "settings-remembered-vim-keybindings-banner",
        VimBannerSettings,
        vim_keybindings_banner_state,
    ),
    RememberedChoice {
        id: "emacs-bindings-banner",
        group: Group::BannersAndTips,
        kind: Kind::Notice,
        label: |_| crate::t!("settings-remembered-emacs-bindings-banner"),
        // The banner is Linux's alone.
        state: |app| {
            if !cfg!(target_os = "linux") {
                return State::Absent;
            }
            State::kept_if(
                *EmacsBindingsSettings::as_ref(app)
                    .emacs_bindings_banner_state
                    .value()
                    == BannerState::Dismissed,
            )
        },
        restore: |app| {
            EmacsBindingsSettings::handle(app).update(app, |settings, ctx| {
                report_if_error!(
                    settings
                        .emacs_bindings_banner_state
                        .set_value(BannerState::NotDismissed, ctx)
                );
            });
        },
        watch: watch_model::<EmacsBindingsSettings>,
    },
    switch!(
        "open-markdown-banner", Group::BannersAndTips, Kind::Notice,
        "settings-remembered-open-markdown-banner",
        GeneralSettings, open_in_warp_banner_dismissed_for_markdown, kept_when: true,
    ),
    switch!(
        "open-code-banner", Group::BannersAndTips, Kind::Notice,
        "settings-remembered-open-code-banner",
        GeneralSettings, open_in_warp_banner_dismissed_for_code_and_text, kept_when: true,
    ),
    switch!(
        "aws-bedrock-login-banner", Group::BannersAndTips, Kind::Notice,
        "settings-remembered-aws-bedrock-login-banner",
        AISettings, aws_bedrock_login_banner_dismissed, kept_when: true,
    ),
    switch!(
        "voice-input-introduction", Group::BannersAndTips, Kind::Notice,
        "settings-remembered-voice-input-introduction",
        AISettings, dismissed_voice_input_new_feature_popup, kept_when: true,
    ),
    switch!(
        "code-tools-introduction", Group::BannersAndTips, Kind::Notice,
        "settings-remembered-code-tools-introduction",
        CodeSettings, dismissed_code_toolbelt_new_feature_popup, kept_when: true,
    ),
    switch!(
        "welcome-tips", Group::BannersAndTips, Kind::Notice,
        "settings-remembered-welcome-tips",
        GeneralSettings, welcome_tips_skipped_or_completed, kept_when: true,
    ),
    setting!(
        "notifications-introduction", Group::BannersAndTips, Kind::Notice,
        "settings-remembered-notifications-introduction",
        SessionSettings, notifications,
        state: |value: &crate::terminal::session_settings::NotificationsSettings| {
            State::kept_if(value.mode == NotificationsMode::Dismissed)
        },
        restored: |value: &crate::terminal::session_settings::NotificationsSettings| {
            crate::terminal::session_settings::NotificationsSettings {
                mode: NotificationsMode::Unset,
                ..value.clone()
            }
        },
    ),
    RememberedChoice {
        id: "permission-setup",
        group: Group::BannersAndTips,
        kind: Kind::Notice,
        label: |_| crate::t!("settings-remembered-permission-setup"),
        // The dialog is macOS's alone.
        state: |app| {
            if !crate::permission_setup::is_supported() {
                return State::Absent;
            }
            State::kept_if(crate::permission_setup::was_closed(app))
        },
        restore: |app| crate::permission_setup::open_by_itself_again(app),
        watch: watch_nothing,
    },
];

/// Forgets every choice of `entries` that is remembered, and returns how many were.
pub fn restore_all<'a>(
    entries: impl IntoIterator<Item = &'a RememberedChoice>,
    app: &mut AppContext,
) -> usize {
    let mut restored = 0;
    for entry in entries {
        if (entry.state)(app).is_kept() {
            (entry.restore)(app);
            restored += 1;
        }
    }
    restored
}

#[cfg(test)]
#[path = "zap_ng_remembered_choices_tests.rs"]
mod tests;
