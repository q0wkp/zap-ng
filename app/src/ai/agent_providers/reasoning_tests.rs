// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn anthropic_supported() {
    let t = AgentProviderApiType::Anthropic;
    assert!(model_supports_reasoning(t, "claude-opus-4-5"));
    assert!(model_supports_reasoning(t, "claude-sonnet-4-6"));
    assert!(model_supports_reasoning(t, "claude-opus-4-7"));
    assert!(model_supports_reasoning(t, "claude-3-7-sonnet-20250219"));
    // 后缀不影响判定
    assert!(model_supports_reasoning(t, "claude-sonnet-4-5-high"));
    assert!(model_supports_reasoning(t, "claude-opus-4-7-max"));
}

#[test]
fn anthropic_unsupported() {
    let t = AgentProviderApiType::Anthropic;
    assert!(!model_supports_reasoning(t, "claude-3-5-haiku-20241022"));
    assert!(!model_supports_reasoning(t, "claude-3-5-sonnet-20241022"));
    assert!(!model_supports_reasoning(t, "claude-3-opus-20240229"));
    assert!(!model_supports_reasoning(t, "claude-2.1"));
}

#[test]
fn openai_supported() {
    let t = AgentProviderApiType::OpenAi;
    assert!(model_supports_reasoning(t, "o1"));
    assert!(model_supports_reasoning(t, "o1-mini"));
    assert!(model_supports_reasoning(t, "o3-mini"));
    assert!(model_supports_reasoning(t, "o4-mini"));
    assert!(model_supports_reasoning(t, "gpt-5"));
    assert!(model_supports_reasoning(t, "gpt-5-codex"));
    assert!(model_supports_reasoning(t, "gpt-5-codex-high"));
}

#[test]
fn openai_unsupported() {
    let t = AgentProviderApiType::OpenAi;
    assert!(!model_supports_reasoning(t, "gpt-4o"));
    assert!(!model_supports_reasoning(t, "gpt-4-turbo"));
    assert!(!model_supports_reasoning(t, "gpt-3.5-turbo"));
}

#[test]
fn gemini_supported() {
    let t = AgentProviderApiType::Gemini;
    assert!(model_supports_reasoning(t, "gemini-2.5-pro"));
    assert!(model_supports_reasoning(t, "gemini-2.5-flash"));
    assert!(model_supports_reasoning(t, "gemini-3-pro"));
    assert!(model_supports_reasoning(t, "gemini-2.0-flash-thinking-exp"));
}

#[test]
fn gemini_unsupported() {
    let t = AgentProviderApiType::Gemini;
    assert!(!model_supports_reasoning(t, "gemini-1.5-pro"));
    assert!(!model_supports_reasoning(t, "gemini-1.5-flash"));
    assert!(!model_supports_reasoning(t, "gemini-2.0-flash"));
}

#[test]
fn deepseek_thinking_models_supported() {
    let t = AgentProviderApiType::DeepSeek;
    assert!(model_supports_reasoning(t, "deepseek-reasoner"));
    assert!(model_supports_reasoning(t, "deepseek-v4"));
    assert!(model_supports_reasoning(t, "deepseek-v4-flash"));
    assert!(model_supports_reasoning(t, "deepseek-thinking"));
    assert!(model_supports_reasoning(t, "deepseek-r1"));
    // 普通 chat 模型不带 thinking
    assert!(!model_supports_reasoning(t, "deepseek-chat"));
    assert!(!model_supports_reasoning(t, "deepseek-coder"));
}

#[test]
fn ollama_always_false() {
    assert!(!model_supports_reasoning(
        AgentProviderApiType::Ollama,
        "qwq-32b"
    ));
}

#[test]
fn requires_reasoning_echo_deepseek() {
    // DeepSeek api_type 一律 echo,不挑 model
    assert!(model_requires_reasoning_echo(
        AgentProviderApiType::DeepSeek,
        "deepseek-v4-flash"
    ));
    assert!(model_requires_reasoning_echo(
        AgentProviderApiType::DeepSeek,
        "deepseek-chat"
    ));
    assert!(model_requires_reasoning_echo(
        AgentProviderApiType::DeepSeek,
        "deepseek-reasoner"
    ));
}

