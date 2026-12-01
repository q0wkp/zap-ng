// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: removed a comment about the Windows and WSL limitation; renamed the Warp and Zap names to ZapNG.

use std::path::Path;

use ai::agent::action_result::{AnyFileContent, FileContext};
#[cfg(feature = "local_fs")]
use ai::skills::parse_skill;
use ai::skills::SkillReference;
use futures::future::{BoxFuture, FutureExt};
use warp_util::local_or_remote_path::LocalOrRemotePath;
use warpui::{Entity, ModelContext, ModelHandle, SingletonEntity};

use super::{ActionExecution, AnyActionExecution, ExecuteActionInput, PreprocessActionInput};
#[cfg(feature = "local_fs")]
use crate::ai::agent::AIAgentActionResultType;
use crate::ai::agent::{AIAgentActionType, ReadSkillRequest, ReadSkillResult};
use crate::ai::blocklist::SessionContext;
#[cfg(feature = "local_fs")]
use crate::ai::skills::extract_skill_parent_directory;
use crate::ai::skills::{ActiveSkillLookupError, SkillManager, SkillTelemetryEvent};
use crate::send_telemetry_from_ctx;
use crate::terminal::model::session::active_session::ActiveSession;

pub struct ReadSkillExecutor {
    active_session: ModelHandle<ActiveSession>,
}

impl ReadSkillExecutor {
    pub fn new(active_session: ModelHandle<ActiveSession>) -> Self {
        Self { active_session }
    }

    pub(super) fn should_autoexecute(
        &self,
        _input: ExecuteActionInput,
        _ctx: &mut ModelContext<Self>,
    ) -> bool {
        // User-created skills are readable on demand.
        true
    }

    pub(super) fn execute(
        &mut self,
        input: ExecuteActionInput,
        ctx: &mut ModelContext<Self>,
    ) -> impl Into<AnyActionExecution> {
        let ExecuteActionInput { action, .. } = input;
        let AIAgentActionType::ReadSkill(ReadSkillRequest { skill: skill_ref }) = &action.action
        else {
            return ActionExecution::InvalidAction;
        };

        // Resolve from the catalog selected by the active session's host, so
        // remote sessions read the host-rendered bundled skill.
        let path_origin =
            SessionContext::from_session(self.active_session.as_ref(ctx), ctx).skill_path_origin();
        let manager = SkillManager::as_ref(ctx);

        // Cache hit:proto 的 `SkillReference::Path(p)` 在这一步只在 p 恰好就是
        // 索引中真实 SKILL.md 绝对路径时命中。
        let lookup_error =
            match manager.active_skill_by_reference_with_origin(skill_ref, &path_origin, ctx) {
                Ok(skill) => {
                    send_telemetry_from_ctx!(
                        SkillTelemetryEvent::Read {
                            reference: skill_ref.clone(),
                            name: Some(skill.name.clone()),
                            scope: Some(skill.scope),
                            provider: Some(skill.provider),
                            error: false,
                        },
                        ctx
                    );
                    return success_execution(skill);
                }
                Err(error) => error,
            };
        // The selected host has no bundled-skill catalog at all: refuse rather
        // than fall back to a local or on-disk skill.
        if matches!(
            lookup_error,
            ActiveSkillLookupError::BundledSkillsUnavailable
        ) {
            send_telemetry_from_ctx!(
                SkillTelemetryEvent::Read {
                    reference: skill_ref.clone(),
                    name: None,
                    scope: None,
                    provider: None,
                    error: true,
                },
                ctx
            );
            return ActionExecution::Sync(ReadSkillResult::Error(lookup_error.to_string()).into());
        }

        // BYOP `read_skill` 工具的实参是 skill **name**,被 `from_args` 装进
        // `SkillReference::SkillPath(name)` 槽位(避免 proto schema 变更)。
        // 这里在 cache miss 时按 name 反查真实 SKILL.md 路径,覆盖 Skill 管理器
        // 能看到的所有 skill(文件 skill + bundled skill)。
        if let SkillReference::Path(p) = skill_ref {
            if let Some(candidate_name) = name_candidate(p) {
                if let Some(skill) = manager.find_skill_by_name(candidate_name) {
                    // Named lookups must not bypass a disabled bundled skill.
                    let reference = manager.reference_for_skill_path(&skill.path);
                    if manager
                        .active_skill_by_reference_with_origin(&reference, &path_origin, ctx)
                        .is_err()
                    {
                        return ActionExecution::Sync(
                            ReadSkillResult::Error(format!("Skill not found: {:?}", skill_ref))
                                .into(),
                        );
                    }
                    send_telemetry_from_ctx!(
                        SkillTelemetryEvent::Read {
                            reference: skill_ref.clone(),
                            name: Some(skill.name.clone()),
                            scope: Some(skill.scope),
                            provider: Some(skill.provider),
                            error: false,
                        },
                        ctx
                    );
                    return success_execution(skill);
                }
            }
        }

        // Cache miss 兜底:对于 `SkillReference::Path` 形式的引用,
        // 如果路径形状是合法的 skill 文件
        // (`.../<provider>/skills/<name>/SKILL.md` 或 warp managed skill 目录下),
        // 直接读盘解析,修复 issue #99 中描述的「skill 已存在但 cache 未热」场景。
        //
        // 设计取舍:
        // - 不主动 warm SkillManager cache。Cache 由 SkillWatcher 单向维护,
        //   在这里写入会破坏数据流。重复 read_skill 同一路径会重复读盘,
        //   但 SKILL.md 通常很小,可忽略。
        // - `extract_skill_parent_directory` 只校验路径形状,与 cache hit 时
        //   返回的 path 安全等级一致 —— 都不限定家目录前缀。这是有意的:
        //   project 内 skill (`/some/repo/.agents/skills/...`) 也需要能读。
        // Cache miss fallback 仅在拥有本地文件系统的构建中可用;
        // WASM 等无 fs 构建里 `extract_skill_parent_directory` / `parse_skill`
        // 不存在,自然也无从读盘。
        #[cfg(feature = "local_fs")]
        if let SkillReference::Path(skill_path) = skill_ref {
            if extract_skill_parent_directory(skill_path).is_ok() {
                if let Some(path) = skill_path.to_local_path().map(Path::to_path_buf) {
                    let skill_ref_for_async = skill_ref.clone();
                    return ActionExecution::new_async(
                        async move { parse_skill(&path) },
                        move |parsed, _app| match parsed {
                            Ok(skill) => {
                                AIAgentActionResultType::ReadSkill(ReadSkillResult::Success {
                                    content: FileContext::new(
                                        skill.path.display_path(),
                                        AnyFileContent::StringContent(skill.content.clone()),
                                        skill.line_range.clone(),
                                        None,
                                    ),
                                })
                            }
                            Err(err) => AIAgentActionResultType::ReadSkill(ReadSkillResult::Error(
                                format!("Skill not found: {skill_ref_for_async:?} ({err})"),
                            )),
                        },
                    );
                }
            }
        }

        send_telemetry_from_ctx!(
            SkillTelemetryEvent::Read {
                reference: skill_ref.clone(),
                name: None,
                scope: None,
                provider: None,
                error: true,
            },
            ctx
        );
        ActionExecution::Sync(
            ReadSkillResult::Error(format!("Skill not found: {:?}", skill_ref)).into(),
        )
    }

