// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use genai::chat::{ChatMessage, ChatRole};

use super::*;

/// 构造一个典型的多轮对话 messages 序列:
/// system + user_1 + assistant_1 + user_2 + assistant_2 + user_3
/// (末尾是 user,与 `ensure_ends_with_user` 输出一致)。
fn build_three_turn_conversation() -> Vec<ChatMessage> {
    vec![
        ChatMessage::system(
            "You are a helpful coding assistant for ZapNG BYOP.\n\
                 Guidelines: be concise, prefer code over prose.",
        ),
        ChatMessage::user("What is rust borrow checker?"),
        ChatMessage::assistant("It enforces ownership rules at compile time."),
        ChatMessage::user("Show me a code example"),
        ChatMessage::assistant("```rust\nfn main() { let s = String::new(); }\n```"),
        ChatMessage::user("Explain the lifetime in that code"),
    ]
}

fn extract_cache_control(msg: &ChatMessage) -> Option<CacheControl> {
    // ChatMessage 的 cache_control 在 `options.cache_control` 上。
    msg.options.as_ref().and_then(|o| o.cache_control.clone())
}

fn cache_signature(msgs: &[ChatMessage]) -> Vec<(usize, ChatRole, Option<CacheControl>)> {
    msgs.iter()
        .enumerate()
        .map(|(i, m)| (i, m.role.clone(), extract_cache_control(m)))
        .collect()
}

/// **P0-4 主要验收**:apply_caching_anthropic 在同一输入上重复调用
/// 产出的 cache 标记位置与 TTL 必须 byte-equal。
#[test]
fn apply_caching_anthropic_is_deterministic() {
    let mut a = build_three_turn_conversation();
    let mut b = build_three_turn_conversation();
    apply_caching_anthropic(&mut a);
    apply_caching_anthropic(&mut b);
    assert_eq!(
        cache_signature(&a),
        cache_signature(&b),
        "同输入 × 多次调用 cache 标记必须一致"
    );
}

/// **TTL 混合策略验收**:system 走 1h(静态前缀),非 system 走 5m(会话尾)。
/// 顺序 system(1h) → messages(5m) 满足 Anthropic 排序约束,且对外部注入 5m 免疫。
#[test]
fn anthropic_cache_uses_mixed_ttl() {
    let mut msgs = build_three_turn_conversation();
    apply_caching_anthropic(&mut msgs);
    let tagged: Vec<_> = msgs
        .iter()
        .filter(|m| extract_cache_control(m).is_some())
        .collect();
    assert!(!tagged.is_empty(), "必须至少打一个 breakpoint");
    for m in &tagged {
        let cc = extract_cache_control(m).unwrap();
        let expected = if matches!(m.role, ChatRole::System) {
            CacheControl::Ephemeral1h
        } else {
            CacheControl::Ephemeral5m
        };
        assert_eq!(cc, expected, "role={:?} 的 TTL 不匹配预期", m.role);
    }
}

/// **P0-4 覆盖面验收**:opencode 路子 first 2 system + last 2 non-system。
/// 多轮对话(1 个 system + 5 个 non-system)应该打上 1+2=3 个标记。
#[test]
fn anthropic_marks_first_2_system_and_last_2_non_system() {
    let mut msgs = build_three_turn_conversation();
    apply_caching_anthropic(&mut msgs);
    let tagged_indices: Vec<usize> = msgs
        .iter()
        .enumerate()
        .filter(|(_, m)| extract_cache_control(m).is_some())
        .map(|(i, _)| i)
        .collect();
    // 验证 system(idx=0) 与末尾 2 个 non-system(idx=4, idx=5)都被打上。
    assert!(tagged_indices.contains(&0), "首 system 未被标记");
    assert!(tagged_indices.contains(&4), "倒数第 2 条未被标记");
    assert!(tagged_indices.contains(&5), "末条未被标记");
    assert_eq!(
        tagged_indices.len(),
        3,
        "总计 3 个 breakpoint(1 system + 2 tail)"
    );
}

