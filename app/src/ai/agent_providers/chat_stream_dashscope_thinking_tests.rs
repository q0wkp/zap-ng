// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::settings::ReasoningEffortSetting as R;

const DASHSCOPE_CN: &str = "https://dashscope.aliyuncs.com/compatible-mode/v1/";
const DASHSCOPE_INTL: &str = "https://dashscope-intl.aliyuncs.com/compatible-mode/v1/";

#[test]
fn dashscope_qwen3_triggers() {
    assert!(dashscope_needs_enable_thinking(
        AgentProviderApiType::OpenAi,
        DASHSCOPE_CN,
        "qwen3-235b-a22b",
        R::High
    ));
}

#[test]
fn dashscope_qwq_triggers() {
    assert!(dashscope_needs_enable_thinking(
        AgentProviderApiType::OpenAi,
        DASHSCOPE_INTL,
        "qwq-32b",
        R::Medium
    ));
}

#[test]
fn dashscope_deepseek_r1_triggers() {
    assert!(dashscope_needs_enable_thinking(
        AgentProviderApiType::OpenAi,
        DASHSCOPE_CN,
        "deepseek-r1",
        R::High
    ));
}

#[test]
fn dashscope_kimi_k2_thinking_excluded() {
    // opencode 注释:kimi-k2-thinking 默认就开,不重复注入
    assert!(!dashscope_needs_enable_thinking(
        AgentProviderApiType::OpenAi,
        DASHSCOPE_CN,
        "kimi-k2-thinking",
        R::High
    ));
}

#[test]
fn dashscope_off_setting_skips() {
    // 用户主动关思考时尊重之
    assert!(!dashscope_needs_enable_thinking(
        AgentProviderApiType::OpenAi,
        DASHSCOPE_CN,
        "qwen3-30b",
        R::Off
    ));
}

#[test]
fn dashscope_non_reasoning_model_skips() {
    // qwen-turbo / qwen2.5 等纯 chat 模型不该被注入
    assert!(!dashscope_needs_enable_thinking(
        AgentProviderApiType::OpenAi,
        DASHSCOPE_CN,
        "qwen-turbo",
        R::High
    ));
    assert!(!dashscope_needs_enable_thinking(
        AgentProviderApiType::OpenAi,
        DASHSCOPE_CN,
        "qwen2.5-72b",
        R::High
    ));
}

#[test]
fn non_dashscope_url_skips() {
    // OpenAI / Cerebras / Groq 等不是 DashScope 的 base_url
    assert!(!dashscope_needs_enable_thinking(
        AgentProviderApiType::OpenAi,
        "https://api.openai.com/v1/",
        "qwen3-30b",
        R::High
    ));
    assert!(!dashscope_needs_enable_thinking(
        AgentProviderApiType::OpenAi,
        "https://api.cerebras.ai/v1/",
        "qwen3-30b",
        R::High
    ));
}

#[test]
fn non_openai_api_type_skips() {
    // Anthropic / Gemini / DeepSeek api_type 不走这条路径
    assert!(!dashscope_needs_enable_thinking(
        AgentProviderApiType::Anthropic,
        DASHSCOPE_CN,
        "qwen3-30b",
        R::High
    ));
    assert!(!dashscope_needs_enable_thinking(
        AgentProviderApiType::DeepSeek,
        DASHSCOPE_CN,
        "deepseek-r1",
        R::High
    ));
}
