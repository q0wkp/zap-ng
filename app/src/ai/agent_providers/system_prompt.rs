// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The built-in agent system prompt, assembled from ordered sections.
//!
//! The prompt is not one document per model family. It is put together from three tables:
//!
//! - [`SECTIONS`]: small pieces of text (`prompts/sections/<name>.j2`), each with an order and a
//!   condition. Guidance that holds across tool calls lives here, one section a tool; what one
//!   call takes and returns stays in that tool's schema.
//! - [`ModelTraits`]: the few ways in which models need different guidance.
//! - [`MODEL_RULES`]: which models have which traits, by model id.
//!
//! [`assemble`] renders the sections whose condition the model's traits meet, sorted by
//! `(order, name)`, and joins them with a blank line. The result depends on the model id alone,
//! so it is byte-identical through a conversation and the provider's cached prefix survives.
//! Tuning a model is a row in [`MODEL_RULES`] or a new section, never a second copy of the prompt.

use minijinja::{Environment, Value};

use crate::settings::AgentProviderApiType;

/// How a model is told to issue tool calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToolCalls {
    /// Several independent calls in one response.
    Parallel,
    /// One call per message, waiting for each result.
    Serial,
}

/// What differs between models in the guidance they need.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ModelTraits {
    pub tool_calls: ToolCalls,
    /// The model tends to hand back before the work is done and is told to carry it through.
    pub persistence: bool,
    /// The model writes to separate `commentary` and `final` channels.
    pub response_channels: bool,
    /// A small local model: identity and tool guidance only, with the tool names spelled out,
    /// so the prompt leaves it room for the conversation.
    pub lean: bool,
}

impl ModelTraits {
    const DEFAULT: Self = Self {
        tool_calls: ToolCalls::Parallel,
        persistence: false,
        response_channels: false,
        lean: false,
    };

    const LEAN: Self = Self {
        lean: true,
        ..Self::DEFAULT
    };

    /// The traits of `model_id` served through `api_type`. A model behind Ollama is lean
    /// whatever its name; otherwise the first rule of [`MODEL_RULES`] that matches decides.
    pub(super) fn of(model_id: &str, api_type: AgentProviderApiType) -> Self {
        if api_type == AgentProviderApiType::Ollama {
            return Self::LEAN;
        }
        let id = model_id.to_ascii_lowercase();
        MODEL_RULES
            .iter()
            .find(|rule| rule.id_contains.iter().any(|part| id.contains(part)))
            .map_or(Self::DEFAULT, |rule| rule.traits)
    }
}

/// The traits of the models whose id contains one of `id_contains` (lowercase).
struct ModelRule {
    id_contains: &'static [&'static str],
    traits: ModelTraits,
}

/// Which models differ from [`ModelTraits::DEFAULT`]. The first matching rule wins, so a
/// narrower pattern goes before a wider one. Matching by substring also finds a model behind a
/// router that prefixes its id (`openai/gpt-4o`).
const MODEL_RULES: &[ModelRule] = &[
    ModelRule {
        id_contains: &["gpt-4", "o1", "o3", "o4"],
        traits: ModelTraits {
            persistence: true,
            ..ModelTraits::DEFAULT
        },
    },
    ModelRule {
        id_contains: &["gpt"],
        traits: ModelTraits {
            persistence: true,
            response_channels: true,
            ..ModelTraits::DEFAULT
        },
    },
    ModelRule {
        id_contains: &["trinity"],
        traits: ModelTraits {
            tool_calls: ToolCalls::Serial,
            ..ModelTraits::DEFAULT
        },
    },
];

/// One piece of the prompt, placed by `order` among the sections whose `when` holds for the
/// model.
pub(super) struct Section {
    pub name: &'static str,
    /// The name the section's template is registered under (`sections/<name>.j2`), also for
    /// custom templates to include.
    pub template: &'static str,
    pub order: i32,
    source: &'static str,
    when: fn(&ModelTraits) -> bool,
}