/// **模拟多轮对话中的缓存 prefix 稳定性**:
/// turn N 的 messages 是 turn N-1 的 messages + (N-1 轮 assistant) + (新 user)。
/// 起始部分的 cache 标记(system + 中间轮)不应随轮数增长而漂移。
#[test]
fn cache_marks_stable_as_conversation_grows() {
    // turn 1
    let mut t1 = vec![ChatMessage::system("sys"), ChatMessage::user("q1")];
    apply_caching_anthropic(&mut t1);
    let sys_t1_cc = extract_cache_control(&t1[0]);

    // turn 2:增加 assistant_1 + user_2
    let mut t2 = vec![
        ChatMessage::system("sys"),
        ChatMessage::user("q1"),
        ChatMessage::assistant("a1"),
        ChatMessage::user("q2"),
    ];
    apply_caching_anthropic(&mut t2);
    let sys_t2_cc = extract_cache_control(&t2[0]);

    // 首 system 的 cache_control 跨轮一致 → 表示上游哈希不变 → 后续会命中。
    assert_eq!(
        sys_t1_cc, sys_t2_cc,
        "首 system breakpoint 的 TTL/位置跨轮应一致"
    );
    // turn 1 的 user 位置被打(末尾),turn 2 不再被打。
    assert!(extract_cache_control(&t1[1]).is_some());
    assert!(
        extract_cache_control(&t2[1]).is_none(),
        "turn 2 的旧 user 不再是 tail"
    );
}

/// **build_chat_options 输出确定性**(同输入跨调用结果一致)。
/// prompt cache 命中的最低门槛 \u{2014} 哈希位级一致。
#[test]
fn openai_chat_options_is_deterministic() {
    use crate::settings::ReasoningEffortSetting as R;
    let make = || {
        build_chat_options(
            AgentProviderApiType::OpenAi,
            "https://api.openai.com/v1/",
            "gpt-5-mini",
            R::Auto,
            vec![],
            Some("conv-abc-123"),
        )
    };
    let a = make();
    let b = make();
    assert_eq!(a.prompt_cache_key, b.prompt_cache_key);
    assert_eq!(a.cache_control, b.cache_control);
}

/// **opencode 兼容白名单 provider**(api.openai.com / *.openai.azure.com /
/// openrouter.ai / api.venice.ai / opencode.ai/zen)→ 下发 prompt_cache_key,
/// 且 **永远不下发 cache_control**(对应 prompt_cache_retention 字段;
/// opencode 仓库不使用该字段)。
#[test]
fn whitelisted_provider_emits_prompt_cache_key_only() {
    use crate::settings::ReasoningEffortSetting as R;
    // 选 5 个白名单代表 URL,每个都覆盖到 api_type=OpenAi 的判定分支。
    let whitelisted = [
        "https://api.openai.com/v1/",
        "https://my-resource.openai.azure.com/openai/v1/",
        "https://openrouter.ai/api/v1/",
        "https://api.venice.ai/api/v1/",
        "https://opencode.ai/zen/v1/",
    ];
    for url in whitelisted {
        let opts = build_chat_options(
            AgentProviderApiType::OpenAi,
            url,
            "gpt-5-mini",
            R::Auto,
            vec![],
            Some("conv-1"),
        );
        assert_eq!(
            opts.prompt_cache_key.as_deref(),
            Some("conv-1"),
            "{url}: 白名单 provider 应下发 prompt_cache_key=conversation_id"
        );
        assert!(
            opts.cache_control.is_none(),
            "{url}: cache_control 永远不发(opencode 不使用 prompt_cache_retention)"
        );
    }
}

