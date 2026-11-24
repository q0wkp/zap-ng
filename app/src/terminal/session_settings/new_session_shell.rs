// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: removed the WSL and MSYS2 shell options; renamed the Warp and Zap names to ZapNG.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use zap_ng_ui::platform::OperatingSystem;
use zap_ng_util::path::ShellFamily;

#[derive(
    Debug,
    Default,
    Clone,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    settings_value::SettingsValue,
)]
#[schemars(
    description = "Shell to use when opening new sessions.",
    rename_all = "snake_case"
)]
pub enum NewSessionShell {
    #[default]
    #[schemars(description = "Use the operating system's default shell.")]
    SystemDefault,
    #[schemars(description = "A shell executable path.")]
    Executable(String),
    #[schemars(description = "A custom shell command.")]
    Custom(String),
}

impl NewSessionShell {
    pub fn shell_family(&self) -> ShellFamily {
        let shell = match self {
            NewSessionShell::SystemDefault => return OperatingSystem::get().default_shell_family(),
            NewSessionShell::Executable(shell) => shell,
            NewSessionShell::Custom(shell) => shell,
        };

        let path = PathBuf::from(shell);
        if let Some(file_stem) = path
            .file_stem()
            .and_then(|s| s.to_str().map(|s| s.to_lowercase()))
        {
            if file_stem.contains("powershell") || file_stem.contains("pwsh") {
                return ShellFamily::PowerShell;
            }
        }
        ShellFamily::Posix
    }
}
