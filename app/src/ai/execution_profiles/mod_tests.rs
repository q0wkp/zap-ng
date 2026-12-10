// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use std::collections::HashMap;

use super::{has_configurable_context_window, should_show_long_context_pricing_warning};
use crate::ai::llms::{LLMContextWindow, LLMInfo, LLMProvider, LLMUsageMetadata};

fn configurable_model(provider: LLMProvider) -> LLMInfo {
    LLMInfo {
        display_name: "test model".to_string(),
        base_model_name: "test model".to_string(),
        id: "test-model".into(),
        reasoning_level: None,
        usage_metadata: LLMUsageMetadata {
            request_multiplier: 1,
            credit_multiplier: None,
        },
        description: None,
        disable_reason: None,
        vision_supported: false,
        spec: None,
        provider,
        host_configs: HashMap::new(),
        discount_percentage: None,
        context_window: LLMContextWindow {
            is_configurable: true,
            min: 200_000,
            max: 1_000_000,
            default_max: 272_000,
        },
    }
}

#[test]
fn openai_long_context_warning_starts_above_threshold() {
    let model = configurable_model(LLMProvider::OpenAI);

    assert!(!should_show_long_context_pricing_warning(
        &model,
        Some(200_000),
        true
    ));
    assert!(!should_show_long_context_pricing_warning(
        &model,
        Some(272_000),
        true
    ));
    assert!(should_show_long_context_pricing_warning(
        &model,
        Some(272_001),
        true
    ));
}

#[test]
fn openai_long_context_warning_clamps_stale_override_to_lowered_model_max() {
    let mut model = configurable_model(LLMProvider::OpenAI);
    model.context_window.max = 272_000;

    assert!(!should_show_long_context_pricing_warning(
        &model,
        Some(1_000_000),
        true
    ));
}

#[test]
fn custom_endpoint_fixed_context_does_not_expose_control_or_warning() {
    let mut model = configurable_model(LLMProvider::Unknown);
    model.context_window.is_configurable = false;
    model.context_window.max = 200_000;
    assert!(!has_configurable_context_window(&model, false));
    assert!(!should_show_long_context_pricing_warning(
        &model,
        Some(1_000_000),
        false
    ));
}

#[test]
fn openai_configurable_context_uses_model_metadata_without_model_or_host_allowlist() {
    let mut model = configurable_model(LLMProvider::OpenAI);
    model.base_model_name = "new-server-configurable-model".to_string();
    assert!(has_configurable_context_window(&model, true));
    assert!(should_show_long_context_pricing_warning(
        &model,
        Some(1_000_000),
        true
    ));
}

#[test]
fn openai_fixed_context_metadata_does_not_expose_control_or_warning() {
    let mut model = configurable_model(LLMProvider::OpenAI);
    model.context_window = LLMContextWindow {
        is_configurable: false,
        min: 272_000,
        max: 272_000,
        default_max: 272_000,
    };
    assert!(!has_configurable_context_window(&model, true));
    assert!(!should_show_long_context_pricing_warning(
        &model,
        Some(1_000_000),
        true
    ));
}

#[test]
fn openai_configurable_context_does_not_require_direct_host_metadata() {
    let model = configurable_model(LLMProvider::OpenAI);

    assert!(has_configurable_context_window(&model, true));
    assert!(should_show_long_context_pricing_warning(
        &model,
        Some(1_000_000),
        true
    ));
}

#[test]
fn openai_expanded_context_is_hidden_while_feature_flag_is_off() {
    let model = configurable_model(LLMProvider::OpenAI);

    assert!(!has_configurable_context_window(&model, false));
    assert!(!should_show_long_context_pricing_warning(
        &model,
        Some(1_000_000),
        false
    ));
}

#[test]
fn non_openai_configurable_context_ignores_gpt_flag_and_does_not_show_openai_warning() {
    let model = configurable_model(LLMProvider::Anthropic);

    assert!(has_configurable_context_window(&model, false));
    assert!(!should_show_long_context_pricing_warning(
        &model,
        Some(1_000_000),
        false
    ));
}