#[test]
fn requires_reasoning_echo_kimi_via_openai() {
    let t = AgentProviderApiType::OpenAi;
    assert!(model_requires_reasoning_echo(t, "kimi-k2-thinking"));
    assert!(model_requires_reasoning_echo(t, "moonshot-v1-32k"));
    assert!(model_requires_reasoning_echo(
        AgentProviderApiType::OpenAiResp,
        "Kimi-Latest"
    ));
    // 普通 OpenAI 模型不 echo
    assert!(!model_requires_reasoning_echo(t, "gpt-5"));
    assert!(!model_requires_reasoning_echo(t, "o3-mini"));
}

#[test]
fn requires_reasoning_echo_deepseek_via_openai() {
    // DeepSeek 官方端点是 OpenAI-compatible 的,用户常把它配成 OpenAI api_type 的
    // BYOP provider。thinking 模型必须回 echo `reasoning_content`,否则 400。
    let t = AgentProviderApiType::OpenAi;
    assert!(model_requires_reasoning_echo(t, "deepseek-v4-flash"));
    assert!(model_requires_reasoning_echo(t, "deepseek-v4"));
    assert!(model_requires_reasoning_echo(t, "deepseek-reasoner"));
    assert!(model_requires_reasoning_echo(t, "deepseek-r1"));
    assert!(model_requires_reasoning_echo(t, "deepseek-thinking"));
    // 大小写不敏感
    assert!(model_requires_reasoning_echo(t, "DeepSeek-V4-Flash"));
    // OpenAiResp 同源
    assert!(model_requires_reasoning_echo(
        AgentProviderApiType::OpenAiResp,
        "deepseek-r1"
    ));
    // 非 thinking 的 DeepSeek 模型(deepseek-chat / deepseek-coder)走 OpenAI
    // 兼容路径时不进 thinking-mode 校验,无需 echo
    assert!(!model_requires_reasoning_echo(t, "deepseek-chat"));
    assert!(!model_requires_reasoning_echo(t, "deepseek-coder"));
}

#[test]
fn opus_4_7_variants_have_xhigh_and_max() {
    let v = model_reasoning_variants(AgentProviderApiType::Anthropic, "claude-opus-4-7-20260101");
    assert!(v.contains(&ReasoningEffortSetting::XHigh));
    assert!(v.contains(&ReasoningEffortSetting::Max));
    assert_eq!(v.first().copied(), Some(ReasoningEffortSetting::High));
    assert_eq!(v.last().copied(), Some(ReasoningEffortSetting::Off));
}

#[test]
fn opus_5_0_variants_treated_as_4_7_plus() {
    let v = model_reasoning_variants(AgentProviderApiType::Anthropic, "claude-opus-5-0");
    assert!(v.contains(&ReasoningEffortSetting::XHigh));
    assert!(v.contains(&ReasoningEffortSetting::Max));
}

#[test]
fn sonnet_4_6_variants_have_max_no_xhigh() {
    let v = model_reasoning_variants(AgentProviderApiType::Anthropic, "claude-sonnet-4-6");
    assert!(v.contains(&ReasoningEffortSetting::Max));
    assert!(!v.contains(&ReasoningEffortSetting::XHigh));
}

#[test]
fn sonnet_4_5_variants_legacy_no_max_no_xhigh() {
    let v = model_reasoning_variants(AgentProviderApiType::Anthropic, "claude-sonnet-4-5");
    assert!(!v.contains(&ReasoningEffortSetting::Max));
    assert!(!v.contains(&ReasoningEffortSetting::XHigh));
    assert!(v.contains(&ReasoningEffortSetting::High));
}

#[test]
fn claude_3_5_haiku_variants_empty() {
    let v = model_reasoning_variants(AgentProviderApiType::Anthropic, "claude-3-5-haiku-20241022");
    assert!(v.is_empty());
}

#[test]
fn gpt_5_variants_have_minimal_and_xhigh() {
    let v = model_reasoning_variants(AgentProviderApiType::OpenAi, "gpt-5");
    assert!(v.contains(&ReasoningEffortSetting::Minimal));
    assert!(v.contains(&ReasoningEffortSetting::XHigh));
    assert_eq!(v.first().copied(), Some(ReasoningEffortSetting::Medium));
}

