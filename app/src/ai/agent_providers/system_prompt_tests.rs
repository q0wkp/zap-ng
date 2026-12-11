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

fn traits(model: &str) -> ModelTraits {
    ModelTraits::of(model, AgentProviderApiType::OpenAi)
}

fn names(traits: &ModelTraits) -> Vec<&'static str> {
    sections_for(traits).iter().map(|s| s.name).collect()
}

fn prompt(model: &str, api_type: AgentProviderApiType) -> String {
    assemble(
        &env(),
        &ModelTraits::of(model, api_type),
        &context! { model_id => model },
    )
    .unwrap()
}

#[test]
fn section_names_are_unique() {
    let mut seen = HashSet::new();
    for section in SECTIONS {
        assert!(
            seen.insert(section.name),
            "{} is listed twice",
            section.name
        );
        assert_eq!(section.template, format!("sections/{}.j2", section.name));
    }
}

#[test]
fn every_section_renders_to_text() {
    let env = env();
    for section in SECTIONS {
        let out = env
            .get_template(section.template)
            .and_then(|template| template.render(context! { model_id => "m1" }))
            .unwrap_or_else(|e| panic!("{}: {e}", section.name));
        assert!(!out.trim().is_empty(), "{}", section.name);
    }
}

#[test]
fn sections_come_in_order() {
    for model in ["deepseek-chat", "gpt-4o", "gpt-5-codex", "trinity-v1"] {
        let sections = sections_for(&traits(model));
        assert!(
            sections
                .windows(2)
                .all(|pair| (pair[0].order, pair[0].name) < (pair[1].order, pair[1].name)),
            "{model}"
        );
        assert_eq!(sections.first().unwrap().name, "identity", "{model}");
        assert_eq!(
            sections.last().unwrap().name,
            "thinking_language",
            "{model}"
        );
    }
}

#[test]
fn default_model_gets_the_full_prompt_with_parallel_tool_calls() {
    assert_eq!(
        names(&traits("deepseek-chat")),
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
            "tool_web_search",
            "tool_web_fetch",
            "thinking_language",
        ]
    );
}

#[test]
fn model_rules_pick_the_traits() {
    let default = ModelTraits::DEFAULT;
    let persistent = ModelTraits {
        persistence: true,
        ..default
    };
    let channels = ModelTraits {
        response_channels: true,
        ..persistent
    };
    let serial = ModelTraits {
        tool_calls: ToolCalls::Serial,
        ..default
    };
    for (model, want) in [
        ("claude-sonnet-4-5", default),
        ("gemini-2.5-pro", default),
        ("kimi-k2", default),
        ("deepseek-chat", default),
        ("", default),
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
    let base: HashSet<_> = names(&traits("deepseek-chat")).into_iter().collect();

    let persistent: HashSet<_> = names(&traits("gpt-4o")).into_iter().collect();
    assert_eq!(
        persistent
            .symmetric_difference(&base)
            .collect::<HashSet<_>>(),
        HashSet::from([&"persistence"])
    );

    let channels: HashSet<_> = names(&traits("gpt-5")).into_iter().collect();
    assert_eq!(
        channels.symmetric_difference(&base).collect::<HashSet<_>>(),
        HashSet::from([&"persistence", &"response_channels"])
    );

    let serial: HashSet<_> = names(&traits("trinity-v1")).into_iter().collect();
    assert_eq!(
        serial.symmetric_difference(&base).collect::<HashSet<_>>(),
        HashSet::from([&"tool_calls_parallel", &"tool_calls_serial"])
    );
}

#[test]
fn ollama_gets_the_lean_prompt_whatever_the_model() {
    for model in ["qwen2.5-coder", "gpt-oss:20b", "trinity-v1"] {
        let lean = ModelTraits::of(model, AgentProviderApiType::Ollama);
        assert_eq!(lean, ModelTraits::LEAN, "{model}");
    }
    assert_eq!(
        names(&ModelTraits::LEAN),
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
            "tool_web_search",
            "tool_web_fetch",
            "thinking_language",
        ]
    );
    let lean = prompt("qwen2.5-coder", AgentProviderApiType::Ollama);
    let full = prompt("qwen2.5-coder", AgentProviderApiType::OpenAi);
    assert!(lean.len() < full.len(), "{} vs {}", lean.len(), full.len());
}

#[test]
fn assembly_is_deterministic_and_joined_by_blank_lines() {
    let first = prompt("claude-sonnet-4-5", AgentProviderApiType::OpenAi);
    assert_eq!(
        first,
        prompt("claude-sonnet-4-5", AgentProviderApiType::OpenAi)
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
    let a = prompt("deepseek-chat", AgentProviderApiType::OpenAi);
    let b = prompt("glm-4", AgentProviderApiType::OpenAi);
    assert_eq!(a.replace("deepseek-chat", "glm-4"), b);
}
