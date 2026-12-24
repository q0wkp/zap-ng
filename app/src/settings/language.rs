// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG; read the language from the text of the settings file for what is shown before the settings are opened.

//! 用户界面语言设置(persisted via settings.toml,启动时应用到 i18n loader)。
//!
//! 当前支持英文、简体中文、日语与俄语。新增语言只需:
//!   1. `Language` 加 variant
//!   2. `app/i18n/<locale>/warp.ftl` 新建翻译文件
//!   3. `Display` + `to_locale_str` 加 case
//!
//! 切换在重启后完全生效(已渲染 UI 文本不会自动重排,需要 view 重建)。
//! 设置页 dropdown 应附"重启 ZapNG 后完全生效"提示。

use ::settings::macros::define_settings_group;
use ::settings::{SupportedPlatforms, SyncToCloud};
use enum_iterator::Sequence;
use serde::{Deserialize, Serialize};

#[derive(
    Default,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    Sequence,
    schemars::JsonSchema,
    settings_value::SettingsValue,
)]
#[schemars(
    description = "The language used in ZapNG's user interface.",
    rename_all = "snake_case"
)]
pub enum Language {
    /// 跟随系统语言;若系统 locale 非已支持语言,fallback 到英文。
    #[default]
    #[schemars(description = "System default")]
    System,
    #[schemars(description = "English")]
    English,
    #[schemars(description = "Simplified Chinese")]
    SimplifiedChinese,
    #[schemars(description = "Japanese")]
    Japanese,
    #[schemars(description = "Russian")]
    Russian,
}

impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = match self {
            Language::System => "System default",
            Language::English => "English",
            Language::SimplifiedChinese => "简体中文",
            Language::Japanese => "日本語",
            Language::Russian => "Русский",
        };
        write!(f, "{value}")
    }
}

impl Language {
    /// 转 BCP-47 locale 字符串,`System` 返回 `None` 表示走系统检测。
    pub fn to_locale_str(self) -> Option<&'static str> {
        match self {
            Language::System => None,
            Language::English => Some("en"),
            Language::SimplifiedChinese => Some("zh-CN"),
            Language::Japanese => Some("ja"),
            Language::Russian => Some("ru"),
        }
    }
}

define_settings_group!(LanguageSettings, settings: [
    language: LanguageState {
        type: Language,
        default: Language::System,
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Never,
        surface: settings::SettingSurfaces::GUI,
        private: false,
        storage_key: "Language",
        toml_path: "appearance.language",
        description: "The language used in ZapNG's user interface. Falls back to English when the chosen language is not fully translated.",
    },
    // The dialog that says, after the language was changed, that a restart is needed. Its
    // "Don't show again" box turns it off; the note under the language setting stays.
    show_restart_notice: ShowLanguageRestartNotice {
        type: bool,
        default: true,
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Never,
        surface: settings::SettingSurfaces::GUI,
        private: false,
        toml_path: "appearance.language_restart_notice",
        description: "Whether a dialog says, after the language was changed, that ZapNG needs a restart for the change to take full effect.",
    },
]);

/// The language the settings files ask for, read from their text: for what is shown before the
/// settings are opened. `None` where it follows the system or can't be read.
pub fn language_in_settings_file() -> Option<&'static str> {
    [
        super::zap_ng_file::zap_ng_settings_file_path(),
        // Where it was before ZapNG had a file of its own, which may not be converted yet.
        super::user_preferences_toml_file_path(),
    ]
    .iter()
    .find_map(|path| language_in(&std::fs::read_to_string(path).ok()?))
}

fn language_in(settings: &str) -> Option<&'static str> {
    use settings_value::SettingsValue as _;

    let settings: toml::Table = settings.parse().ok()?;
    let language = settings.get("appearance")?.get("language")?;
    Language::from_file_value(&serde_json::to_value(language).ok()?)?.to_locale_str()
}

/// The language ZapNG started with: what is on screen was built in it, so a language chosen
/// since then is fully shown only after a restart.
static LANGUAGE_AT_START: std::sync::OnceLock<Language> = std::sync::OnceLock::new();

/// Notes the language setting as it is when ZapNG starts. Only the first call counts.
pub fn note_language_at_start(language: Language) {
    let _ = LANGUAGE_AT_START.set(language);
}

/// The language setting as it was when ZapNG started; `None` before the settings were read.
pub fn language_at_start() -> Option<Language> {
    LANGUAGE_AT_START.get().copied()
}

/// Whether the language `chosen` now still waits for a restart: it is not the one ZapNG
/// started with. Choosing that one again leaves nothing to wait for.
pub fn restart_pending(at_start: Option<Language>, chosen: Language) -> bool {
    at_start.is_some_and(|at_start| at_start != chosen)
}

#[cfg(test)]
#[path = "language_tests.rs"]
mod tests;
