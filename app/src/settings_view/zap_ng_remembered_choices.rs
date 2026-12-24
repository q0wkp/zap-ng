// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What ZapNG remembers of the user's "don't ask again", "don't show again" and "always allow":
//! one table, [`ALL`], that the settings page "Confirmations & tips" lists.
//!
//! Restoring an entry brings the question itself back, on its next occasion: never a state that
//! the user can only leave by finding another setting. What silences the same question a second
//! time (a banner closed for good behind a permission, a general setting behind a host's) is
//! restored by the same entry.
//!
//! An entry reads and writes the value the rest of ZapNG reads (a setting, a key of the private
//! store, an execution profile), never a copy of it. A new remembered choice is one more entry
//! of the table: a setting takes one line with [`setting!`], anything else a
//! [`RememberedChoice`] written out.

use std::collections::{BTreeSet, HashMap};

use cloud_object_models::{
    AIExecutionProfile, ActionPermission, AskUserQuestionPermission, WriteToPtyPermission,
};
use settings::Setting as _;
use warp_core::ui::icons::Icon;
use warp_core::user_preferences::GetUserPreferences as _;
use warp_errors::report_if_error;
use warpui::{AppContext, Entity, SingletonEntity, ViewContext};

use super::zap_ng_remembered_choices_page::RememberedChoicesPageView;
use crate::ai::execution_profiles::profiles::AIExecutionProfilesModel;
use crate::banner::BannerState;
use crate::global_resource_handles::GlobalResourceHandlesProvider;
use crate::resource_center::reset_tips_and_write_to_user_defaults;
use crate::settings::language::LanguageSettings;
use crate::settings::zap_import::{ZapImportSettings, ZapImportSyncedGist};
use crate::settings::{
    AISettings, CodeSettings, EmacsBindingsSettings, InputSettings, SshExtensionChoice,
    SshSettings, VimBannerSettings,
};
use crate::terminal::cli_agent::CLIAgent;
use crate::terminal::general_settings::GeneralSettings;
use crate::terminal::session_settings::{
    NotificationsMode, NotificationsSettings, SessionSettings,
};
use crate::terminal::settings::{Osc52ClipboardAccess, TerminalSettings};
use crate::terminal::view::{
    ALIAS_EXPANSION_BANNER_SEEN_KEY, CONTROL_MASTER_BANNER_SUPPRESSED_KEY,
    OSC52_CLIPBOARD_BANNER_SUPPRESSED_KEY, private_flag_is_set,
};
use crate::terminal::warpify::settings::{SshExtensionInstallMode, WarpifySettings};
use crate::workspace::OneTimeModalModel;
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

/// One line of an entry that keeps a choice for each host.
pub struct Line {
    key: LineKey,
    /// The CLI agent the choice is about, in an entry that keeps one for each agent too.
    pub agent: Option<(Option<Icon>, String)>,
    /// The host, as a person knows it.
    pub name: String,
    /// What was chosen, where it can be one thing or another.
    pub choice: Option<String>,
}

/// What a line's choice is kept under. It has no `Debug`, so that no host's name gets into the
/// log through it.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum LineKey {
    /// A key of the entry's map.
    Kept(String),
    /// What is done with every host that has no choice of its own.
    OtherHosts,
    /// Warp's SSH extension is used wherever a host has it.
    WarpExtensionFirst,
}

/// The lines of an entry that keeps a choice for each host, and what forgets one of them.
pub struct PerHost {
    pub lines: fn(&AppContext) -> Vec<Line>,
    restore: fn(&LineKey, &mut AppContext),
}

impl PerHost {
    pub fn restore(&self, line: &Line, app: &mut AppContext) {
        (self.restore)(&line.key, app);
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
    /// For an entry that keeps a choice for each host.
    pub per_host: Option<PerHost>,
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
            per_host: None,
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
            state: |app| State::kept_if(private_flag_is_set($key, app)),
            restore: |app| clear_private_key(app, $key),
            per_host: None,
            watch: watch_nothing,
        }
    };
}

