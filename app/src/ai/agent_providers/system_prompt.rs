// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The agent system prompt, assembled from the sections of a prompt configuration.
//!
//! A configuration ([`PromptConfig`], a TOML file) lists sections, small pieces of text each
//! with an order and a condition, and model rules, which say which models have which
//! [`ModelTraits`]. The built-in default is `prompts/agent_prompt.toml`, whose header describes
//! the format. A configuration of the user's holds only what differs from the default and is
//! laid over it ([`PromptConfig::resolve`]): it changes or turns off sections by name, adds
//! sections, and puts its model rules before the default's.
//!
//! [`ResolvedConfig::assemble`] renders the sections whose condition the model's traits meet,
//! sorted by `(order, name)`, and joins them with a blank line. The result depends on the
//! configuration and the model id alone, so it is byte-identical through a conversation and the
//! provider's cached prefix survives. Tuning a model is a rule or a section, never a second copy
//! of the prompt.

use std::sync::OnceLock;

use anyhow::{Context as _, bail};
use minijinja::{Environment, Value};
use serde::{Deserialize, Serialize};

use crate::settings::AgentProviderApiType;

/// The extension that marks a file of the custom prompts directory as a prompt configuration.
pub const CONFIG_EXTENSION: &str = "toml";

/// Whether the custom prompts file `relative` is a prompt configuration, not a whole template.
pub fn is_config_path(relative: &str) -> bool {
    std::path::Path::new(relative)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(CONFIG_EXTENSION))
}

/// How a model is told to issue tool calls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCalls {
    /// Several independent calls in one response.
    #[default]
    Parallel,
    /// One call per message, waiting for each result.
    Serial,
}

/// What differs between models in the guidance they need.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModelTraits {
    pub tool_calls: ToolCalls,
    /// The model tends to hand back before the work is done and is told to carry it through.
    pub persistence: bool,
    /// The model writes to separate `commentary` and `final` channels.
    pub response_channels: bool,
    /// A small local model: identity and tool guidance only, so the prompt leaves it room for
    /// the conversation.
    pub lean: bool,
}

/// The traits of the models a rule matches: those whose id contains one of `id_contains`
/// (every model when empty), served through `api` (every API type when `None`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelRule {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub id_contains: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<AgentProviderApiType>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub tool_calls: ToolCalls,
    #[serde(default, skip_serializing_if = "is_default")]
    pub persistence: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub response_channels: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub lean: bool,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl ModelRule {
    fn matches(&self, model_id_lowercase: &str, api_type: AgentProviderApiType) -> bool {
        self.api.is_none_or(|api| api == api_type)
            && (self.id_contains.is_empty()
                || self
                    .id_contains
                    .iter()
                    .any(|part| model_id_lowercase.contains(&part.to_ascii_lowercase())))
    }

    fn traits(&self) -> ModelTraits {
        ModelTraits {
            tool_calls: self.tool_calls,
            persistence: self.persistence,
            response_channels: self.response_channels,
            lean: self.lean,
        }
    }
}

/// When a section is part of the prompt. The conditions on a trait hold only in the full
/// prompt: a lean prompt takes the `Always` and `Lean` sections alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Always,
    Full,
    Lean,
    ParallelToolCalls,
    SerialToolCalls,
    Persistence,
    ResponseChannels,
}

impl When {
    /// Every condition, in the order an editor offers them.
    pub const ALL: [When; 7] = [
        When::Always,
        When::Full,
        When::Lean,
        When::ParallelToolCalls,
        When::SerialToolCalls,
        When::Persistence,
        When::ResponseChannels,
    ];

    pub fn holds(self, traits: &ModelTraits) -> bool {
        let full = !traits.lean;
        match self {
            When::Always => true,
            When::Full => full,
            When::Lean => traits.lean,
            When::ParallelToolCalls => full && traits.tool_calls == ToolCalls::Parallel,
            When::SerialToolCalls => full && traits.tool_calls == ToolCalls::Serial,
            When::Persistence => full && traits.persistence,
            When::ResponseChannels => full && traits.response_channels,
        }
    }
}

