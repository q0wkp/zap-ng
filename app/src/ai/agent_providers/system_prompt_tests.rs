// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::collections::HashSet;

use minijinja::context;

use super::*;

fn env() -> Environment<'static> {
    let mut env = Environment::new();
    register(&mut env);
    env
}

fn default() -> &'static ResolvedConfig {
    PromptConfig::builtin()
}

fn traits(model: &str) -> ModelTraits {
    default().traits(model, AgentProviderApiType::OpenAi)
}

fn names(config: &ResolvedConfig, traits: &ModelTraits) -> Vec<String> {
    config
        .sections_for(traits)
        .map(|section| section.name.clone())
        .collect()
}

fn prompt(config: &ResolvedConfig, model: &str, api_type: AgentProviderApiType) -> String {
    config
        .assemble(
            &env(),
            &config.traits(model, api_type),
            &context! { model_id => model },
        )
        .unwrap()
}

fn over_default(source: &str) -> ResolvedConfig {
    PromptConfig::parse(source)
        .unwrap()
        .resolve(default())
        .unwrap()
}

const LEAN: ModelTraits = ModelTraits {
    tool_calls: ToolCalls::Parallel,
    persistence: false,
    response_channels: false,
    lean: true,
};

#[test]
fn default_sections_are_in_order_and_render() {
    let config = default();
    assert!(
        config
            .sections
            .windows(2)
            .all(|pair| (pair[0].order, &pair[0].name) < (pair[1].order, &pair[1].name))
    );
    let env = env();
    for section in &config.sections {
        assert!(section.enabled, "{}", section.name);
        let out = env
            .get_template(&template_name(&section.name))
            .and_then(|template| template.render(context! { model_id => "m1" }))
            .unwrap_or_else(|e| panic!("{}: {e}", section.name));
        assert!(!out.trim().is_empty(), "{}", section.name);
    }
}

#[test]
fn default_model_gets_the_full_prompt_with_parallel_tool_calls() {
    assert_eq!(
        names(default(), &traits("deepseek-chat")),
        [
            "identity",
            "persona",
            "url_safety",
            "tone_and_style",
            "objectivity",
            "proactiveness",
            "conventions",
            "code_style",
            "doing_tasks",
            "code_references",
            "tool_calls_parallel",
            "tools",
            "tool_shell",
            "tool_read",
            "tool_edit",
            "tool_glob",
            "tool_grep",
            "tool_long_running",
            "tool_ask",
            "tool_skill",
            "tool_documents",
            "tool_todo",
            "tool_host_memory",
            "tool_web_search",
            "tool_web_fetch",
            "tool_declined",
            "thinking_language",
        ]
    );
}

#[test]
fn model_rules_pick_the_traits() {
    let none = ModelTraits::default();
    let persistent = ModelTraits {
        persistence: true,
        ..none
    };
    let channels = ModelTraits {
        response_channels: true,
        ..persistent
    };
    let serial = ModelTraits {
        tool_calls: ToolCalls::Serial,
        ..none
    };
    for (model, want) in [
        ("claude-sonnet-4-5", none),
        ("gemini-2.5-pro", none),
        ("kimi-k2", none),
        ("deepseek-chat", none),
        ("", none),
        ("gpt-4o", persistent),
        ("o3-mini", persistent),
        ("openai/o1-preview", persistent),
        ("GPT-4-Turbo", persistent),
        ("gpt-5-codex", channels),
        ("openai/gpt-5", channels),
        ("trinity-v1", serial),
    ] {
        assert_eq!(traits(model), want, "{model}");
    }
}

#[test]
fn a_trait_only_adds_or_swaps_its_own_sections() {
    let set =
        |model: &str| -> HashSet<String> { names(default(), &traits(model)).into_iter().collect() };
    let changed = |model: &str| -> Vec<String> {
        let mut changed: Vec<String> = set(model)
            .symmetric_difference(&set("deepseek-chat"))
            .cloned()
            .collect();
        changed.sort();
        changed
    };
    assert_eq!(changed("gpt-4o"), ["persistence"]);
    assert_eq!(changed("gpt-5"), ["persistence", "response_channels"]);
    assert_eq!(
        changed("trinity-v1"),
        ["tool_calls_parallel", "tool_calls_serial"]
    );
}

