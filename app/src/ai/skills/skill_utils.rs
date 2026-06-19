// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

//! Utility functions for working with skills.

use std::collections::hash_map::Entry;
use std::collections::HashMap;

use ai::skills::{
    provider_parent_directory_for_skills_root, provider_rank, ParsedSkill, SkillProvider,
};
use warp_core::ui::appearance::Appearance;
use warp_core::ui::theme::color::internal_colors;
use warp_core::ui::Icon;
use warp_util::local_or_remote_path::LocalOrRemotePath;
use warpui::prelude::MouseStateHandle;
use warpui::{AppContext, Element, EventContext, SingletonEntity};

use super::{SkillDescriptor, SkillManager};
use crate::ai::blocklist::view_util::render_provider_icon_button;

/// Inserts a skill descriptor into the deduplication map, keyed by **name and owning directory** (ZapNG's
/// rule, broader than Warp's same-content one). When the key is taken:
///
/// 1. the provider ranked higher in [`SKILL_PROVIDER_DEFINITIONS`] wins (index 0 = highest priority);
/// 2. at the same rank, the shorter reference wins, as a stable tiebreak.
///
/// This covers `npx skills` linking one skill under `~/.agents/skills/`, `~/.warp/skills/`,
/// `~/.claude/skills/`, and the same name with different content under different providers (the higher
/// provider wins); the same name in different directories is kept once per directory.
#[cfg_attr(not(feature = "local_fs"), allow(dead_code))]
fn try_insert_skill(
    dedup_map: &mut HashMap<(String, LocalOrRemotePath), SkillDescriptor>,
    descriptor: SkillDescriptor,
    dir_path: &LocalOrRemotePath,
) {
    match dedup_map.entry((descriptor.name.clone(), dir_path.clone())) {
        Entry::Vacant(e) => {
            e.insert(descriptor);
        }
        Entry::Occupied(mut e) => {
            let new_rank = provider_rank(descriptor.provider);
            let existing_rank = provider_rank(e.get().provider);
            if new_rank < existing_rank
                || (new_rank == existing_rank
                    && skill_reference_key(&descriptor.reference).len()
                        < skill_reference_key(&e.get().reference).len())
            {
                e.insert(descriptor);
            }
        }
    }
}

/// A sort key for a [`SkillReference`](ai::skills::SkillReference): the display path of a file-backed skill, the
/// id of a bundled one (an id holds no path separator, so the two never collide).
fn skill_reference_key(reference: &ai::skills::SkillReference) -> String {
    match reference {
        ai::skills::SkillReference::Path(p) => p.display_path(),
        ai::skills::SkillReference::BundledSkillId(id) => id.clone(),
    }
}

/// Accumulates file-backed skills from one or more catalogs and keeps the best
/// representative for each name within each owning directory.
#[derive(Default)]
#[cfg_attr(not(feature = "local_fs"), allow(dead_code))]
pub(crate) struct SkillDeduplicator {
    dedup_map: HashMap<(String, LocalOrRemotePath), SkillDescriptor>,
}

#[cfg_attr(not(feature = "local_fs"), allow(dead_code))]
impl SkillDeduplicator {
    pub(crate) fn insert(&mut self, dir_path: &LocalOrRemotePath, skill: &ParsedSkill) {
        try_insert_skill(
            &mut self.dedup_map,
            SkillDescriptor::from(skill.clone()),
            dir_path,
        );
    }

    pub(crate) fn extend_paths(
        &mut self,
        skill_paths: &[(LocalOrRemotePath, LocalOrRemotePath)],
        skills_by_path: &HashMap<LocalOrRemotePath, ParsedSkill>,
    ) {
        for (dir_path, path) in skill_paths {
            if let Some(skill) = skills_by_path.get(path) {
                self.insert(dir_path, skill);
            }
        }
    }

    /// The kept skills, sorted by name and reference: the list goes into the system prompt, and a stable order
    /// keeps the providers' prompt caches valid from one turn to the next.
    pub(crate) fn into_descriptors(self) -> Vec<SkillDescriptor> {
        let mut out: Vec<SkillDescriptor> = self.dedup_map.into_values().collect();
        out.sort_by(|a, b| {
            a.name.cmp(&b.name).then_with(|| {
                skill_reference_key(&a.reference).cmp(&skill_reference_key(&b.reference))
            })
        });
        out
    }
}

/// Deduplicates the skills of one indexed catalog by [`SkillDeduplicator`]'s rule.
///
/// Each element of `skill_paths` is a `(dir_path, skill_file_path)` tuple where
/// `dir_path` is the directory that owns the skill.
#[cfg(test)]
pub(crate) fn unique_skills(
    skill_paths: &[(LocalOrRemotePath, LocalOrRemotePath)],
    skills_by_path: &HashMap<LocalOrRemotePath, ParsedSkill>,
) -> Vec<SkillDescriptor> {
    let mut deduplicator = SkillDeduplicator::default();
    deduplicator.extend_paths(skill_paths, skills_by_path);
    deduplicator.into_descriptors()
}

/// 列出当前 working directory 适用的全部 skills。
///
/// **设计说明**:旧版 `list_skills_if_changed` 在云端协议下做差量发送(对比上轮已发的
/// `conversation.latest_skills()`,未变化时返回 `None`)以节省上行 token —— warp 后端
/// 维护会话状态,首轮收到后保留即可。项目去云端后,BYOP 走 OpenAI/Anthropic 等无状态
/// `/chat/completions`,system prompt 每轮在客户端完整重渲染,数据必须每轮都送达,
/// 否则第二轮起 system prompt 里 skills section 会消失。
/// 因此简化为每轮全量返回。
pub fn list_skills(
    working_directory: Option<&LocalOrRemotePath>,
    app: &AppContext,
) -> Vec<SkillDescriptor> {
    SkillManager::as_ref(app).get_skills_for_working_directory(working_directory, app)
}

/// Renders an 'open skill' button for blocklist AI actions and the code diff view.
pub fn render_skill_button<F>(
    button_label: &str,
    button_handle: MouseStateHandle,
    appearance: &Appearance,
    skill_provider: SkillProvider,
    icon_override: Option<Icon>,
    on_click: F,
) -> Box<dyn Element>
where
    F: FnMut(&mut EventContext) + 'static,
{
    let theme = appearance.theme();
    let logo_fill = internal_colors::fg_overlay_6(theme);

    let icon = icon_override.unwrap_or_else(|| skill_provider.icon());

    let color = if icon_override.is_some() {
        logo_fill
    } else {
        skill_provider.icon_fill(logo_fill)
    };

    render_provider_icon_button(
        button_label,
        button_handle,
        appearance,
        icon,
        color,
        on_click,
    )
}

/// Returns a branded icon override for well-known skill names.
pub fn icon_override_for_skill_name(name: &str) -> Option<Icon> {
    match name {
        "stripe-projects-cli" => Some(Icon::StripeLogo),
        _ => None,
    }
}

pub fn skill_path_from_location(location: &LocalOrRemotePath) -> Option<LocalOrRemotePath> {
    let mut current = Some(location.clone());
    while let Some(candidate_skill_dir) = current {
        if candidate_skill_dir
            .parent()
            .and_then(|provider_dir| provider_parent_directory_for_skills_root(&provider_dir))
            .is_some()
        {
            return Some(candidate_skill_dir.join("SKILL.md"));
        }
        current = candidate_skill_dir.parent();
    }
    None
}

#[cfg(test)]
#[path = "skill_utils_tests.rs"]
mod tests;
