// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! A prompt configuration while it is edited.
//!
//! The form holds the configuration with every field settled (the user's changes laid over the
//! default), so an editor shows and changes whole sections; [`PromptConfigForm::to_config`]
//! gives back only what differs from the default, which is what a configuration file holds.

use anyhow::bail;

use super::system_prompt::{
    ModelRule, NEW_SECTION_ORDER, PromptConfig, ResolvedConfig, Section, When, is_section_name,
};

pub struct PromptConfigForm {
    base: &'static ResolvedConfig,
    current: ResolvedConfig,
}

impl PromptConfigForm {
    /// The form of `config` laid over the default configuration.
    pub fn new(config: &PromptConfig) -> anyhow::Result<Self> {
        let base = PromptConfig::builtin();
        Ok(Self {
            base,
            current: config.resolve(base)?,
        })
    }

    /// What a configuration file holds for the form: only what differs from the default.
    pub fn to_config(&self) -> PromptConfig {
        self.current.diff(self.base)
    }

    /// The configuration as edited, with every field settled.
    pub fn resolved(&self) -> &ResolvedConfig {
        &self.current
    }

    /// The sections in prompt order.
    pub fn sections(&self) -> &[Section] {
        &self.current.sections
    }

    pub fn section(&self, name: &str) -> Option<&Section> {
        self.current.section(name)
    }

    /// Whether the default configuration has the section, as against one the user added.
    pub fn is_builtin(&self, name: &str) -> bool {
        self.base.section(name).is_some()
    }

    /// Whether the section differs from the default's, or is one the user added.
    pub fn is_changed(&self, name: &str) -> bool {
        self.current.section(name) != self.base.section(name)
    }

    fn section_mut(&mut self, name: &str) -> Option<&mut Section> {
        self.current.sections.iter_mut().find(|s| s.name == name)
    }

    fn sort(&mut self) {
        self.current
            .sections
            .sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
    }

    pub fn set_enabled(&mut self, name: &str, enabled: bool) {
        if let Some(section) = self.section_mut(name) {
            section.enabled = enabled;
        }
    }

    pub fn set_text(&mut self, name: &str, text: &str) {
        if let Some(section) = self.section_mut(name)
            && section.text != text
        {
            section.text = text.to_owned();
        }
    }

    pub fn set_when(&mut self, name: &str, when: When) {
        if let Some(section) = self.section_mut(name) {
            section.when = when;
        }
    }

    /// Moves the section to `order`; the sections are sorted again.
    pub fn set_order(&mut self, name: &str, order: i32) {
        if let Some(section) = self.section_mut(name) {
            section.order = order;
        }
        self.sort();
    }

    /// Adds an empty section named `name`, after the behaviour sections.
    pub fn add_section(&mut self, name: &str) -> anyhow::Result<()> {
        if !is_section_name(name) {
            bail!("a section name may hold only lowercase letters, digits and underscores");
        }
        if self.section(name).is_some() {
            bail!("there is already a section named {name}");
        }
        self.current.sections.push(Section {
            name: name.to_owned(),
            enabled: true,
            order: NEW_SECTION_ORDER,
            when: When::Full,
            text: String::new(),
        });
        self.sort();
        Ok(())
    }

    /// Whether `name` can be the name of a new section.
    pub fn can_add_section(&self, name: &str) -> bool {
        is_section_name(name) && self.section(name).is_none()
    }

    /// Puts a default section back as the default has it, or removes one the user added.
    pub fn reset_section(&mut self, name: &str) {
        match self.base.section(name) {
            Some(original) => {
                let original = original.clone();
                if let Some(section) = self.section_mut(name) {
                    *section = original;
                }
            }
            None => self.current.sections.retain(|s| s.name != name),
        }
        self.sort();
    }

    /// The model rules of the user's own, which are tried before the default's.
    pub fn own_rules(&self) -> &[ModelRule] {
        &self.current.models[..self.own_rule_count()]
    }

    /// The default configuration's model rules.
    pub fn builtin_rules(&self) -> &[ModelRule] {
        &self.base.models
    }

    fn own_rule_count(&self) -> usize {
        self.current.models.len() - self.base.models.len()
    }

    /// Adds `rule` after the user's other rules.
    pub fn add_rule(&mut self, rule: ModelRule) {
        let at = self.own_rule_count();
        self.current.models.insert(at, rule);
    }

    pub fn remove_rule(&mut self, index: usize) {
        if index < self.own_rule_count() {
            self.current.models.remove(index);
        }
    }
}

/// The model id patterns a rule field holds, as typed: separated by commas or spaces.
pub fn parse_id_patterns(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_ascii_lowercase())
        .collect()
}

#[cfg(test)]
#[path = "prompt_config_form_tests.rs"]
mod tests;
