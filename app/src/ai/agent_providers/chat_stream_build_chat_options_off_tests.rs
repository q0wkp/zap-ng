// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use genai::chat::ReasoningEffort as GE;

use super::*;
use crate::settings::ReasoningEffortSetting as R;

fn opts(api_type: AgentProviderApiType, model: &str, effort: R) -> genai::chat::ChatOptions {
    build_chat_options(
        api_type,
        "https://example.com/v1/",
        model,
        effort,
        vec![],
        None,
    )
}

/// claude-sonnet-4-6(`SUPPORT_ADAPTTIVE_THINK_MODELS` 命中)+ Off 必须**完全
/// 不传** `reasoning_effort`,否则 vendor genai adapter 会无条件插入
/// `thinking:{type:adaptive}`(`adapter_impl.rs:121-135`)。
#[test]
fn anthropic_sonnet_4_6_off_skips_reasoning_effort() {
    let o = opts(AgentProviderApiType::Anthropic, "claude-sonnet-4-6", R::Off);
    assert!(
        o.reasoning_effort.is_none(),
        "Anthropic+Off 必须不传 reasoning_effort,避免 4.6 系强插 adaptive thinking"
    );
    assert!(
        o.extra_body.is_none(),
        "Anthropic+Off 也不应注入 extra_body"
    );
}

/// claude-opus-4-6 同上(双重命中 SUPPORT_EFFORT + SUPPORT_ADAPTIVE)。
#[test]
fn anthropic_opus_4_6_off_skips_reasoning_effort() {
    let o = opts(AgentProviderApiType::Anthropic, "claude-opus-4-6", R::Off);
    assert!(o.reasoning_effort.is_none());
    assert!(o.extra_body.is_none());
}

/// claude-opus-4-7+ + Off:虽然不在 adaptive 名单(本来就 OK),仍应一致跳过。
#[test]
fn anthropic_opus_4_7_off_skips_reasoning_effort() {
    let o = opts(AgentProviderApiType::Anthropic, "claude-opus-4-7", R::Off);
    assert!(o.reasoning_effort.is_none());
    assert!(o.extra_body.is_none());
}

/// Anthropic + High 仍走原 reasoning_effort 路径。
#[test]
fn anthropic_high_injects_reasoning_effort() {
    let o = opts(AgentProviderApiType::Anthropic, "claude-opus-4-7", R::High);
    assert!(matches!(o.reasoning_effort, Some(GE::High)));
}

/// Anthropic + Auto 不传任何参数。
#[test]
fn anthropic_auto_skips() {
    let o = opts(AgentProviderApiType::Anthropic, "claude-opus-4-7", R::Auto);
    assert!(o.reasoning_effort.is_none());
}

/// Gemini + Off:不发 thinkingConfig。
#[test]
fn gemini_off_skips_reasoning_effort() {
    let o = opts(AgentProviderApiType::Gemini, "gemini-2.5-pro", R::Off);
    assert!(o.reasoning_effort.is_none());
    assert!(o.extra_body.is_none());
}

/// Gemini + Medium 走 thinkingBudget 路径。
#[test]
fn gemini_medium_injects_reasoning_effort() {
    let o = opts(AgentProviderApiType::Gemini, "gemini-2.5-pro", R::Medium);
    assert!(matches!(o.reasoning_effort, Some(GE::Medium)));
}

/// DeepSeek + Off:必须发 `extra_body.thinking.type=disabled`,
/// 而**不能**走 reasoning_effort=none(服务端 400 unknown variant)。
#[test]
fn deepseek_off_uses_extra_body_disabled() {
    let o = opts(AgentProviderApiType::DeepSeek, "deepseek-v4-flash", R::Off);
    assert!(
        o.reasoning_effort.is_none(),
        "DeepSeek+Off 不能走 reasoning_effort=none"
    );
    let body = o.extra_body.as_ref().expect("extra_body must be set");
    assert_eq!(
        body.pointer("/thinking/type"),
        Some(&serde_json::Value::String("disabled".to_string())),
        "DeepSeek+Off 必须发 thinking.type=disabled"
    );
}

/// DeepSeek + High 走 reasoning_effort 顶层字段。
#[test]
fn deepseek_high_injects_reasoning_effort() {
    let o = opts(AgentProviderApiType::DeepSeek, "deepseek-reasoner", R::High);
    assert!(matches!(o.reasoning_effort, Some(GE::High)));
    assert!(o.extra_body.is_none());
}

/// OpenAI(GPT-5)+ Off:走 reasoning_effort=none(GPT-5 接受 `none` 档)。
#[test]
fn openai_gpt5_off_uses_reasoning_effort_none() {
    let o = opts(AgentProviderApiType::OpenAi, "gpt-5", R::Off);
    assert!(
        matches!(o.reasoning_effort, Some(GE::None)),
        "OpenAI+GPT-5+Off 应发 reasoning_effort=none"
    );
}

/// 不支持 reasoning 的模型 + 任意非 Auto 档位:跳过(避免上游 400)。
#[test]
fn anthropic_haiku_3_5_off_skips() {
    let o = opts(
        AgentProviderApiType::Anthropic,
        "claude-3-5-haiku-20241022",
        R::Off,
    );
    assert!(o.reasoning_effort.is_none());
    assert!(o.extra_body.is_none());
}

#[test]
fn openai_gpt4o_off_skips() {
    // gpt-4o 不在 reasoning 名单,Off 也跳过
    let o = opts(AgentProviderApiType::OpenAi, "gpt-4o", R::Off);
    assert!(o.reasoning_effort.is_none());
}
