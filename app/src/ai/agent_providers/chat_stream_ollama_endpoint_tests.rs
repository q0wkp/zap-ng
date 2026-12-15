// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn legacy_v1_default_base_url_is_rescued() {
    // 历史 default_base_url 曾是 `http://localhost:11434/v1/` 并已持久化到存量
    // settings;normalize 必须把 `/v1` 剥回 host 根,否则拼成 `/v1/api/chat` 404。
    assert_eq!(
        normalize_endpoint_url(AgentProviderApiType::Ollama, "http://localhost:11434/v1/"),
        "http://localhost:11434/"
    );
}

#[test]
fn host_only_passes_through_with_trailing_slash() {
    assert_eq!(
        normalize_endpoint_url(AgentProviderApiType::Ollama, "http://localhost:11434"),
        "http://localhost:11434/"
    );
}

#[test]
fn custom_path_is_preserved() {
    assert_eq!(
        normalize_endpoint_url(AgentProviderApiType::Ollama, "http://box:11434/ollama"),
        "http://box:11434/ollama/"
    );
}