    pub(super) fn preprocess_action(
        &mut self,
        _input: PreprocessActionInput,
        _ctx: &mut ModelContext<Self>,
    ) -> BoxFuture<'static, ()> {
        futures::future::ready(()).boxed()
    }
}

/// Build a sync success execution from a parsed skill.
///
/// 抽出 helper 是为了让 `ActionExecution<T>` 的泛型 `T` 在 `success_execution`
/// 和 `new_async` 两条路径里推导到相同类型(否则 Rust 会要求函数显式声明返回类型)。
fn success_execution(
    skill: &ai::skills::ParsedSkill,
) -> ActionExecution<anyhow::Result<ai::skills::ParsedSkill>> {
    let content = FileContext::new(
        skill.path.display_path(),
        AnyFileContent::StringContent(skill.content.clone()),
        skill.line_range.clone(),
        None,
    );
    ActionExecution::Sync(ReadSkillResult::Success { content }.into())
}

/// 判断 `SkillReference::Path` 中的值是否应当被当作 skill **name** 反查。
///
/// 真实 SKILL.md 路径包含路径分隔符(`/` 或 `\`)或是绝对路径,而 BYOP
/// 工具调用的 name(如 `"build-feature"`)是纯字符串。把这两类区分开,
/// 避免把 `/home/.../SKILL.md` 误解为 name 而错过文件系统 fallback。
fn name_candidate(p: &LocalOrRemotePath) -> Option<&str> {
    let p = p.to_local_path()?;
    if p.is_absolute() {
        return None;
    }
    let s = p.to_str()?;
    if s.is_empty() || s.contains('/') || s.contains('\\') {
        return None;
    }
    Some(s)
}

impl Entity for ReadSkillExecutor {
    type Event = ();
}

#[cfg(test)]
#[path = "read_skill_tests.rs"]
mod tests;
