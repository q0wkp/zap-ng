// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::path::PathBuf;

use super::*;
use crate::manifest::Manifest;

fn plugin(id: &str, extra: &str, origin: Origin) -> Plugin {
    Plugin {
        manifest: Manifest::parse(&format!(
            "id = \"{id}\"\nname = \"{id}\"\nversion = \"1\"\napi = \"0.1\"\n{extra}"
        ))
        .unwrap(),
        dir: PathBuf::from(id),
        origin,
    }
}

fn ids(plugins: &[Plugin]) -> Vec<&str> {
    plugins
        .iter()
        .map(|plugin| plugin.manifest.id.as_str())
        .collect()
}

#[test]
fn a_plugin_comes_after_what_it_requires() {
    let (ordered, skipped) = load_order(
        vec![
            plugin("script", "requires = [\"runtime:python\"]\n", Origin::User),
            plugin(
                "python",
                "provides = [\"runtime:python\"]\nrequires = [\"base\"]\n",
                Origin::User,
            ),
            plugin("base", "provides = [\"base\"]\n", Origin::User),
        ],
        &HashMap::new(),
    );
    assert_eq!(ids(&ordered), ["base", "python", "script"]);
    assert_eq!(skipped, []);
}

#[test]
fn plugins_that_cannot_load_are_skipped_with_the_reason() {
    let enabled = HashMap::from([("off".to_owned(), false), ("opt-in".to_owned(), true)]);
    let (ordered, skipped) = load_order(
        vec![
            plugin(
                "importer",
                "[capabilities]\nsecrets = true\n",
                Origin::Bundled,
            ),
            plugin("off", "", Origin::User),
            plugin("opt-in", "enabled_by_default = false\n", Origin::User),
            plugin("opt-out", "enabled_by_default = false\n", Origin::User),
            plugin(
                "greedy",
                "[capabilities]\nread = [\".ssh\"]\n",
                Origin::User,
            ),
            plugin("script", "requires = [\"runtime:python\"]\n", Origin::User),
            plugin("importer", "", Origin::User),
            // What a disabled plugin provides is not there for others.
            plugin("needs-off", "requires = [\"x\"]\n", Origin::User),
        ],
        &enabled,
    );
    assert_eq!(ids(&ordered), ["importer", "opt-in"]);
    assert_eq!(ordered[0].origin, Origin::Bundled);
    let reasons: Vec<(&str, SkipReason)> = skipped
        .iter()
        .map(|skipped| (skipped.id.as_str(), skipped.reason.clone()))
        .collect();
    assert_eq!(
        reasons,
        [
            ("off", SkipReason::Disabled),
            ("opt-out", SkipReason::Disabled),
            ("greedy", SkipReason::AsksForCapabilities),
            ("importer", SkipReason::SameId),
            (
                "script",
                SkipReason::Missing(vec!["runtime:python".to_owned()])
            ),
            ("needs-off", SkipReason::Missing(vec!["x".to_owned()])),
        ]
    );
    assert_eq!(
        reasons[4].1.to_string(),
        "no enabled plugin provides runtime:python"
    );
}
