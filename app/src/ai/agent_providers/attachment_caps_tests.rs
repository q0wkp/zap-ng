use super::*;

#[test]
fn openai_4o_supports_image_and_pdf() {
    // 走 fallback 规则:测试环境 models.dev catalog 未加载,lookup_caps 返回 None。
    let caps = caps_for_by_substring(AgentProviderApiType::OpenAi, "gpt-4o-2024-08-06");
    assert!(caps.images);
    assert!(caps.pdf);
    assert!(!caps.audio);
}

#[test]
fn openai_3_5_text_only() {
    let caps = caps_for_by_substring(AgentProviderApiType::OpenAi, "gpt-3.5-turbo");
    assert!(caps.is_text_only());
}

#[test]
fn claude_sonnet_supports_image_and_pdf() {
    let caps = caps_for_by_substring(AgentProviderApiType::Anthropic, "claude-sonnet-4-5");
    assert!(caps.images);
    assert!(caps.pdf);
}

#[test]
fn gemini_2_5_full_multimodal() {
    let caps = caps_for_by_substring(AgentProviderApiType::Gemini, "gemini-2.5-pro");
    assert!(caps.images);
    assert!(caps.pdf);
    assert!(caps.audio);
}

#[test]
fn ollama_default_text_only() {
    let caps = caps_for_by_substring(AgentProviderApiType::Ollama, "qwen2.5:7b");
    assert!(caps.is_text_only());
}

#[test]
fn ollama_vision_models_get_images() {
    let caps = caps_for_by_substring(AgentProviderApiType::Ollama, "llava:13b");
    assert!(caps.images);
    assert!(!caps.pdf);
}

#[test]
fn deepseek_chat_text_only() {
    let caps = caps_for_by_substring(AgentProviderApiType::DeepSeek, "deepseek-chat");
    assert!(caps.is_text_only());
}

#[test]
fn supports_mime_routing() {
    let full = AttachmentCaps {
        images: true,
        pdf: true,
        audio: true,
    };
    assert!(full.supports_mime("image/png"));
    assert!(full.supports_mime("application/pdf"));
    assert!(full.supports_mime("audio/mp3"));
    assert!(!full.supports_mime("application/zip"));
    assert!(!full.supports_mime("text/plain"));
}