#[test]
fn o3_variants_no_minimal_no_xhigh() {
    let v = model_reasoning_variants(AgentProviderApiType::OpenAi, "o3-mini");
    assert!(!v.contains(&ReasoningEffortSetting::Minimal));
    assert!(!v.contains(&ReasoningEffortSetting::XHigh));
    assert!(v.contains(&ReasoningEffortSetting::High));
}

#[test]
fn gpt_4o_variants_empty() {
    let v = model_reasoning_variants(AgentProviderApiType::OpenAi, "gpt-4o");
    assert!(v.is_empty());
}

#[test]
fn gemini_2_5_variants_three_levels() {
    let v = model_reasoning_variants(AgentProviderApiType::Gemini, "gemini-2.5-pro");
    assert_eq!(v.len(), 4); // Medium, Low, High, Off
    assert!(v.contains(&ReasoningEffortSetting::Off));
}

#[test]
fn gemini_1_5_variants_empty() {
    let v = model_reasoning_variants(AgentProviderApiType::Gemini, "gemini-1.5-pro");
    assert!(v.is_empty());
}

#[test]
fn deepseek_thinking_variants_two_levels_plus_off() {
    let v = model_reasoning_variants(AgentProviderApiType::DeepSeek, "deepseek-reasoner");
    // DeepSeek 官方:仅 high / max 两档 + Off
    assert_eq!(v.len(), 3);
    assert_eq!(v[0], ReasoningEffortSetting::High);
    assert_eq!(v[1], ReasoningEffortSetting::Max);
    assert_eq!(v[2], ReasoningEffortSetting::Off);
    // 不应暴露冗余别名
    assert!(!v.contains(&ReasoningEffortSetting::Medium));
    assert!(!v.contains(&ReasoningEffortSetting::Low));
    assert!(!v.contains(&ReasoningEffortSetting::XHigh));
}

#[test]
fn deepseek_chat_variants_empty() {
    assert!(model_reasoning_variants(AgentProviderApiType::DeepSeek, "deepseek-chat").is_empty());
}

#[test]
fn ollama_variants_empty() {
    assert!(model_reasoning_variants(AgentProviderApiType::Ollama, "qwq-32b").is_empty());
}

#[test]
fn default_reasoning_for_consistency() {
    // default 应等于 variants 列表第一项
    assert_eq!(
        default_reasoning_for(AgentProviderApiType::Anthropic, "claude-opus-4-7"),
        Some(ReasoningEffortSetting::High)
    );
    assert_eq!(
        default_reasoning_for(AgentProviderApiType::OpenAi, "gpt-5"),
        Some(ReasoningEffortSetting::Medium)
    );
    assert_eq!(
        default_reasoning_for(AgentProviderApiType::OpenAi, "gpt-4o"),
        None
    );
}

#[test]
fn supports_reasoning_consistent_with_variants() {
    // 单一来源:supports == !variants.is_empty()
    for (t, m) in [
        (AgentProviderApiType::Anthropic, "claude-opus-4-7"),
        (AgentProviderApiType::Anthropic, "claude-3-5-haiku"),
        (AgentProviderApiType::OpenAi, "gpt-5"),
        (AgentProviderApiType::OpenAi, "gpt-4o"),
        (AgentProviderApiType::Gemini, "gemini-2.5-pro"),
        (AgentProviderApiType::Gemini, "gemini-1.5-pro"),
        (AgentProviderApiType::DeepSeek, "deepseek-reasoner"),
    ] {
        assert_eq!(
            model_supports_reasoning(t, m),
            !model_reasoning_variants(t, m).is_empty(),
            "{t:?}/{m}"
        );
    }
}