fn clear_private_key(app: &AppContext, key: &str) {
    if let Err(error) = app.private_user_preferences().remove_value(key) {
        log::warn!("Can't remove {key} from the private store: {error}");
    }
}

/// What an entry that keeps `lines` holds: for how many hosts, or where it holds only what is
/// done with all of them, what that is.
fn state_of_lines(lines: &[Line]) -> State {
    let hosts: BTreeSet<&str> = lines
        .iter()
        .filter(|line| matches!(line.key, LineKey::Kept(_)))
        .map(|line| line.name.as_str())
        .collect();
    match (lines.first(), hosts.len()) {
        (None, _) => State::Open,
        (Some(line), 0) => State::Kept(line.choice.clone()),
        (Some(_), count) => State::Kept(Some(crate::t!(
            "settings-remembered-count-hosts",
            count = count
        ))),
    }
}

// The SSH extension: what was remembered for a host comes first, then the general settings,
// each of which can keep the question from being asked.

fn ssh_extension_lines(app: &AppContext) -> Vec<Line> {
    let ssh = SshSettings::as_ref(app);
    let mut by_host: Vec<_> = ssh.extension_by_host.value().iter().collect();
    by_host.sort();
    let mut lines: Vec<Line> = by_host
        .into_iter()
        .map(|(host, choice)| Line {
            key: LineKey::Kept(host.clone()),
            agent: None,
            name: host.clone(),
            choice: Some(match SshExtensionChoice::parse(choice) {
                Some(SshExtensionChoice::ZapNg) => {
                    crate::t!("settings-warpify-remembered-zap-ng")
                }
                Some(SshExtensionChoice::Warp) => crate::t!("settings-warpify-remembered-warp"),
                Some(SshExtensionChoice::None) => crate::t!("settings-warpify-remembered-none"),
                None => choice.clone(),
            }),
        })
        .collect();
    let mode = *WarpifySettings::as_ref(app)
        .ssh_extension_install_mode
        .value();
    if mode != SshExtensionInstallMode::AlwaysAsk {
        lines.push(Line {
            key: LineKey::OtherHosts,
            agent: None,
            name: crate::t!("settings-remembered-other-hosts"),
            choice: Some(mode.display_name()),
        });
    }
    if *ssh.prefer_official_extension {
        lines.push(Line {
            key: LineKey::WarpExtensionFirst,
            agent: None,
            name: crate::t!("settings-features-prefer-official-ssh-extension"),
            choice: None,
        });
    }
    lines
}

fn restore_ssh_extension(line: &LineKey, app: &mut AppContext) {
    match line {
        LineKey::Kept(host) => SshSettings::handle(app).update(app, |settings, ctx| {
            settings.remember_extension_choice(host, None, ctx);
        }),
        LineKey::OtherHosts => WarpifySettings::handle(app).update(app, |settings, ctx| {
            report_if_error!(
                settings
                    .ssh_extension_install_mode
                    .set_value(SshExtensionInstallMode::AlwaysAsk, ctx)
            );
        }),
        LineKey::WarpExtensionFirst => SshSettings::handle(app).update(app, |settings, ctx| {
            report_if_error!(settings.prefer_official_extension.set_value(false, ctx));
        }),
    }
}

// The hints about a CLI agent's plugin are closed for one agent on one host.

/// A line for each `<agent>` (on this computer) or `<agent>@<host>` that is a key of `kept`,
/// with the choice beside it. This computer comes first.
fn plugin_hint_lines<'a>(kept: impl Iterator<Item = (&'a String, Option<String>)>) -> Vec<Line> {
    let mut kept: Vec<_> = kept
        .map(|(key, choice)| {
            // A host may hold an `@` of its own (`user@host`), an agent's command does not.
            let (agent, host) = match key.split_once('@') {
                Some((agent, host)) => (agent, Some(host)),
                None => (key.as_str(), None),
            };
            (host, agent, key, choice)
        })
        .collect();
    kept.sort();
    kept.into_iter()
        .map(|(host, agent, key, choice)| Line {
            key: LineKey::Kept(key.clone()),
            agent: Some(
                enum_iterator::all::<CLIAgent>()
                    .find(|known| known.command_prefix() == agent)
                    .map(|known| (known.icon(), known.display_name().to_owned()))
                    .unwrap_or_else(|| (None, agent.to_owned())),
            ),
            name: host.map_or_else(
                || crate::t!("ssh-profiles-zmx-this-computer"),
                str::to_owned,
            ),
            choice,
        })
        .collect()
}

