//! 压缩核心算法 — 跟随 dsh-compaction-basic 的按单位切分、按 token 预算保留尾部。
//!
//! 与 warp 的具体消息类型解耦:对外通过 [`MessageRef`] trait 抽象,
//! 真实实现见 `super::message_view`。
use std::hash::Hash;

use super::CompactionConfig;
use super::consts::{TRIM_HEAD_CHARS, TRIM_MARKER, TRIM_TAIL_CHARS, TRIM_THRESHOLD_CHARS};
use super::overflow::{ModelLimit, retain_tokens};

/// 消息的角色 — 用于 turn 检测与 select。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
    Tool,
}

/// 单条 tool 输出的元信息(trim 决策需要)。
#[derive(Debug, Clone)]
pub struct ToolOutputRef<CallId> {
    pub call_id: CallId,
    pub tool_name: String,
    /// 文本的 Unicode code point 数。
    pub output_size: usize,
    pub completed: bool,
    /// 已被 trim 标记,继续遍历时遇到要 break。
    pub already_compacted: bool,
}

/// 抽象的消息引用 — algorithm 只与本 trait 交互,与 warp 类型解耦。
pub trait MessageRef {
    type Id: Clone + Eq + Hash;
    type CallId: Clone + Eq + Hash;

    fn id(&self) -> Self::Id;
    fn role(&self) -> Role;

    /// user message 是否承载了一次 compaction 触发标记。
    fn is_compaction_marker(&self) -> bool;

    /// assistant message 是否是摘要本身。
    fn is_summary(&self) -> bool;

    /// 单条消息的 token 估算 — 实现可用 `serde_json` + `super::token::estimate`。
    fn estimate_size(&self) -> usize;

    /// 这条消息内的所有 tool outputs(trim 用)。assistant message 才会有。
    fn tool_outputs(&self) -> Vec<ToolOutputRef<Self::CallId>>;

    /// The ids of the tool calls this message carries, for keeping a summary cut balanced.
    fn tool_call_ids(&self) -> Vec<Self::CallId> {
        Vec::new()
    }

    /// The call id of the tool result this message carries, for the same balance check.
    fn tool_result_call_id(&self) -> Option<Self::CallId> {
        None
    }
}

/// `compaction.ts:76-80` 类型对应。
#[derive(Debug, Clone)]
pub struct Turn<Id> {
    pub start: usize,
    pub end: usize,
    pub id: Id,
}

/// `compaction.ts:82-85`。
#[derive(Debug, Clone)]
pub struct Tail<Id> {
    pub start: usize,
    pub id: Id,
}

/// `select` 返回值:`head` 是要送给摘要 LLM 的范围,`tail_start_id` 是保留段起点。
#[derive(Debug, Clone)]
pub struct SelectResult<Id> {
    pub head_end: usize,
    pub tail_start_id: Option<Id>,
}

/// A turn is one user message and everything after it up to the next user message.
pub fn turns<M: MessageRef>(messages: &[M]) -> Vec<Turn<M::Id>> {
    let mut result: Vec<Turn<M::Id>> = Vec::new();
    let n = messages.len();
    for (i, msg) in messages.iter().enumerate() {
        if msg.role() != Role::User {
            continue;
        }
        if msg.is_compaction_marker() {
            continue;
        }
        result.push(Turn {
            start: i,
            end: n,
            id: msg.id(),
        });
    }
    let len = result.len();
    if len > 1 {
        for i in 0..len - 1 {
            result[i].end = result[i + 1].start;
        }
    }
    result
}

/// 在 turn 内部找第一个能塞进 budget 的切点。
fn split_turn<M, EstFn>(
    messages: &[M],
    turn: &Turn<M::Id>,
    budget: usize,
    estimate: &EstFn,
) -> Option<Tail<M::Id>>
where
    M: MessageRef,
    EstFn: Fn(&[M]) -> usize,
{
    if budget == 0 {
        return None;
    }
    if turn.end.saturating_sub(turn.start) <= 1 {
        return None;
    }
    let mut start = turn.start + 1;
    while start < turn.end {
        let size = estimate(&messages[start..turn.end]);
        if size > budget {
            start += 1;
            continue;
        }
        return Some(Tail {
            start,
            id: messages[start].id(),
        });
    }
    None
}