#[test]
fn requires_reasoning_echo_domestic_thinking_models() {
    // 国产 OpenAI 兼容 thinking 模型必须 echo `reasoning_content`,
    // 否则服务端 400 `The reasoning_content in the thinking mode must be passed back`。
    // 测试在 OpenAi api_type 下命中(用户最常见的 BYOP 配法)。
    let t = AgentProviderApiType::OpenAi;
    // 小米 MiMo(本次 issue 触发模型)
    assert!(model_requires_reasoning_echo(t, "mimo-v2.5-pro"));
    assert!(model_requires_reasoning_echo(t, "mimo-vl-7b"));
    // 阿里 Qwen3 thinking / QwQ
    assert!(model_requires_reasoning_echo(
        t,
        "qwen3-235b-a22b-thinking-2507"
    ));
    assert!(model_requires_reasoning_echo(t, "qwq-32b-preview"));
    // 智谱 GLM thinking
    assert!(model_requires_reasoning_echo(t, "zai-glm-4.7"));
    assert!(model_requires_reasoning_echo(t, "glm-4.6-thinking"));
    assert!(model_requires_reasoning_echo(t, "glm-4.5-thinking"));
    // MiniMax / 混元 / 文心 / 阶跃 / 豆包 / Yi
    assert!(model_requires_reasoning_echo(t, "minimax-m1-80k"));
    assert!(model_requires_reasoning_echo(t, "hunyuan-t1-latest"));
    assert!(model_requires_reasoning_echo(t, "ernie-x1-turbo-32k"));
    assert!(model_requires_reasoning_echo(t, "step-r-mini"));
    assert!(model_requires_reasoning_echo(t, "doubao-1-5-thinking-pro"));
    assert!(model_requires_reasoning_echo(t, "yi-thinking-v1"));
    // OpenAiResp 同源
    let r = AgentProviderApiType::OpenAiResp;
    assert!(model_requires_reasoning_echo(r, "MiMo-V2.5-Pro"));
    assert!(model_requires_reasoning_echo(r, "Qwen3-Coder-Thinking"));
}

#[test]
fn reasoning_interleaved_field_for_domestic_models() {
    // model_reasoning_interleaved 必须返回 ReasoningContent(目前所有 INTERLEAVED_RULES
    // 都是 ReasoningContent;ReasoningDetails 是预留 enum 占位)。
    let t = AgentProviderApiType::OpenAi;
    assert_eq!(
        model_reasoning_interleaved(t, "mimo-v2.5-pro"),
        Some(ReasoningInterleavedField::ReasoningContent)
    );
    assert_eq!(
        model_reasoning_interleaved(t, "deepseek-v4-flash"),
        Some(ReasoningInterleavedField::ReasoningContent)
    );
    // DeepSeek api_type 全模型(包括非 thinking 的 chat / coder)都返回 ReasoningContent —
    // adapter 即 DeepSeek 专属,与 opencode `apiID.includes("deepseek") →
    // { field: "reasoning_content" }` 默认对齐。
    let d = AgentProviderApiType::DeepSeek;
    assert_eq!(
        model_reasoning_interleaved(d, "deepseek-chat"),
        Some(ReasoningInterleavedField::ReasoningContent)
    );
    // 无声明的模型 / 非 OpenAI 系 → None
    assert_eq!(model_reasoning_interleaved(t, "gpt-5"), None);
    assert_eq!(model_reasoning_interleaved(t, "gpt-4o"), None);
    assert_eq!(
        model_reasoning_interleaved(AgentProviderApiType::Anthropic, "claude-opus-4-7"),
        None
    );
    assert_eq!(
        model_reasoning_interleaved(AgentProviderApiType::Gemini, "gemini-2.5-pro"),
        None
    );
    assert_eq!(
        model_reasoning_interleaved(AgentProviderApiType::Ollama, "qwq-32b"),
        None
    );
}

#[test]
fn requires_reasoning_echo_strict_providers_excluded() {
    // OpenAI 官方 / Anthropic / Gemini / 普通 OpenAI 模型 → 不挂 reasoning_content,
    // 避免 Cerebras / Groq / OpenRouter 等 strict OpenAI provider 400 `wrong_api_format`
    // (zerx-lab/warp #25)。
    let t = AgentProviderApiType::OpenAi;
    assert!(!model_requires_reasoning_echo(t, "gpt-5"));
    assert!(!model_requires_reasoning_echo(t, "gpt-4o"));
    assert!(!model_requires_reasoning_echo(t, "o3-mini"));
    // 名字里既不含已知 thinking 子串又不是 DeepSeek api_type 的随便 BYOP 模型
    assert!(!model_requires_reasoning_echo(t, "llama-3.3-70b-instruct"));
    assert!(!model_requires_reasoning_echo(t, "mistral-large-2407"));
}

