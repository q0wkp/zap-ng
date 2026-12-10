use super::*;

#[test]
fn round_trip() {
    let id = encode("uuid-123", "deepseek-chat");
    assert_eq!(id.as_str(), "byop:uuid-123:deepseek-chat");
    assert_eq!(
        decode(&id),
        Some(("uuid-123".to_owned(), "deepseek-chat".to_owned()))
    );
}

#[test]
fn model_id_with_colon_is_preserved() {
    // 例如 OpenRouter 的 "anthropic/claude-3-haiku" 不含冒号,
    // 但部分网关可能用 "vendor:model:variant"。我们只在第一个冒号处 split,
    // 余下部分整体作为 model_id。
    let id = encode("uuid-1", "vendor:model:v2");
    assert_eq!(
        decode(&id),
        Some(("uuid-1".to_owned(), "vendor:model:v2".to_owned()))
    );
}

#[test]
fn non_byop_returns_none() {
    let id = LLMId::from("gpt-5.2");
    assert_eq!(decode(&id), None);
    assert!(!is_byop(&id));
}

#[test]
fn missing_parts_returns_none() {
    assert_eq!(decode(&LLMId::from("byop:")), None);
    assert_eq!(decode(&LLMId::from("byop:uuid")), None); // 没冒号
    assert_eq!(decode(&LLMId::from("byop::model")), None); // 空 provider_id
    assert_eq!(decode(&LLMId::from("byop:uuid:")), None); // 空 model_id
}