/// Select the oldest balanced span to summarize, keeping the newest `retain` tokens verbatim.
///
/// The retained tail is a share of the window (`retain_ratio` of `W - O`), not a number of
/// turns: turns are kept whole while they fit, and the newest turn is split at a message
/// boundary when it alone is larger than the budget.
pub fn select<M, EstFn>(
    messages: &[M],
    cfg: &CompactionConfig,
    model: ModelLimit,
    estimate_slice: EstFn,
) -> SelectResult<M::Id>
where
    M: MessageRef,
    EstFn: Fn(&[M]) -> usize,
{
    let budget = retain_tokens(cfg, model);
    let all = turns(messages);
    if all.is_empty() {
        return SelectResult {
            head_end: messages.len(),
            tail_start_id: None,
        };
    }

    let mut total: usize = 0;
    let mut keep: Option<Tail<M::Id>> = None;
    for turn in all.iter().rev() {
        let size = estimate_slice(&messages[turn.start..turn.end]);
        if total + size <= budget {
            total += size;
            keep = Some(Tail {
                start: turn.start,
                id: turn.id.clone(),
            });
            continue;
        }
        let remaining = budget.saturating_sub(total);
        if let Some(split) = split_turn(messages, turn, remaining, &estimate_slice) {
            keep = Some(split);
        }
        // The first turn that does not fit ends the retained tail.
        break;
    }

    match keep {
        None => SelectResult {
            head_end: messages.len(),
            tail_start_id: None,
        },
        Some(t) if t.start == 0 => SelectResult {
            head_end: messages.len(),
            tail_start_id: None,
        },
        Some(t) => {
            let head_end = balance_head_end(messages, t.start);
            if head_end == 0 {
                SelectResult {
                    head_end: messages.len(),
                    tail_start_id: None,
                }
            } else {
                let tail_start_id = messages.get(head_end).map(MessageRef::id).or(Some(t.id));
                SelectResult {
                    head_end,
                    tail_start_id,
                }
            }
        }
    }
}

/// Move a summary cut back until no tool call crosses it: a tool call in the summarized head and
/// its result in the retained tail (or the reverse) would leave an unbalanced unit. dsh snaps
/// region edges to a tool-pairing-balanced boundary for the same reason.
fn balance_head_end<M: MessageRef>(messages: &[M], head_end: usize) -> usize {
    let mut cut = head_end;
    loop {
        if cut == 0 || cut >= messages.len() {
            return cut;
        }
        // The tail starts with a result whose call is in the head.
        if let Some(call_id) = messages[cut].tool_result_call_id()
            && let Some(position) = (0..cut)
                .rev()
                .find(|&index| messages[index].tool_call_ids().contains(&call_id))
        {
            cut = position;
            continue;
        }
        // The head ends with a call whose result is in the tail.
        let last_call_ids = messages[cut - 1].tool_call_ids();
        let crosses = !last_call_ids.is_empty()
            && (cut..messages.len()).any(|index| {
                messages[index]
                    .tool_result_call_id()
                    .is_some_and(|id| last_call_ids.contains(&id))
            });
        if crosses {
            cut -= 1;
            continue;
        }
        return cut;
    }
}

/// Which messages carry a tool output large enough to trim. Tool results already trimmed are
/// skipped, and the scan stops at a summary boundary: output the checkpoint already replaced is
/// not trimmed again.
pub fn trim_decisions<M: MessageRef>(messages: &[M]) -> Vec<M::Id> {
    let mut out = Vec::new();
    for msg in messages.iter().rev() {
        if msg.role() == Role::Assistant && msg.is_summary() {
            break;
        }
        let mut boundary = false;
        for tool in msg.tool_outputs().into_iter().rev() {
            if tool.already_compacted {
                boundary = true;
                break;
            }
            if !tool.completed || tool.output_size <= TRIM_THRESHOLD_CHARS {
                continue;
            }
            out.push(msg.id());
        }
        if boundary {
            break;
        }
    }
    out
}

/// The head, a "middle pruned" marker, and the tail of `text`. Slices by Unicode code point, so a
/// surrogate pair is never split. Text already within the threshold is returned unchanged.
pub fn trim_text(text: &str) -> String {
    if text.chars().count() <= TRIM_THRESHOLD_CHARS {
        return text.to_owned();
    }
    let head: String = text.chars().take(TRIM_HEAD_CHARS).collect();
    let tail: String = text
        .chars()
        .rev()
        .take(TRIM_TAIL_CHARS)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{head}{TRIM_MARKER}{tail}")
}