#[test]
fn runtime_latch_overrides_static_table() {
    // 任意未在 INTERLEAVED_RULES 内的国产/第三方 thinking 模型,
    // 一旦 stream 发过 reasoning chunk → 下一轮起自动 echo。
    // 用一个故意"不存在"的 model id 验证 latch 是真起作用的。
    let t = AgentProviderApiType::OpenAi;
    let exotic = "totally-new-thinking-model-2099";
    reset_reasoning_latch();
    assert!(
        !model_requires_reasoning_echo(t, exotic),
        "未 latch 前白名单外模型应不 echo"
    );
    note_reasoning_seen(t, exotic);
    assert!(
        model_requires_reasoning_echo(t, exotic),
        "latch 后必须 echo"
    );
    assert_eq!(
        model_reasoning_interleaved(t, exotic),
        Some(ReasoningInterleavedField::ReasoningContent)
    );
    // 大小写不敏感
    assert!(model_requires_reasoning_echo(
        t,
        "Totally-New-Thinking-Model-2099"
    ));
    // OpenAiResp 与 OpenAi 是独立 key —— 但同 endpoint 类别都应 latch 各自
    let r = AgentProviderApiType::OpenAiResp;
    assert!(
        !model_requires_reasoning_echo(r, exotic),
        "另一 api_type 不串"
    );
    note_reasoning_seen(r, exotic);
    assert!(model_requires_reasoning_echo(r, exotic));
    reset_reasoning_latch();
}

#[test]
fn runtime_latch_never_writes_for_strict_api_types() {
    // Anthropic / Gemini / Ollama 各自走原生 reasoning 通道,即使有人误调
    // note_reasoning_seen 也不能污染 latch(否则跨 api_type 共用 model_id
    // 可能在 OpenAi 路径误命中 —— 我们用 (api_type, id) 复合 key,本来就隔离,
    // 但语义上额外保险:这些 api_type 不进 latch)。
    reset_reasoning_latch();
    for at in [
        AgentProviderApiType::Anthropic,
        AgentProviderApiType::Gemini,
        AgentProviderApiType::Ollama,
        AgentProviderApiType::DeepSeek,
    ] {
        note_reasoning_seen(at, "some-model");
    }
    // 任何 OpenAi/OpenAiResp 查询都不应被这些 noise 命中
    assert!(!model_requires_reasoning_echo(
        AgentProviderApiType::OpenAi,
        "some-model"
    ));
    assert!(!model_requires_reasoning_echo(
        AgentProviderApiType::OpenAiResp,
        "some-model"
    ));
    reset_reasoning_latch();
}

#[test]
fn requires_reasoning_echo_others_false() {
    assert!(!model_requires_reasoning_echo(
        AgentProviderApiType::Anthropic,
        "claude-opus-4-7"
    ));
    assert!(!model_requires_reasoning_echo(
        AgentProviderApiType::Gemini,
        "gemini-2.5-pro"
    ));
    assert!(!model_requires_reasoning_echo(
        AgentProviderApiType::Ollama,
        "qwq-32b"
    ));
}

#[test]
fn think_tag_in_content_models() {
    // MiniMax M3 命中
    assert!(model_uses_think_tags_in_content("minimax-m3"));
    assert!(model_uses_think_tags_in_content("MiniMax-M3-80k"));
    assert!(model_uses_think_tags_in_content("MINIMAX-M3"));
    // MiniMax M1 不命中(使用 reasoning_content 字段)
    assert!(!model_uses_think_tags_in_content("minimax-m1"));
    // 其他 thinking 模型不命中(各自走 reasoning_content 字段)
    assert!(!model_uses_think_tags_in_content("deepseek-r1"));
    assert!(!model_uses_think_tags_in_content("gpt-5"));
    assert!(!model_uses_think_tags_in_content("qwen3-235b"));
    assert!(!model_uses_think_tags_in_content("kimi-k2-thinking"));
    // 普通非 thinking 模型不命中
    assert!(!model_uses_think_tags_in_content("gpt-4o"));
    assert!(!model_uses_think_tags_in_content("claude-opus-4-7"));
}
