//! Turns the attachments on a follow-up prompt into ACP prompt content.
//!
//! Follow-up prompts carry ZapNG's [`AIAgentAttachment`] values; the agent only understands
//! `ContentBlock`s. Inline text and document content become their own text blocks, and local
//! file references are handed over as resource links, which every ACP agent accepts (unlike
//! inline images, which agents opt into through `promptCapabilities`). Attachments that need a
//! server download or the terminal's block contents are logged and left out.
use std::path::Path;

use url::Url;

use super::protocol::ContentBlock;
use crate::ai::agent::AIAgentAttachment;

/// Turns a follow-up prompt's attachments into prompt content.
pub(super) struct AttachmentResolver;

impl AttachmentResolver {
    pub(super) fn new() -> Self {
        Self
    }

    /// Builds the prompt content for `text` plus `attachments`.
    pub(super) async fn prompt_content(
        &self,
        text: String,
        attachments: Vec<AIAgentAttachment>,
    ) -> Vec<ContentBlock> {
        prompt_content(text, attachments)
    }
}

/// Orders the prompt as the user's text followed by each attachment, so agents that
/// concatenate text blocks read the instruction before its supporting context.
pub(super) fn prompt_content(text: String, attachments: Vec<AIAgentAttachment>) -> Vec<ContentBlock> {
    let mut blocks = vec![ContentBlock::Text { text }];
    for attachment in attachments {
        match attachment {
            AIAgentAttachment::PlainText(content)
            | AIAgentAttachment::DocumentContent { content, .. } => {
                blocks.push(ContentBlock::Text {
                    text: format!("<attached_text>\n{content}\n</attached_text>"),
                });
            }
            AIAgentAttachment::FilePathReference {
                file_name,
                file_path,
                ..
            } => {
                blocks.push(ContentBlock::ResourceLink {
                    uri: file_uri(Path::new(&file_path)),
                    name: Some(file_name),
                });
            }
            other => log::warn!(
                "Ignoring an attachment on an ACP follow-up that has no local content: {other:?}"
            ),
        }
    }
    blocks
}

/// `Url::from_file_path` only accepts absolute paths; local references are absolute, so the
/// fallback exists for callers handing in something else.
fn file_uri(path: &Path) -> String {
    Url::from_file_path(path)
        .map(String::from)
        .unwrap_or_else(|()| format!("file://{}", path.display()))
}

#[cfg(test)]
#[path = "attachments_tests.rs"]
mod tests;
