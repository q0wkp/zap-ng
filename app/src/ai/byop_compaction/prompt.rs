//! The summary request's final instruction and the checkpoint frame.
//!
//! Both texts are copied verbatim from dsh-compaction-basic (`README.md`, "Auxiliary summarizer
//! request" and "Conversation checkpoint preamble"). dsh is MIT licensed; the texts are used
//! under that license. Do not "improve" them: they are part of the cache-stable contract, and a
//! wording change costs the cached instruction prefix.

/// The checkpoint preamble that introduces a summary in the conversation.
pub const CHECKPOINT_PREAMBLE: &str = "This is an automatically generated checkpoint condensing an earlier span of the conversation to free up context. Treat the captured context as established background and build on it without restating it. Continue the task directly from the messages that follow, without acknowledging this checkpoint.";

/// The instruction appended as the final user message of a summary request.
pub const COMPACTION_INSTRUCTION: &str = r#"You are now acting as a compaction engine for this AI coding assistant. Condense the conversation ABOVE into a structured checkpoint that lets another model resume the work with no loss of essential context.

Output EXACTLY the Markdown structure below: keep every section, in order. Use terse bullets, not prose paragraphs. Write "(none)" for an empty section — never drop a section.

## Primary Request and Intent
- [the user's original and evolving goals; quote verbatim where the exact wording matters]

## Key Technical Concepts
- [technologies, frameworks, patterns, and conventions in play]

## Files and Code
- [exact path: why it matters, key changes or snippets]

## Errors and Fixes
- [error: how it was resolved, plus any related user feedback]

## Pending Jobs
- [explicitly requested work not yet completed]

## Current Work
- [precisely what was in progress at this checkpoint]

## Next Step
- [the single next action, directly in line with the most recent request, or "(none)"]

## Critical Context
- [decisions and their rationale, constraints, user preferences, open questions, data needed to continue]

Rules:
- Write concise English engineering prose. Preserve exact file paths, commands, error strings, identifiers, numeric values, function signatures, and syntax fragments.
- Capture user feedback and explicit instructions faithfully, especially corrections.
- Do NOT mention this summarization request or that the context was compacted.
- Output only the checkpoint text: do not call any tool or take any other action.
- If the conversation already contains a <compacted-summary> block, it is a PRIOR checkpoint. Do not copy it forward verbatim: preserve still-true facts, drop stale ones, and merge newer information into a single consolidated summary under the same structure."#;

/// The instruction, with an optional user-supplied `/compact <instructions>` argument appended
/// after it. The template itself never changes.
pub fn build_prompt(extra_instructions: Option<&str>) -> String {
    match extra_instructions.filter(|extra| !extra.trim().is_empty()) {
        Some(extra) => format!(
            "{COMPACTION_INSTRUCTION}\n\nAdditional instructions from the user:\n{}",
            extra.trim()
        ),
        None => COMPACTION_INSTRUCTION.to_owned(),
    }
}

/// Frame a summary the way dsh does: the checkpoint preamble, then the summary inside
/// `<compacted-summary>` tags. This replaces the oldest balanced span of the history.
pub fn frame_checkpoint(summary: &str) -> String {
    format!(
        "{CHECKPOINT_PREAMBLE}\n\n<compacted-summary>\n{}\n</compacted-summary>",
        summary.trim()
    )
}
