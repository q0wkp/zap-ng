// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use genai::adapter::AdapterKind;

use super::*;

const OPENAI_HOST: &str = "https://api.openai.com/v1/";
const ANTHROPIC_HOST: &str = "https://api.anthropic.com/v1/";
const OPENROUTER_HOST: &str = "https://openrouter.ai/api/v1/";

#[test]
fn openai_gpt54_auto_upgrades_to_responses_api() {
    assert_eq!(
        effective_adapter_kind_for(AgentProviderApiType::OpenAi, "gpt-5.4", OPENAI_HOST),
        AdapterKind::OpenAIResp
    );
}

#[test]
fn openai_gpt4o_stays_on_chat_completions() {
    assert_eq!(
        effective_adapter_kind_for(AgentProviderApiType::OpenAi, "gpt-4o", OPENAI_HOST),
        AdapterKind::OpenAI
    );
}

#[test]
fn openai_resp_api_type_unchanged() {
    assert_eq!(
        effective_adapter_kind_for(AgentProviderApiType::OpenAiResp, "gpt-5.4", OPENAI_HOST),
        AdapterKind::OpenAIResp
    );
}

#[test]
fn openai_claude_on_anthropic_host_auto_upgrades() {
    assert_eq!(
        effective_adapter_kind_for(
            AgentProviderApiType::OpenAi,
            "claude-sonnet-4-6",
            ANTHROPIC_HOST
        ),
        AdapterKind::Anthropic
    );
}

#[test]
fn openai_claude_on_openrouter_stays_openai() {
    assert_eq!(
        effective_adapter_kind_for(
            AgentProviderApiType::OpenAi,
            "anthropic/claude-sonnet-4-6",
            OPENROUTER_HOST
        ),
        AdapterKind::OpenAI
    );
}

#[test]
fn openai_gpt54_on_relay_host_stays_on_chat_completions() {
    // one-api / LiteLLM 等 chat-completions-only 中转会保留官方 model id,
    // 自动升级 Responses API 必须只对官方 host 生效,否则 404。
    assert_eq!(
        effective_adapter_kind_for(AgentProviderApiType::OpenAi, "gpt-5.4", OPENROUTER_HOST),
        AdapterKind::OpenAI
    );
}

#[test]
fn anthropic_api_type_unchanged() {
    assert_eq!(
        effective_adapter_kind_for(
            AgentProviderApiType::Anthropic,
            "claude-opus-4-7",
            ANTHROPIC_HOST
        ),
        AdapterKind::Anthropic
    );
}
