// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

//! Skill provider definitions and utilities.
//!
//! This module defines the supported skill providers (i.e. Agents, Claude, Codex, Warp) and their
//! associated skills directory paths. It provides utilities for looking up providers
//! from paths and vice versa.
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use dirs::home_dir;
use serde::{Deserialize, Serialize};
use strum_macros::{Display, EnumString, VariantNames};
use warp_core::ui::color::CLAUDE_ORANGE;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::Fill;
use warp_util::local_or_remote_path::LocalOrRemotePath;
use warp_util::standardized_path::StandardizedPath;

/// Represents a skill provider/origin (Agents, Claude, Codex, or Warp).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    Display,
    EnumString,
    VariantNames,
)]
pub enum SkillProvider {
    Warp,
    Agents,
    Claude,
    Codex,
    Cursor,
    Gemini,
    Copilot,
    Droid,
    Github,
    OpenCode,
}

/// Represents the scope of a skill.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    Default,
    Display,
    EnumString,
    VariantNames,
)]
pub enum SkillScope {
    /// Skills from a project directory (e.g., `./repo/.agents/skills`).
    #[default]
    Project,
    /// Bundled skills distributed with Warp.
    Bundled,
}

/// Definition of a skill provider including its directory path.
pub struct SkillProviderDefinition {
    pub provider: SkillProvider,
    /// Relative path from root (repo or home), constructed with platform-aware joining.
    pub skills_path: PathBuf,
}

impl SkillProvider {
    /// Returns the default icon for this provider.
    pub fn icon(&self) -> Icon {
        match self {
            SkillProvider::Claude => Icon::ClaudeLogo,
            SkillProvider::Codex => Icon::OpenAILogo,
            SkillProvider::Gemini => Icon::GeminiLogo,
            SkillProvider::Droid => Icon::DroidLogo,
            SkillProvider::OpenCode => Icon::OpenCodeLogo,
            SkillProvider::Warp
            | SkillProvider::Agents
            | SkillProvider::Cursor
            | SkillProvider::Copilot
            | SkillProvider::Github => Icon::WarpLogoLight,
        }
    }

    /// Returns the icon fill for this provider, using `fallback` for providers that
    /// don't require a specific color. Claude uses its branded salmon color instead.
    pub fn icon_fill(&self, fallback: Fill) -> Fill {
        match self {
            SkillProvider::Claude => Fill::Solid(CLAUDE_ORANGE),
            _ => fallback,
        }
    }
}

/// All provider definitions. Order determines precedence (first = highest priority).
pub static SKILL_PROVIDER_DEFINITIONS: LazyLock<Vec<SkillProviderDefinition>> =
    LazyLock::new(|| {
        vec![
            SkillProviderDefinition {
                provider: SkillProvider::Agents,
                skills_path: PathBuf::from(".agents").join("skills"),
            },
            SkillProviderDefinition {
                provider: SkillProvider::Warp,
                skills_path: PathBuf::from(".warp").join("skills"),
            },
            SkillProviderDefinition {
                provider: SkillProvider::Claude,
                skills_path: PathBuf::from(".claude").join("skills"),
            },
            SkillProviderDefinition {
                provider: SkillProvider::Codex,
                skills_path: PathBuf::from(".codex").join("skills"),
            },
            SkillProviderDefinition {
                provider: SkillProvider::Cursor,
                skills_path: PathBuf::from(".cursor").join("skills"),
            },
            SkillProviderDefinition {
                provider: SkillProvider::Gemini,
                skills_path: PathBuf::from(".gemini").join("skills"),
            },
            SkillProviderDefinition {
                provider: SkillProvider::Copilot,
                skills_path: PathBuf::from(".copilot").join("skills"),
            },
            SkillProviderDefinition {
                provider: SkillProvider::Droid,
                skills_path: PathBuf::from(".factory").join("skills"),
            },
            SkillProviderDefinition {
                provider: SkillProvider::Github,
                skills_path: PathBuf::from(".github").join("skills"),
            },
            SkillProviderDefinition {
                provider: SkillProvider::OpenCode,
                skills_path: PathBuf::from(".opencode").join("skills"),
            },
        ]
    });

/// Returns the precedence rank of a provider based on its position in [`SKILL_PROVIDER_DEFINITIONS`].
pub fn provider_rank(provider: SkillProvider) -> usize {
    SKILL_PROVIDER_DEFINITIONS
        .iter()
        .position(|def| def.provider == provider)
        // NOTE: Each SkillProvider should map to a unique SkillProviderDefinition
        // so we should never reach this path.
        .unwrap_or(usize::MAX)
}

pub fn home_skills_path(provider: SkillProvider) -> Option<PathBuf> {
    if provider == SkillProvider::Warp {
        return warp_core::paths::warp_home_skills_dir();
    }
    let definition = SKILL_PROVIDER_DEFINITIONS
        .iter()
        .find(|def| def.provider == provider)?;
    home_dir().map(|home_dir| home_dir.join(&definition.skills_path))
}

/// Returns the skill provider for a location, if it matches a known skill provider directory.
///
/// Local locations retain home-directory-aware matching. All other locations are
/// classified by provider-directory structure using their standardized path representation.
pub fn get_provider_for_path(path: &LocalOrRemotePath) -> Option<SkillProvider> {
    path.to_local_path()
        .and_then(get_home_provider_for_local_path)
        .or_else(|| get_provider_for_standardized_path(&path.path_component()))
}

fn get_home_provider_for_local_path(path: &Path) -> Option<SkillProvider> {
    SKILL_PROVIDER_DEFINITIONS
        .iter()
        .find(|definition| {
            home_skills_path(definition.provider)
                .into_iter()
                .any(|home_skills_path| path.starts_with(home_skills_path))
        })
        .map(|definition| definition.provider)
}

fn get_provider_for_standardized_path(path: &StandardizedPath) -> Option<SkillProvider> {
    SKILL_PROVIDER_DEFINITIONS
        .iter()
        .find(|definition| {
            path.ancestors().any(|ancestor| {
                ancestor
                    .to_local_path_lossy()
                    .ends_with(&definition.skills_path)
            })
        })
        .map(|definition| definition.provider)
}

#[cfg(test)]
#[path = "skill_provider_tests.rs"]
mod tests;