fn plugin_install_lines(app: &AppContext) -> Vec<Line> {
    plugin_hint_lines(
        AISettings::as_ref(app)
            .plugin_install_chip_dismissed_map
            .value()
            .iter()
            .filter(|(_, dismissed)| **dismissed)
            .map(|(key, _)| (key, None)),
    )
}

/// With the version whose update was turned down.
fn plugin_update_lines(app: &AppContext) -> Vec<Line> {
    plugin_hint_lines(
        AISettings::as_ref(app)
            .plugin_update_chip_dismissed_for_version_map
            .value()
            .iter()
            .filter(|(_, version)| !version.is_empty())
            .map(|(key, version)| (key, Some(version.clone()))),
    )
}

/// An entry kept as a map of [`AISettings`] from an agent and a host to a hint that was closed.
macro_rules! plugin_hint {
    ($id:literal, $label:literal, $field:ident, $lines:expr $(,)?) => {
        RememberedChoice {
            id: $id,
            group: Group::PerHost,
            kind: Kind::Notice,
            label: |_| crate::t!($label),
            state: |app| state_of_lines(&$lines(app)),
            restore: |app| {
                AISettings::handle(app).update(app, |settings, ctx| {
                    report_if_error!(settings.$field.set_value(HashMap::default(), ctx));
                });
            },
            per_host: Some(PerHost {
                lines: $lines,
                restore: |line, app| {
                    let LineKey::Kept(key) = line else {
                        return;
                    };
                    AISettings::handle(app).update(app, |settings, ctx| {
                        let mut kept = settings.$field.value().clone();
                        kept.remove(key);
                        report_if_error!(settings.$field.set_value(kept, ctx));
                    });
                },
            }),
            watch: watch_model::<AISettings>,
        }
    };
}

// The questions of the plugin that imports a Zap install are settings of its manifest, which
// the plugin settings list too.

const ZAP_IMPORT_PLUGIN: &str = "import-zap";

