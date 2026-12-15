// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn host_only_gets_v1_prefix() {
    assert_eq!(
        normalize_endpoint_url(AgentProviderApiType::Anthropic, "https://api.anthropic.com"),
        "https://api.anthropic.com/v1/"
    );
}

#[test]
fn strips_trailing_messages_path() {
    assert_eq!(
        normalize_endpoint_url(
            AgentProviderApiType::Anthropic,
            "https://api.anthropic.com/v1/messages"
        ),
        "https://api.anthropic.com/v1/"
    );
}

#[test]
fn strips_messages_even_when_api_type_openai_but_host_is_anthropic() {
    assert_eq!(
        normalize_endpoint_url(
            AgentProviderApiType::OpenAi,
            "https://api.anthropic.com/v1/messages"
        ),
        "https://api.anthropic.com/v1/"
    );
}
