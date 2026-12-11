// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::ai::agent_providers::system_prompt::ToolCalls;

fn form(source: &str) -> PromptConfigForm {
    PromptConfigForm::new(&PromptConfig::parse(source).unwrap()).unwrap()
}

#[test]
fn an_untouched_form_saves_nothing() {
    let form = form("");
    assert_eq!(form.to_config(), PromptConfig::default());
    assert!(form.sections().iter().all(|s| !form.is_changed(&s.name)));
    assert!(form.own_rules().is_empty());
    assert_eq!(form.builtin_rules().len(), 4);
}

#[test]
fn edits_are_saved_as_differences_and_reset_takes_them_back() {
    let mut form = form("");
    form.set_enabled("objectivity", false);
    form.set_text("tone_and_style", "Be brief.");
    form.set_when("code_style", When::Always);
    form.set_order("code_references", 50);

    assert!(form.is_changed("objectivity"));
    assert!(!form.is_changed("identity"));
    // Moved in front of the behaviour sections.
    let names: Vec<_> = form.sections().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        &names[..4],
        ["identity", "persona", "code_references", "url_safety"]
    );

    let config = form.to_config();
    assert_eq!(config.sections.len(), 4);
    let tone = config
        .sections
        .iter()
        .find(|s| s.name == "tone_and_style")
        .unwrap();
    assert_eq!(tone.text.as_deref(), Some("Be brief."));
    assert_eq!((tone.enabled, tone.order, tone.when), (None, None, None));

    // Setting a field back by hand also leaves nothing to save for it.
    form.set_enabled("objectivity", true);
    assert!(!form.is_changed("objectivity"));
    for name in ["tone_and_style", "code_style", "code_references"] {
        form.reset_section(name);
    }
    assert_eq!(form.to_config(), PromptConfig::default());
}

#[test]
fn sections_can_be_added_and_removed() {
    let mut form = form("");
    assert!(form.can_add_section("house_rules"));
    assert!(!form.can_add_section("House Rules"));
    assert!(!form.can_add_section("identity"));
    assert!(form.add_section("identity").is_err());
    assert!(form.add_section("bad name").is_err());

    form.add_section("house_rules").unwrap();
    form.set_text("house_rules", "No vendoring.");
    assert!(!form.is_builtin("house_rules"));
    assert!(form.is_changed("house_rules"));
    assert!(!form.can_add_section("house_rules"));

    let config = form.to_config();
    assert_eq!(config.sections.len(), 1);
    assert_eq!(config.sections[0].order, Some(NEW_SECTION_ORDER));
    // What is saved loads back as the same form.
    let reloaded = PromptConfigForm::new(&config).unwrap();
    assert_eq!(reloaded.resolved(), form.resolved());

    form.reset_section("house_rules");
    assert!(form.section("house_rules").is_none());
    assert_eq!(form.to_config(), PromptConfig::default());
}

#[test]
fn own_rules_keep_their_order_in_front_of_the_defaults() {
    let mut form = form("[[model]]\nid_contains = [\"qwen\"]\npersistence = true\n");
    form.add_rule(ModelRule {
        id_contains: parse_id_patterns("GLM, kimi  moonshot"),
        tool_calls: ToolCalls::Serial,
        ..Default::default()
    });
    assert_eq!(form.own_rules().len(), 2);
    assert_eq!(form.own_rules()[1].id_contains, ["glm", "kimi", "moonshot"]);
    assert_eq!(form.to_config().models, form.own_rules());

    // Only the user's rules can be removed.
    form.remove_rule(5);
    form.remove_rule(2);
    assert_eq!(form.own_rules().len(), 2);
    form.remove_rule(0);
    assert_eq!(form.own_rules().len(), 1);
    assert_eq!(form.own_rules()[0].tool_calls, ToolCalls::Serial);
    assert_eq!(form.builtin_rules().len(), 4);
}