/// A section as a configuration file writes it. In the default configuration every field is
/// given; in a user's, a section named as a default one gives only the fields it changes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SectionEntry {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl SectionEntry {
    pub fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Default::default()
        }
    }

    /// Whether the entry changes nothing, so a configuration need not keep it.
    pub fn is_empty(&self) -> bool {
        self.enabled.is_none() && self.order.is_none() && self.when.is_none() && self.text.is_none()
    }
}

/// A prompt configuration as its file holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptConfig {
    #[serde(default, rename = "model", skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelRule>,
    #[serde(default, rename = "section", skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<SectionEntry>,
}

/// The order a section a user adds takes when it gives none: after the behaviour sections and
/// before those that depend on a model trait.
pub const NEW_SECTION_ORDER: i32 = 850;

/// One piece of the prompt, with every field settled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub name: String,
    pub enabled: bool,
    pub order: i32,
    pub when: When,
    /// A minijinja template; `model_id` is the one value it may use.
    pub text: String,
}

/// A configuration laid over the default, ready to assemble prompts from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedConfig {
    pub models: Vec<ModelRule>,
    /// Sorted by `(order, name)`.
    pub sections: Vec<Section>,
}

/// Whether `name` can name a section: lowercase letters, digits and underscores.
pub fn is_section_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

impl PromptConfig {
    pub fn parse(source: &str) -> anyhow::Result<Self> {
        let config: PromptConfig = toml::from_str(source)?;
        let mut seen = std::collections::HashSet::new();
        for section in &config.sections {
            if !is_section_name(&section.name) {
                bail!(
                    "section name {:?} may hold only lowercase letters, digits and underscores",
                    section.name
                );
            }
            if !seen.insert(section.name.as_str()) {
                bail!("section {:?} is listed twice", section.name);
            }
        }
        Ok(config)
    }

    pub fn to_toml(&self) -> anyhow::Result<String> {
        Ok(toml::to_string(self)?)
    }

    /// The built-in default configuration.
    pub fn builtin() -> &'static ResolvedConfig {
        static DEFAULT: OnceLock<ResolvedConfig> = OnceLock::new();
        DEFAULT.get_or_init(|| {
            PromptConfig::parse(include_str!("prompts/agent_prompt.toml"))
                .and_then(|config| config.complete())
                .expect("the default prompt configuration is valid")
        })
    }

    /// Reads the configuration as one that stands alone: every section gives its order,
    /// condition and text.
    fn complete(self) -> anyhow::Result<ResolvedConfig> {
        let mut sections = Vec::with_capacity(self.sections.len());
        for entry in self.sections {
            let name = entry.name;
            sections.push(Section {
                enabled: entry.enabled.unwrap_or(true),
                order: entry
                    .order
                    .with_context(|| format!("section {name:?} has no order"))?,
                when: entry
                    .when
                    .with_context(|| format!("section {name:?} has no condition"))?,
                text: entry
                    .text
                    .with_context(|| format!("section {name:?} has no text"))?,
                name,
            });
        }
        sort(&mut sections);
        Ok(ResolvedConfig {
            models: self.models,
            sections,
        })
    }

    /// Lays this configuration over `base`: a section named as one of `base` changes the fields
    /// it gives, a section with a new name is added (it needs a text; its order defaults to
    /// [`NEW_SECTION_ORDER`] and its condition to the full prompt), and the model rules go
    /// before `base`'s, so they are tried first.
    pub fn resolve(&self, base: &ResolvedConfig) -> anyhow::Result<ResolvedConfig> {
        let mut sections = base.sections.clone();
        for entry in &self.sections {
            match sections.iter_mut().find(|s| s.name == entry.name) {
                Some(section) => {
                    if let Some(enabled) = entry.enabled {
                        section.enabled = enabled;
                    }
                    if let Some(order) = entry.order {
                        section.order = order;
                    }
                    if let Some(when) = entry.when {
                        section.when = when;
                    }
                    if let Some(text) = &entry.text {
                        section.text = text.clone();
                    }
                }
                None => sections.push(Section {
                    name: entry.name.clone(),
                    enabled: entry.enabled.unwrap_or(true),
                    order: entry.order.unwrap_or(NEW_SECTION_ORDER),
                    when: entry.when.unwrap_or(When::Full),
                    text: entry
                        .text
                        .clone()
                        .with_context(|| format!("the new section {:?} has no text", entry.name))?,
                }),
            }
        }
        sort(&mut sections);
        let mut models = self.models.clone();
        models.extend(base.models.iter().cloned());
        Ok(ResolvedConfig { models, sections })
    }
}