#[test]
fn ollama_gets_the_lean_prompt_whatever_the_model() {
    for model in ["qwen2.5-coder", "gpt-oss:20b", "trinity-v1"] {
        assert_eq!(
            default().traits(model, AgentProviderApiType::Ollama),
            LEAN,
            "{model}"
        );
    }
    assert_eq!(
        names(default(), &LEAN),
        [
            "identity",
            "persona",
            "lean_style",
            "tool_names",
            "tools",
            "tool_shell",
            "tool_read",
            "tool_edit",
            "tool_glob",
            "tool_grep",
            "tool_long_running",
            "tool_ask",
            "tool_skill",
            "tool_documents",
            "tool_todo",
            "tool_host_memory",
            "tool_web_search",
            "tool_web_fetch",
            "tool_declined",
            "thinking_language",
        ]
    );
    let lean = prompt(default(), "qwen2.5-coder", AgentProviderApiType::Ollama);
    let full = prompt(default(), "qwen2.5-coder", AgentProviderApiType::OpenAi);
    assert!(lean.len() < full.len(), "{} vs {}", lean.len(), full.len());
}

#[test]
fn every_model_is_told_what_a_declined_action_means() {
    use crate::ai::agent_providers::tools::declined::DECLINED_BY_USER_RESULT;

    let status =
        serde_json::from_str::<serde_json::Value>(DECLINED_BY_USER_RESULT).unwrap()["status"]
            .as_str()
            .unwrap()
            .to_owned();
    for api_type in [AgentProviderApiType::OpenAi, AgentProviderApiType::Ollama] {
        let text = prompt(default(), "qwen2.5-coder", api_type);
        let section = text
            .split("\n\n")
            .find(|section| section.starts_with("Declined actions:"))
            .unwrap_or_else(|| panic!("{api_type:?}: {text}"));
        assert!(section.contains(&format!("`{status}`")), "{section}");
        assert!(
            section.contains("the user rejected or stopped"),
            "{section}"
        );
        assert!(section.contains("another route"), "{section}");
        assert!(section.contains("ask the user"), "{section}");
        let blocked = serde_json::from_str::<serde_json::Value>(
            crate::ai::blocklist::command_blacklist::BLOCKED_INPUT_TOOL_RESULT,
        )
        .unwrap()["status"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(section.contains(&format!("`{blocked}`")), "{section}");
        assert!(section.contains("cannot be approved"), "{section}");
    }
}

#[test]
fn assembly_is_deterministic_and_joined_by_blank_lines() {
    let first = prompt(default(), "claude-sonnet-4-5", AgentProviderApiType::OpenAi);
    assert_eq!(
        first,
        prompt(default(), "claude-sonnet-4-5", AgentProviderApiType::OpenAi)
    );
    assert!(
        first.starts_with("You are the AI coding agent inside ZapNG"),
        "{first}"
    );
    assert!(
        first.contains("\n\nYou are a coding agent powered by the claude-sonnet-4-5 model."),
        "{first}"
    );
    assert!(!first.contains("\n\n\n"), "{first}");
    assert_eq!(first, first.trim());
}

#[test]
fn only_the_model_id_changes_the_prompt_of_a_model_with_the_same_traits() {
    let a = prompt(default(), "deepseek-chat", AgentProviderApiType::OpenAi);
    let b = prompt(default(), "glm-4", AgentProviderApiType::OpenAi);
    assert_eq!(a.replace("deepseek-chat", "glm-4"), b);
}

#[test]
fn an_empty_configuration_resolves_to_the_default() {
    assert_eq!(&over_default(""), default());
}

#[test]
fn a_configuration_changes_only_the_fields_it_gives() {
    let config = over_default(
        r#"
[[section]]
name = "objectivity"
enabled = false

[[section]]
name = "code_style"
order = 150

[[section]]
name = "tone_and_style"
when = "always"
text = "Be brief."
"#,
    );
    let objectivity = config.section("objectivity").unwrap();
    assert!(!objectivity.enabled);
    assert_eq!(
        objectivity.text,
        default().section("objectivity").unwrap().text
    );

    let code_style = config.section("code_style").unwrap();
    assert_eq!(code_style.order, 150);
    assert_eq!(code_style.when, When::Full);

    let tone = config.section("tone_and_style").unwrap();
    assert_eq!(
        (tone.order, tone.when, tone.text.as_str()),
        (200, When::Always, "Be brief.")
    );

    let names = names(&config, &traits("deepseek-chat"));
    assert!(!names.contains(&"objectivity".to_owned()));
    let position = |name: &str| names.iter().position(|n| n == name).unwrap();
    assert!(position("url_safety") < position("code_style"));
    assert!(position("code_style") < position("tone_and_style"));
    // Now part of the lean prompt too.
    assert!(self::names(&config, &LEAN).contains(&"tone_and_style".to_owned()));
}

#[test]
fn a_new_section_needs_a_text_and_has_defaults_for_the_rest() {
    let config = over_default("[[section]]\nname = \"house_rules\"\ntext = \"No vendoring.\"\n");
    let section = config.section("house_rules").unwrap();
    assert_eq!(
        (section.enabled, section.order, section.when),
        (true, NEW_SECTION_ORDER, When::Full)
    );
    assert!(
        PromptConfig::parse("[[section]]\nname = \"house_rules\"\n")
            .unwrap()
            .resolve(default())
            .is_err()
    );
}

#[test]
fn own_model_rules_are_tried_first() {
    let config = over_default(
        r#"
[[model]]
id_contains = ["GPT-4o"]
tool_calls = "serial"

[[model]]
api = "ollama"
id_contains = ["qwen3"]
"#,
    );
    // The user's rule replaces the default's traits for the model, it does not add to them.
    assert_eq!(
        config.traits("openai/gpt-4o", AgentProviderApiType::OpenAi),
        ModelTraits {
            tool_calls: ToolCalls::Serial,
            ..Default::default()
        }
    );
    assert_eq!(
        config.traits("gpt-4-turbo", AgentProviderApiType::OpenAi),
        traits("gpt-4-turbo")
    );
    // A large model behind Ollama can be given the full prompt.
    assert_eq!(
        config.traits("qwen3:32b", AgentProviderApiType::Ollama),
        ModelTraits::default()
    );
    assert_eq!(config.traits("llama3", AgentProviderApiType::Ollama), LEAN);
}

#[test]
fn malformed_configurations_are_refused() {
    for source in [
        "[[section]]\nname = \"Bad Name\"\n",
        "[[section]]\nname = \"\"\n",
        "[[section]]\nname = \"a\"\n[[section]]\nname = \"a\"\n",
        "[[section]]\nname = \"a\"\nwhen = \"sometimes\"\n",
        "[[section]]\nname = \"a\"\ncolour = 1\n",
        "[[model]]\ntool_calls = \"both\"\n",
        "[[model]]\napi = \"telepathy\"\n",
        "[[sections]]\nname = \"a\"\n",
    ] {
        assert!(PromptConfig::parse(source).is_err(), "{source}");
    }
}

#[test]
fn diff_is_what_resolves_back_to_the_configuration() {
    let source = r#"
[[model]]
id_contains = ["qwen"]
persistence = true

[[section]]
name = "objectivity"
enabled = false

[[section]]
name = "tone_and_style"
text = "Be brief."

[[section]]
name = "house_rules"
order = 860
when = "always"
text = "No vendoring."
"#;
    let config = over_default(source);
    let diff = config.diff(default());
    assert_eq!(diff.models.len(), 1);
    assert_eq!(
        diff.sections
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["tone_and_style", "objectivity", "house_rules"]
    );
    let tone = &diff.sections[0];
    assert_eq!((tone.enabled, tone.order, tone.when), (None, None, None));

    // Through its file form and back, it is the same configuration.
    let reread = PromptConfig::parse(&diff.to_toml().unwrap()).unwrap();
    assert_eq!(reread, diff);
    assert_eq!(reread.resolve(default()).unwrap(), config);

    // The default differs from itself in nothing.
    assert_eq!(default().diff(default()), PromptConfig::default());
}