/// **#126 回归**:OpenAi api_type 但 base_url 不在白名单(OpenCode Go
/// 中转 Kimi / GLM、vLLM、lm-studio、DashScope、Moonshot、智谱原生 等)
/// → 既不下发 cache_control,也不下发 prompt_cache_key。
///
/// 对齐 opencode `options()` 函数:除 openai/azure/openrouter/venice/opencode
/// 五个 providerID 之外,任何 provider 都不设 promptCacheKey。
#[test]
fn non_whitelisted_provider_emits_nothing() {
    use crate::settings::ReasoningEffortSetting as R;
    // issue #126 正文 + 用户后续 comment 的两个具体例子,加上其他主流
    // OpenAI 兼容中转。每个 URL 都不应下发任何 cache 字段。
    let byop_urls = [
        ("https://opencode.go/v1/", "kimi-k2.6"),
        ("https://opencode.go/v1/", "glm-5.1"),
        ("https://api.moonshot.cn/v1/", "kimi-k2"),
        ("https://open.bigmodel.cn/api/paas/v4/", "glm-4.6"),
        (
            "https://dashscope.aliyuncs.com/compatible-mode/v1/",
            "qwen-max",
        ),
        ("http://localhost:1234/v1/", "local-model"),
    ];
    for (url, model) in byop_urls {
        let opts = build_chat_options(
            AgentProviderApiType::OpenAi,
            url,
            model,
            R::Auto,
            vec![],
            Some("conv-byop"),
        );
        assert!(
            opts.cache_control.is_none(),
            "{url}: 非白名单不应下发 cache_control"
        );
        assert!(
            opts.prompt_cache_key.is_none(),
            "{url}: 非白名单不应下发 prompt_cache_key"
        );
    }
}

/// OpenAiResp api_type 走同一份判定逻辑(genai openai_resp adapter 序列化
/// 同样的字段),白名单内下发 / 非白名单屏蔽。
#[test]
fn openai_resp_follows_same_whitelist() {
    use crate::settings::ReasoningEffortSetting as R;
    let on_whitelist = build_chat_options(
        AgentProviderApiType::OpenAiResp,
        "https://api.openai.com/v1/",
        "gpt-5",
        R::Auto,
        vec![],
        Some("conv-resp"),
    );
    assert_eq!(on_whitelist.prompt_cache_key.as_deref(), Some("conv-resp"));
    assert!(on_whitelist.cache_control.is_none());

    let off_whitelist = build_chat_options(
        AgentProviderApiType::OpenAiResp,
        "https://custom.relay/v1/",
        "gpt-5",
        R::Auto,
        vec![],
        Some("conv-resp"),
    );
    assert!(off_whitelist.prompt_cache_key.is_none());
    assert!(off_whitelist.cache_control.is_none());
}

/// **conversation_id 为空跳过 prompt_cache_key**(避免跨会话误挂路由)。
#[test]
fn openai_empty_conversation_id_skips_cache_key() {
    use crate::settings::ReasoningEffortSetting as R;
    let opts = build_chat_options(
        AgentProviderApiType::OpenAi,
        "https://api.openai.com/v1/",
        "gpt-5",
        R::Auto,
        vec![],
        Some(""),
    );
    assert!(
        opts.prompt_cache_key.is_none(),
        "空 conversation_id 应跳过 prompt_cache_key"
    );
    assert!(opts.cache_control.is_none(), "cache_control 永远不发");
}

/// **Anthropic 路径 build_chat_options 不下发 cache_control**
/// (Anthropic 走 per-message,不走 ChatOptions 级)。
#[test]
fn anthropic_chat_options_no_cache_control() {
    use crate::settings::ReasoningEffortSetting as R;
    let opts = build_chat_options(
        AgentProviderApiType::Anthropic,
        "https://api.anthropic.com/v1/",
        "claude-opus-4-7",
        R::Auto,
        vec![],
        Some("conv-3"),
    );
    assert!(
        opts.cache_control.is_none(),
        "Anthropic 的 ChatOptions 不能带 cache_control(走 per-message)"
    );
    assert!(
        opts.prompt_cache_key.is_none(),
        "Anthropic 不走 prompt_cache_key"
    );
}

/// **DeepSeek / Gemini / Ollama 服务端隐式缓存,不下发 cache_control**。
#[test]
fn implicit_cache_providers_no_cache_control() {
    use crate::settings::ReasoningEffortSetting as R;
    for api in [
        AgentProviderApiType::DeepSeek,
        AgentProviderApiType::Gemini,
        AgentProviderApiType::Ollama,
    ] {
        let opts = build_chat_options(
            api,
            "https://example.com/v1/",
            "some-model",
            R::Auto,
            vec![],
            Some("conv"),
        );
        assert!(
            opts.cache_control.is_none(),
            "{api:?} 不应下发 cache_control"
        );
    }
}