fn sort(sections: &mut [Section]) {
    sections.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
}

impl ResolvedConfig {
    /// The traits of `model_id` served through `api_type`: those of the first rule that
    /// matches, or none.
    pub fn traits(&self, model_id: &str, api_type: AgentProviderApiType) -> ModelTraits {
        let id = model_id.to_ascii_lowercase();
        self.models
            .iter()
            .find(|rule| rule.matches(&id, api_type))
            .map(ModelRule::traits)
            .unwrap_or_default()
    }

    pub fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|section| section.name == name)
    }

    /// The sections that make up the prompt of a model with `traits`, in prompt order.
    pub fn sections_for<'a>(
        &'a self,
        traits: &'a ModelTraits,
    ) -> impl Iterator<Item = &'a Section> {
        self.sections
            .iter()
            .filter(|section| section.enabled && section.when.holds(traits))
    }

    /// Renders the prompt of a model with `traits`. Sections are rendered in `env`, so their
    /// text can include its templates.
    pub fn assemble(
        &self,
        env: &Environment<'_>,
        traits: &ModelTraits,
        ctx: &Value,
    ) -> Result<String, minijinja::Error> {
        let mut parts = Vec::new();
        for section in self.sections_for(traits) {
            let rendered =
                env.render_named_str(&template_name(&section.name), &section.text, ctx)?;
            let rendered = rendered.trim();
            if !rendered.is_empty() {
                parts.push(rendered.to_owned());
            }
        }
        Ok(parts.join("\n\n"))
    }

    /// What `self` holds that `base` does not, as the configuration that resolves to `self`
    /// over `base`: the sections that differ, with the fields that differ, and the model rules
    /// in front of `base`'s.
    pub fn diff(&self, base: &ResolvedConfig) -> PromptConfig {
        let own_rules = self.models.len().saturating_sub(base.models.len());
        let mut sections = Vec::new();
        for section in &self.sections {
            let entry = match base.section(&section.name) {
                Some(original) => SectionEntry {
                    name: section.name.clone(),
                    enabled: (section.enabled != original.enabled).then_some(section.enabled),
                    order: (section.order != original.order).then_some(section.order),
                    when: (section.when != original.when).then_some(section.when),
                    text: (section.text != original.text).then(|| section.text.clone()),
                },
                None => SectionEntry {
                    name: section.name.clone(),
                    enabled: (!section.enabled).then_some(false),
                    order: Some(section.order),
                    when: Some(section.when),
                    text: Some(section.text.clone()),
                },
            };
            if !entry.is_empty() {
                sections.push(entry);
            }
        }
        PromptConfig {
            models: self.models[..own_rules].to_vec(),
            sections,
        }
    }
}

/// The name a section's text is rendered under, and the default sections are registered under
/// for custom templates to include.
pub fn template_name(section: &str) -> String {
    format!("sections/{section}.j2")
}

/// Registers the default configuration's sections in `env` as `sections/<name>.j2`.
pub(super) fn register(env: &mut Environment<'static>) {
    for section in &PromptConfig::builtin().sections {
        env.add_template_owned(template_name(&section.name), section.text.clone())
            .unwrap_or_else(|e| panic!("section {} parses: {e}", section.name));
    }
}

#[cfg(test)]
#[path = "system_prompt_tests.rs"]
mod tests;