fn plugin_setting(key: &str) -> Option<crate::plugins::SettingInfo> {
    let (plugins, _) = crate::plugins::list();
    plugins
        .into_iter()
        // Turned off or not loaded, the plugin asks nothing whatever its settings say.
        .find(|plugin| {
            plugin.id == ZAP_IMPORT_PLUGIN && plugin.enabled && plugin.not_loaded.is_none()
        })?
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
            per_host: None,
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
            per_host: None,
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
    RememberedChoice {
        id: "osc52-clipboard-access",
        group: Group::Permissions,
        kind: Kind::Question,
        label: |_| crate::t!("settings-features-osc52-clipboard-access"),
        // While access is denied, the banner of a blocked access is what asks for it.
        state: |app| match TerminalSettings::as_ref(app).osc52_clipboard_access.value() {
            Osc52ClipboardAccess::Deny => {
                if private_flag_is_set(OSC52_CLIPBOARD_BANNER_SUPPRESSED_KEY, app) {
                    State::Kept(Some(crate::t!("settings-remembered-always-blocked")))
                } else {
                    State::Open
                }
            }
            Osc52ClipboardAccess::WriteOnly => {
                State::Kept(Some(crate::t!("settings-features-osc52-write-only")))
            }
            Osc52ClipboardAccess::ReadWrite => {
                State::Kept(Some(crate::t!("settings-features-osc52-read-write")))
            }
        },
        restore: |app| {
            clear_private_key(app, OSC52_CLIPBOARD_BANNER_SUPPRESSED_KEY);
            TerminalSettings::handle(app).update(app, |settings, ctx| {
                report_if_error!(
                    settings
                        .osc52_clipboard_access
                        .set_value(Osc52ClipboardAccess::Deny, ctx)
                );
            });
        },
        per_host: None,
        watch: watch_model::<TerminalSettings>,
    },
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
    RememberedChoice {
        id: "ssh-extension-by-host",
        group: Group::PerHost,
        kind: Kind::Question,
        label: |_| crate::t!("settings-remembered-ssh-extension"),
        state: |app| state_of_lines(&ssh_extension_lines(app)),
        restore: |app| {
            for line in ssh_extension_lines(app) {
                restore_ssh_extension(&line.key, app);
            }
        },
        per_host: Some(PerHost {
            lines: ssh_extension_lines,
            restore: restore_ssh_extension,
        }),
        watch: |ctx| {
            watch_model::<SshSettings>(ctx);
            watch_model::<WarpifySettings>(ctx);
        },
    },
    plugin_hint!(
        "cli-agent-plugin-install",
        "settings-remembered-cli-agent-plugin-install",
        plugin_install_chip_dismissed_map,
        plugin_install_lines,
    ),
    plugin_hint!(
        "cli-agent-plugin-update",
        "settings-remembered-cli-agent-plugin-update",
        plugin_update_chip_dismissed_for_version_map,
        plugin_update_lines,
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
        "ssh-completions-banner",
        Group::BannersAndTips,
        Kind::Notice,
        "settings-remembered-ssh-completions-banner",
        CONTROL_MASTER_BANNER_SUPPRESSED_KEY,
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
        per_host: None,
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
        per_host: None,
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

/// Starts the tutorials over: what teaches ZapNG once and then notes that it was seen. The
/// walkthrough of the features opens now, everything else on its next occasion.
///
/// Told apart from the entries of [`ALL`] by one question: does it teach ZapNG, or did the user
/// turn off something they knew?
pub fn reset_tutorials(app: &mut AppContext) {
    clear_private_key(app, ALIAS_EXPANSION_BANNER_SEEN_KEY);
    AISettings::handle(app).update(app, |settings, ctx| {
        // The offer to set a repository up for the agent, noted for each repository.
        report_if_error!(
            settings
                .agent_mode_setup_banner_shown_for_repo_paths
                .set_value(Vec::new(), ctx)
        );
        // The introduction of voice input shows the first times the agent is opened, as long as
        // it was not closed and voice input was not used.
        report_if_error!(
            settings
                .dismissed_voice_input_new_feature_popup
                .set_value(false, ctx)
        );
        report_if_error!(settings.entered_agent_mode_num_times.set_value(0, ctx));
        report_if_error!(
            settings
                .explicitly_interacted_with_voice
                .set_value(false, ctx)
        );
    });
    CodeSettings::handle(app).update(app, |settings, ctx| {
        report_if_error!(
            settings
                .dismissed_code_toolbelt_new_feature_popup
                .set_value(false, ctx)
        );
    });
    let welcome_tips = GlobalResourceHandlesProvider::as_ref(app)
        .get()
        .tips_completed
        .clone();
    welcome_tips.update(app, |tips, ctx| {
        reset_tips_and_write_to_user_defaults(tips, ctx);
        ctx.notify();
    });
    SessionSettings::handle(app).update(app, |settings, ctx| {
        // Only what closed the introduction: on or off is the user's own setting.
        if settings.notifications.mode == NotificationsMode::Dismissed {
            let unset = NotificationsSettings {
                mode: NotificationsMode::Unset,
                ..settings.notifications.value().clone()
            };
            report_if_error!(settings.notifications.set_value(unset, ctx));
        }
    });
    OneTimeModalModel::handle(app).update(app, |model, ctx| model.replay_hoa_onboarding(ctx));
}

#[cfg(test)]
#[path = "zap_ng_remembered_choices_tests.rs"]
mod tests;
