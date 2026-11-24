// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::{get_provider_for_path, home_skills_path, SkillProvider};

#[test]
fn zap_ng_home_skills_path_uses_zap_ng_home_path() {
    assert_eq!(
        home_skills_path(SkillProvider::ZapNG),
        zap_ng_core::paths::zap_ng_home_skills_dir()
    );
}

#[test]
fn zap_ng_home_skill_path_uses_zap_ng_provider() {
    let Some(zap_ng_home_skills_dir) = zap_ng_core::paths::zap_ng_home_skills_dir() else {
        eprintln!("Skipping test: home directory not available");
        return;
    };
    let path = zap_ng_home_skills_dir.join("my-skill").join("SKILL.md");

    assert_eq!(get_provider_for_path(&path), Some(SkillProvider::ZapNG));
}
