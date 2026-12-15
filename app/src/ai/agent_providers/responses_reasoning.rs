// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Encrypted reasoning of the OpenAI Responses API, and Gemini's thought signatures, kept with
//! the conversation.
//!
//! BYOP sends Responses requests with `store: false`, so the provider keeps no state between
//! them, and asks for `reasoning.encrypted_content`. genai hands each reasoning item of a
//! response back as a thought signature holding the whole item. They are kept in the
//! `server_message_data` of a reasoning message without text, saved with the conversation, and
//! sent back in front of the assistant output they came with on the next request. Without them
//! the model sees none of its earlier reasoning after each tool call and has to reason again:
//! worse answers, fewer prompt cache hits, more tokens.
//!
//! Gemini hands back its reasoning the same way, as opaque thought signatures. They are kept
//! alike and sent back with the turn's first tool call, where Gemini's response carried them
//! (with the turn's text when it made no call).
//!
//! The items are sent back only to the endpoint and model that produced them: another endpoint
//! cannot decrypt them, and a request carrying items it cannot read fails as a whole.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Whose reasoning a scope keeps, which says how it is stored and sent back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReasoningFormat {
    /// Reasoning items of the OpenAI Responses API, each a JSON object.
    ResponsesItems,
    /// Gemini's thought signatures, opaque strings.
    GeminiSignatures,
}

impl ReasoningFormat {
    /// The key that marks `server_message_data` as holding reasoning of this format.
    fn data_key(self) -> &'static str {
        match self {
            Self::ResponsesItems => "openai_responses_reasoning",
            Self::GeminiSignatures => "gemini_thought_signatures",
        }
    }
}

/// Where reasoning came from, and where it may be sent back to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReasoningScope {
    format: ReasoningFormat,
    endpoint: String,
    model: String,
}

impl ReasoningScope {
    /// The scope of the OpenAI Responses API's reasoning items.
    pub(super) fn new(endpoint: &str, model: &str) -> Self {
        Self::with_format(ReasoningFormat::ResponsesItems, endpoint, model)
    }

    /// The scope of the reasoning a request through `adapter` gets back, or `None` when that
    /// adapter's reasoning is not kept.
    pub(super) fn for_adapter(
        adapter: genai::adapter::AdapterKind,
        endpoint: &str,
        model: &str,
    ) -> Option<Self> {
        let format = match adapter {
            genai::adapter::AdapterKind::OpenAIResp => ReasoningFormat::ResponsesItems,
            genai::adapter::AdapterKind::Gemini => ReasoningFormat::GeminiSignatures,
            _ => return None,
        };
        Some(Self::with_format(format, endpoint, model))
    }

    fn with_format(format: ReasoningFormat, endpoint: &str, model: &str) -> Self {
        Self {
            format,
            endpoint: endpoint.trim().trim_end_matches('/').to_owned(),
            model: model.trim().to_owned(),
        }
    }

    /// Whether the reasoning goes back with the turn's first tool call rather than in front
    /// of the turn's first assistant message.
    pub(super) fn goes_with_tool_calls(&self) -> bool {
        self.format == ReasoningFormat::GeminiSignatures
    }
}

#[derive(Serialize, Deserialize)]
struct StoredReasoning {
    endpoint: String,
    model: String,
    items: Vec<Value>,
}

/// The `server_message_data` that keeps the reasoning of one response, given as the thought
/// signatures genai captured, or `None` when there is none to keep (for the Responses API, when
/// none of them is a reasoning item).
pub(super) fn encode(scope: &ReasoningScope, signatures: &[String]) -> Option<String> {
    let items: Vec<Value> = match scope.format {
        ReasoningFormat::ResponsesItems => signatures
            .iter()
            .filter_map(|signature| serde_json::from_str::<Value>(signature).ok())
            .filter(|item| item.get("type").and_then(Value::as_str) == Some("reasoning"))
            .collect(),
        ReasoningFormat::GeminiSignatures => signatures
            .iter()
            .filter(|signature| !signature.trim().is_empty())
            .map(|signature| Value::String(signature.clone()))
            .collect(),
    };
    if items.is_empty() {
        return None;
    }
    let stored = StoredReasoning {
        endpoint: scope.endpoint.clone(),
        model: scope.model.clone(),
        items,
    };
    serde_json::to_string(&serde_json::json!({ scope.format.data_key(): stored })).ok()
}

/// The thought signatures to send back from a message's `server_message_data`, in the order
/// the response gave them; empty when the data holds no reasoning of the scope's format or
/// holds that of another endpoint or model.
pub(super) fn decode(server_message_data: &str, scope: &ReasoningScope) -> Vec<String> {
    let data = server_message_data.trim();
    if data.is_empty() {
        return Vec::new();
    }
    let Ok(mut value) = serde_json::from_str::<Value>(data) else {
        return Vec::new();
    };
    let Some(stored) = value
        .get_mut(scope.format.data_key())
        .map(Value::take)
        .and_then(|stored| serde_json::from_value::<StoredReasoning>(stored).ok())
    else {
        return Vec::new();
    };
    if stored.endpoint != scope.endpoint || stored.model != scope.model {
        return Vec::new();
    }
    match scope.format {
        ReasoningFormat::ResponsesItems => stored
            .items
            .iter()
            .filter_map(|item| serde_json::to_string(item).ok())
            .collect(),
        ReasoningFormat::GeminiSignatures => stored
            .items
            .iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect(),
    }
}

#[cfg(test)]
#[path = "responses_reasoning_tests.rs"]
mod tests;
