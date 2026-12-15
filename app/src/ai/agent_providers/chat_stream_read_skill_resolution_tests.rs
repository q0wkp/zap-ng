// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::path::PathBuf;

use ai::skills::{SkillProvider, SkillReference, SkillScope};
use api::message::tool_call::read_skill::SkillReference as ApiSkillReference;

use super::*;

fn listed(name: &str, reference: SkillReference) -> SkillDescriptor {
    SkillDescriptor {
        reference,
        name: name.to_owned(),
        description: String::new(),
        scope: SkillScope::Project,
        provider: SkillProvider::Agents,
        icon_override: None,
    }
}

fn read_skill(reference: &str) -> api::message::tool_call::Tool {
    api::message::tool_call::Tool::ReadSkill(api::message::tool_call::ReadSkill {
        skill_reference: Some(ApiSkillReference::SkillPath(reference.to_owned())),
        name: String::new(),
    })
}

fn resolved_reference(tool: api::message::tool_call::Tool) -> Option<ApiSkillReference> {
    match tool {
        api::message::tool_call::Tool::ReadSkill(read_skill) => read_skill.skill_reference,
        other => panic!("not a read_skill call: {other:?}"),
    }
}

/// A name resolves to the listed skill's own file, never to another SKILL.md of that name.
#[test]
fn a_listed_name_resolves_to_its_listed_path() {
    let skills = vec![
        listed(
            "deploy",
            SkillReference::Path(warp_util::local_or_remote_path::LocalOrRemotePath::Local(
                PathBuf::from("/repo/.agents/skills/deploy/SKILL.md"),
            )),
        ),
        listed(
            "bundled",
            SkillReference::BundledSkillId("zap-bundled".to_owned()),
        ),
    ];
    assert_eq!(
        resolved_reference(resolve_read_skill(read_skill("deploy"), &skills).unwrap()),
        Some(ApiSkillReference::SkillPath(
            "/repo/.agents/skills/deploy/SKILL.md".to_owned()
        ))
    );
    assert_eq!(
        resolved_reference(resolve_read_skill(read_skill("Deploy"), &skills).unwrap()),
        Some(ApiSkillReference::SkillPath(
            "/repo/.agents/skills/deploy/SKILL.md".to_owned()
        ))
    );
    assert_eq!(
        resolved_reference(
            resolve_read_skill(read_skill("/repo/.agents/skills/deploy/SKILL.md"), &skills)
                .unwrap()
        ),
        Some(ApiSkillReference::SkillPath(
            "/repo/.agents/skills/deploy/SKILL.md".to_owned()
        ))
    );
    assert_eq!(
        resolved_reference(resolve_read_skill(read_skill("bundled"), &skills).unwrap()),
        Some(ApiSkillReference::BundledSkillId("zap-bundled".to_owned()))
    );
}

/// A name or a path that was not listed this turn is refused, and the error names the
/// skills that are available.
#[test]
fn an_unlisted_skill_is_refused() {
    let skills = vec![listed(
        "deploy",
        SkillReference::Path(warp_util::local_or_remote_path::LocalOrRemotePath::Local(
            PathBuf::from("/repo/.agents/skills/deploy/SKILL.md"),
        )),
    )];
    for requested in ["other", "/elsewhere/.agents/skills/deploy/SKILL.md"] {
        let error = resolve_read_skill(read_skill(requested), &skills).unwrap_err();
        assert!(error.to_string().contains("[deploy]"), "{error}");
    }
    assert!(resolve_read_skill(read_skill("deploy"), &[]).is_err());
}