impl Section {
    pub(super) fn applies_to(&self, traits: &ModelTraits) -> bool {
        (self.when)(traits)
    }
}

fn always(_: &ModelTraits) -> bool {
    true
}

fn full(traits: &ModelTraits) -> bool {
    !traits.lean
}

fn lean(traits: &ModelTraits) -> bool {
    traits.lean
}

fn parallel_tool_calls(traits: &ModelTraits) -> bool {
    full(traits) && traits.tool_calls == ToolCalls::Parallel
}

fn serial_tool_calls(traits: &ModelTraits) -> bool {
    full(traits) && traits.tool_calls == ToolCalls::Serial
}

fn persistence(traits: &ModelTraits) -> bool {
    full(traits) && traits.persistence
}

fn response_channels(traits: &ModelTraits) -> bool {
    full(traits) && traits.response_channels
}

macro_rules! section {
    ($name:literal, $order:expr, $when:expr) => {
        Section {
            name: $name,
            template: concat!("sections/", $name, ".j2"),
            order: $order,
            source: include_str!(concat!("prompts/sections/", $name, ".j2")),
            when: $when,
        }
    };
}

/// Every section of the agent prompt. Orders leave room between neighbours: identity first,
/// behaviour below 900, what depends on a model trait from 900, a section per tool from 1000,
/// and what closes the prompt from 10000.
pub(super) const SECTIONS: &[Section] = &[
    section!("identity", -1000, always),
    section!("persona", 0, always),
    section!("url_safety", 100, full),
    section!("tone_and_style", 200, full),
    section!("lean_style", 200, lean),
    section!("objectivity", 300, full),
    section!("proactiveness", 400, full),
    section!("conventions", 500, full),
    section!("code_style", 600, full),
    section!("doing_tasks", 700, full),
    section!("code_references", 800, full),
    section!("tool_calls_parallel", 900, parallel_tool_calls),
    section!("tool_calls_serial", 900, serial_tool_calls),
    section!("persistence", 920, persistence),
    section!("response_channels", 940, response_channels),
    section!("tool_names", 960, lean),
    section!("tools", 990, always),
    section!("tool_shell", 1000, always),
    section!("tool_read", 1100, always),
    section!("tool_edit", 1300, always),
    section!("tool_glob", 1400, always),
    section!("tool_grep", 1500, always),
    section!("tool_long_running", 1600, always),
    section!("tool_ask", 1700, always),
    section!("tool_skill", 1800, always),
    section!("tool_documents", 1900, always),
    section!("tool_todo", 2000, always),
    section!("tool_web_search", 2100, always),
    section!("tool_web_fetch", 2200, always),
    section!("thinking_language", 10000, always),
];

/// Registers every section's template in `env`.
pub(super) fn register(env: &mut Environment<'static>) {
    for section in SECTIONS {
        env.add_template(section.template, section.source)
            .unwrap_or_else(|e| panic!("section {} parses: {e}", section.name));
    }
}

/// The sections that make up the prompt of a model with `traits`, in prompt order.
pub(super) fn sections_for(traits: &ModelTraits) -> Vec<&'static Section> {
    let mut sections: Vec<&Section> = SECTIONS
        .iter()
        .filter(|section| section.applies_to(traits))
        .collect();
    sections.sort_by_key(|section| (section.order, section.name));
    sections
}

/// Renders the agent prompt of a model with `traits` from the sections registered in `env`.
pub(super) fn assemble(
    env: &Environment<'_>,
    traits: &ModelTraits,
    ctx: &Value,
) -> Result<String, minijinja::Error> {
    let mut parts = Vec::new();
    for section in sections_for(traits) {
        let rendered = env.get_template(section.template)?.render(ctx)?;
        let rendered = rendered.trim();
        if !rendered.is_empty() {
            parts.push(rendered.to_owned());
        }
    }
    Ok(parts.join("\n\n"))
}

#[cfg(test)]
#[path = "system_prompt_tests.rs"]
mod tests;
