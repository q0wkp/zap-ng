// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: added per-profile prompt overrides rendered from built-in or custom templates; renamed the Warp and Zap names to ZapNG.

//! BYOP system prompt 模板渲染。
//!
//! 把 warp 客户端已经收集好的 `AIAgentContext`(env / git / skills / project_rules / current_time)
//! 渲染为 OpenAI 兼容 endpoint 的 `system` message 字符串。
//!
//! ## 工作流
//!
//! 1. 从 `params.input` 抽出最近一条 `UserQuery.context: Arc<[AIAgentContext]>`
//!    (warp `convert_to.rs::convert_input` 取的也是同一份)
//! 2. `collect_prompt_context` 把每个 enum variant 拍成扁平 `PromptContext` struct
//! 3. `pick_template` 按 model id 子串匹配选 `system/{anthropic,gpt,beast,codex,
//!    gemini,kimi,trinity,default}.j2`(对齐 opencode
//!    `packages/opencode/src/session/system.ts::provider`)
//! 4. minijinja 渲染
//!
//! ## 模板加载
//!
//! 全部模板 `include_str!` 编进二进制(零运行时 IO),改模板需重编。
//!
//! A profile can override each prompt (see `execution_profiles::prompt_overrides`) with
//! another built-in system template or a file from the custom prompts directory, which is read
//! at render time (see [`super::custom_prompts`]). Overrides that can't be used are logged and
//! fall back to the built-in prompt; with nothing overridden, rendering is exactly as above.

use std::path::Path;
use std::sync::OnceLock;

use ai::llm_id::LLMId;
use chrono::Local;
use minijinja::{Environment, Value};
use serde::Serialize;

use super::custom_prompts;
use crate::ai::agent::AIAgentContext;
use crate::ai::execution_profiles::prompt_overrides::{PromptChoice, PromptSlot};
use crate::settings::AgentProviderApiType;
// ---------------------------------------------------------------------------

static ENV: OnceLock<Environment<'static>> = OnceLock::new();

fn build_env() -> Environment<'static> {
    let mut env = Environment::new();

    // Partials
    env.add_template("partials/env.j2", include_str!("prompts/partials/env.j2"))
        .expect("env partial parses");
    env.add_template(
        "partials/skills.j2",
        include_str!("prompts/partials/skills.j2"),
    )
    .expect("skills partial parses");
    env.add_template(
        "partials/project_rules.j2",
        include_str!("prompts/partials/project_rules.j2"),
    )
    .expect("project_rules partial parses");
    env.add_template(
        "partials/user_rules.j2",
        include_str!("prompts/partials/user_rules.j2"),
    )
    .expect("user_rules partial parses");
    env.add_template(
        "partials/tool_aliases.j2",
        include_str!("prompts/partials/tool_aliases.j2"),
    )
    .expect("tool_aliases partial parses");
    env.add_template(
        "partials/footer.j2",
        include_str!("prompts/partials/footer.j2"),
    )
    .expect("footer partial parses");
    env.add_template(
        "partials/thinking_language.j2",
        include_str!("prompts/partials/thinking_language.j2"),
    )
    .expect("thinking_language partial parses");
    env.add_template(
        "partials/plan_mode.j2",
        include_str!("prompts/partials/plan_mode.j2"),
    )
    .expect("plan_mode partial parses");
    env.add_template(
        "partials/runtime_context.j2",
        include_str!("prompts/partials/runtime_context.j2"),
    )
    .expect("runtime_context partial parses");
    env.add_template(
        "commands/init_project.j2",
        include_str!("prompts/commands/init_project.j2"),
    )
    .expect("init_project command template parses");

    // 按 model id 子串匹配分发 system prompt(对齐 opencode
    // `packages/opencode/src/session/system.ts::provider`)。OpenRouter 路径形如
    // `anthropic/claude-3.5-sonnet` / `google/gemini-2.5-flash` / `openai/gpt-4o`
    // 也能正确命中。识别不到家族就走 default.j2 兜底,所以自定义 model id 安全。
    for (name, src) in [
        (
            "system/default.j2",
            include_str!("prompts/system/default.j2") as &str,
        ),
        (
            "system/anthropic.j2",
            include_str!("prompts/system/anthropic.j2"),
        ),
        ("system/gpt.j2", include_str!("prompts/system/gpt.j2")),
        ("system/beast.j2", include_str!("prompts/system/beast.j2")),
        ("system/codex.j2", include_str!("prompts/system/codex.j2")),
        ("system/gemini.j2", include_str!("prompts/system/gemini.j2")),
        ("system/kimi.j2", include_str!("prompts/system/kimi.j2")),
        (
            "system/trinity.j2",
            include_str!("prompts/system/trinity.j2"),
        ),
        ("system/local.j2", include_str!("prompts/system/local.j2")),
    ] {
        env.add_template(name, src)
            .unwrap_or_else(|e| panic!("template {name} parses: {e}"));
    }

    // The auxiliary prompts of `active_ai`, kept in the same environment so that a custom
    // template can include them.
    for (name, src) in [
        (
            "active_ai/prompt_suggestions_system.j2",
            include_str!("prompts/active_ai/prompt_suggestions_system.j2") as &str,
        ),
        (
            "active_ai/prompt_suggestions_user.j2",
            include_str!("prompts/active_ai/prompt_suggestions_user.j2"),
        ),
        (
            "active_ai/nld_predict_system.j2",
            include_str!("prompts/active_ai/nld_predict_system.j2"),
        ),
        (
            "active_ai/nld_predict_user.j2",
            include_str!("prompts/active_ai/nld_predict_user.j2"),
        ),
        (
            "active_ai/relevant_files_system.j2",
            include_str!("prompts/active_ai/relevant_files_system.j2"),
        ),
        (
            "active_ai/relevant_files_user.j2",
            include_str!("prompts/active_ai/relevant_files_user.j2"),
        ),
        (
            "active_ai/next_command_system.j2",
            include_str!("prompts/active_ai/next_command_system.j2"),
        ),
        (
            "active_ai/next_command_user.j2",
            include_str!("prompts/active_ai/next_command_user.j2"),
        ),
        (
            "active_ai/workflow_metadata_system.j2",
            include_str!("prompts/active_ai/workflow_metadata_system.j2"),
        ),
        (
            "active_ai/workflow_metadata_user.j2",
            include_str!("prompts/active_ai/workflow_metadata_user.j2"),
        ),
    ] {
        env.add_template(name, src)
            .unwrap_or_else(|e| panic!("template {name} parses: {e}"));
    }

    env
}

pub(super) fn env() -> &'static Environment<'static> {
    ENV.get_or_init(build_env)
}

/// The built-in agent system templates a profile can pick by name: `anthropic` is
/// `system/anthropic.j2`. Every name is registered in [`build_env`].
pub const BUILTIN_SYSTEM_TEMPLATES: &[&str] = &[
    "default",
    "anthropic",
    "gpt",
    "beast",
    "codex",
    "gemini",
    "kimi",
    "trinity",
    "local",
];

// ---------------------------------------------------------------------------
// Prompt overrides
// ---------------------------------------------------------------------------

/// Renders the prompt `choice` selects for `slot` in place of the built-in one.
///
/// `None` means "use the built-in prompt": the choice is Auto, or it can't be used (a built-in
/// name that doesn't exist, a missing file, a path outside the custom prompts directory, a
/// template error), in which case the reason is logged.
pub(super) fn render_override(
    slot: PromptSlot,
    choice: &PromptChoice,
    ctx: &Value,
) -> Option<String> {
    if choice.is_auto() {
        return None;
    }
    render_override_in(
        custom_prompts::custom_prompts_dir().as_deref(),
        slot,
        choice,
        ctx,
    )
}

fn render_override_in(
    custom_dir: Option<&Path>,
    slot: PromptSlot,
    choice: &PromptChoice,
    ctx: &Value,
) -> Option<String> {
    let rendered = match choice {
        PromptChoice::Auto => return None,
        PromptChoice::Builtin(name) => {
            let known = slot.has_builtin_alternatives()
                && BUILTIN_SYSTEM_TEMPLATES.contains(&name.as_str());
            if !known {
                log::warn!(
                    "[byop prompt] {slot:?}: no built-in prompt named {name:?}; using the default"
                );
                return None;
            }
            let template_name = format!("system/{name}.j2");
            env()
                .get_template(&template_name)
                .and_then(|template| template.render(ctx))
                .map_err(anyhow::Error::from)
        }
        PromptChoice::Custom(relative) => match custom_dir {
            Some(dir) => custom_prompts::render(env(), dir, relative, ctx.clone()),
            None => Err(anyhow::anyhow!("no custom prompts directory")),
        },
    };
    match rendered {
        Ok(prompt) => Some(prompt),
        Err(e) => {
            log::warn!("[byop prompt] {slot:?}: {choice:?} not used, using the default: {e:#}");
            None
        }
    }
}

// ---------------------------------------------------------------------------
// 模板选择
// ---------------------------------------------------------------------------

/// 按 model id 子串匹配选模板(对齐 opencode
/// `packages/opencode/src/session/system.ts::provider`)。
///
/// Ollama / 本地 BYOP 走 [`pick_template`] 的 `local.j2` 短模板(见 `api_type` 参数),
/// 避免 9k+ 的 default.j2 淹没小模型的对话上下文。
pub fn pick_template(model_id: &str, api_type: AgentProviderApiType) -> &'static str {
    if api_type == AgentProviderApiType::Ollama {
        return "system/local.j2";
    }
    pick_template_by_model(model_id)
}

/// 按 model id 子串匹配选模板(不含 provider 级 override)。
fn pick_template_by_model(model_id: &str) -> &'static str {
    let id = model_id.to_ascii_lowercase();

    if id.contains("gpt-4") || id.contains("o1") || id.contains("o3") || id.contains("o4") {
        return "system/beast.j2";
    }
    if id.contains("gpt") {
        if id.contains("codex") {
            return "system/codex.j2";
        }
        return "system/gpt.j2";
    }
    if id.contains("gemini-") {
        return "system/gemini.j2";
    }
    if id.contains("claude") || id.contains("sonnet") || id.contains("opus") || id.contains("haiku")
    {
        return "system/anthropic.j2";
    }
    if id.contains("trinity") {
        return "system/trinity.j2";
    }
    if id.contains("kimi") {
        return "system/kimi.j2";
    }
    "system/default.j2"
}

/// 从 `LLMId` 中抽取模型 id 字串。BYOP 编码会取 model 部分,
/// 否则原样返回(理论上 BYOP 路径只会传 BYOP id,但兜底一下)。
fn model_id_from_llm_id(id: &LLMId) -> String {
    if let Some((_pid, mid)) = super::llm_id::decode(id) {
        mid
    } else {
        id.as_str().to_owned()
    }
}

// ---------------------------------------------------------------------------
// AIAgentContext → 扁平模板上下文
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Serialize)]
struct ShellCtx {
    name: String,
    version: Option<String>,
}

#[derive(Debug, Default, Serialize)]
struct OsCtx {
    platform: String,
    distribution: Option<String>,
}

#[derive(Debug, Default, Serialize)]
struct GitCtx {
    head: String,
    branch: Option<String>,
}

#[derive(Debug, Serialize)]
struct SkillCtx {
    name: String,
    description: String,
    /// Absolute path to SKILL.md for filesystem skills; `None` for bundled skills.
    /// Bundled skills are loaded via `AIAgentInput::InvokeSkill`, not `read_skill`,
    /// so exposing `@warp-skill:<id>` here would mislead the model into calling a
    /// path that always fails the BYOP `skill_by_reference` lookup.
    path: Option<String>,
}

#[derive(Debug, Serialize)]
struct ProjectRuleCtx {
    path: String,
    content: String,
}

/// ZapNG BYOP 修复 Issue #116:全局 Rules(用户在 设置 → Agents → Rules 创建)
/// 的扁平视图,喂给 `partials/user_rules.j2` 渲染进 system prompt。
#[derive(Debug, Serialize)]
struct UserRuleCtx {
    name: Option<String>,
    content: String,
}

#[derive(Debug, Default, Serialize)]
struct InitProjectCommandContext {
    arguments: String,
}

#[derive(Debug, Default, Serialize)]
struct PromptContext {
    cwd: Option<String>,
    shell: Option<ShellCtx>,
    os: Option<OsCtx>,
    git: Option<GitCtx>,
    skills: Vec<SkillCtx>,
    project_rules: Vec<ProjectRuleCtx>,
    /// ZapNG BYOP 修复 Issue #116:由 caller(`render_system`)从
    /// `RequestParams.user_rules` 注入,经 `partials/user_rules.j2` 渲染。
    user_rules: Vec<UserRuleCtx>,
    current_time: String,
    model_id: String,
    /// 本轮真正喂给上游模型的 tool name 列表(由 `chat_stream::available_tool_names`
    /// 计算,含 gating 后的内置 tools 和当前 MCP tools)。
    /// 模板按此动态渲染白名单,不再硬编码。
    available_tools: Vec<String>,
    /// 本轮是否处于 `/plan` 触发的 Plan Mode(只读研究模式)。
    /// 由 `chat_stream::is_plan_mode_turn` 计算,模板按此 include
    /// `partials/plan_mode.j2` 注入只读约束 + 计划产出引导。
    plan_mode: bool,
}

fn collect_prompt_context(model_id: &str, ctx: &[AIAgentContext]) -> PromptContext {
    let mut out = PromptContext {
        // P0-1 prompt cache 优化:`current_time` 只保留到自然日粒度,
        // 不再精确到秒。原因:
        // - system prompt 中任何每请求都变的内容都会让 Anthropic 的第 1 个
        //   system breakpoint 写入的 hash 独一无二 → 写完即废,永不命中。
        //   OpenAI 前 256 token 路由哈希同理,会被分散到不同机器。
        // - 模型实际只需要知道“今天是哪天”就够了,跳越自然日那一次
        //   miss 成本可接受(一天 × 所有活跃对话 × system tokens)。
        // - 跨年同理成本与跨日一致,不需额外处理。
        // 后续可考虑进一步把“当前时间”移到 user message 末尾(P0-1 方案 C),
        // 让 system 段 100% 稳定;本步先取低风险的方案 B。
        current_time: Local::now().format("%Y-%m-%d").to_string(),
        model_id: model_id.to_owned(),
        ..Default::default()
    };

    for c in ctx {
        match c {
            AIAgentContext::Directory { pwd, .. } => {
                if out.cwd.is_none() {
                    out.cwd = pwd.clone();
                }
            }
            AIAgentContext::ExecutionEnvironment(exec) => {
                out.shell = Some(ShellCtx {
                    name: exec.shell_name.clone(),
                    version: exec.shell_version.clone(),
                });
                let has_os = exec.os.category.is_some() || exec.os.distribution.is_some();
                if has_os {
                    out.os = Some(OsCtx {
                        platform: exec.os.category.clone().unwrap_or_default(),
                        distribution: exec.os.distribution.clone(),
                    });
                }
            }
            AIAgentContext::CurrentTime { current_time } => {
                // P0-1:与默认值保持一致,只保留自然日粒度。
                // 上游 ZapNG 有可能传入精确到秒的 timestamp,这里统一压到“当前日期”。
                out.current_time = current_time.format("%Y-%m-%d").to_string();
            }
            // 代码索引功能未实现,Codebase 上下文不进 system prompt。
            AIAgentContext::Codebase { .. } => {}
            // P1-7 prompt cache 说明:`Git { head, branch }` 取决于当前仓库状态,
            // 用户切分支会让渲染出的 system 段变化,导致所有上游供应商
            // (Anthropic / OpenAI / DeepSeek)的 system+messages cache 全部失效。
            // 这是**预期行为**:
            //   - 指令模型在新分支上不能认为是老 git context;
            //   - 作为代价用户在新分支上首请求 100% miss、写入新 cache,之后该
            //     分支会复用。跨分支跳转频繁的开发者会看到最多的 miss。
            // 考虑过的替代:把 git 状态移到 user message 末尾(同 P0-1 方案 C),
            // 但那样 system 段会丢失“模型一看就知道当前分支”的上下文意义,
            // 需要依赖它进行推理的模型会变差。本补丁维持现状。
            AIAgentContext::Git { head, branch } => {
                out.git = Some(GitCtx {
                    head: head.clone(),
                    branch: branch.clone(),
                });
            }
            // The repository and pull request context is sent to Warp's server; the
            // local prompt templates have no place for it yet.
            AIAgentContext::Repository { .. } | AIAgentContext::PullRequest { .. } => {}
            AIAgentContext::Skills { skills } => {
                for s in skills {
                    let path = match &s.reference {
                        ai::skills::SkillReference::Path(p) => Some(p.display_path()),
                        // Bundled skills load via InvokeSkill, not read_skill.
                        // Omit skill_path to avoid guiding the model toward a
                        // value that will always fail BYOP's skill_by_reference.
                        ai::skills::SkillReference::BundledSkillId(_) => None,
                    };
                    out.skills.push(SkillCtx {
                        name: s.name.clone(),
                        description: s.description.clone(),
                        path,
                    });
                }
            }
            AIAgentContext::ProjectRules {
                root_path,
                active_rules,
                ..
            } => {
                use ai::agent::action_result::AnyFileContent;
                for rule in active_rules {
                    let content = match &rule.content {
                        AnyFileContent::StringContent(s) => s.clone(),
                        AnyFileContent::BinaryContent(_) => continue,
                    };
                    let path = if rule.file_name.starts_with('/') {
                        rule.file_name.clone()
                    } else {
                        format!("{root_path}/{}", rule.file_name)
                    };
                    out.project_rules.push(ProjectRuleCtx { path, content });
                }
            }
            // 用户附件类 context(File / Image / SelectedText / Block)不进 system prompt,
            // 由 `user_context::render_user_attachments` 在 chat_stream 的 UserQuery 分支
            // 注入到当前轮 user message。这跟 warp 自家路径分两类的语义对齐:
            // - 环境型 → InputContext.{directory,shell,git,...} → 后端注入 system 区
            // - 附件型 → InputContext.{executed_shell_commands,selected_text,files,images}
            //            → 后端注入 user 区
            AIAgentContext::File(_)
            | AIAgentContext::Image(_)
            | AIAgentContext::SelectedText(_)
            | AIAgentContext::Block(_) => {}
        }
    }

    out
}

// ---------------------------------------------------------------------------
// 公共 API
// ---------------------------------------------------------------------------

pub fn render_init_project_command(arguments: Option<&str>) -> String {
    let arguments = arguments
        .map(str::trim)
        .filter(|arguments| !arguments.is_empty())
        .unwrap_or("(none)")
        .to_owned();
    let ctx = InitProjectCommandContext { arguments };
    let env = env();
    let template_name = "commands/init_project.j2";
    let tmpl = match env.get_template(template_name) {
        Ok(t) => t,
        Err(e) => {
            log::error!("[byop prompt] failed to get template {template_name}: {e}");
            return fallback_init_project_command(&ctx.arguments);
        }
    };
    match tmpl.render(Value::from_serialize(&ctx)) {
        Ok(s) => s,
        Err(e) => {
            log::error!("[byop prompt] render {template_name} failed: {e}");
            fallback_init_project_command(&ctx.arguments)
        }
    }
}

/// 渲染最终发给上游模型的 system message 字符串。
///
/// The system prompt is deliberately value-free: no working directory, date, shell, git state,
/// rules, skills, plan mode or visible tool list. Those facts change during a conversation and
/// are appended as runtime-context snapshots instead ([`render_runtime_context`]), so the
/// provider's cached prefix survives a directory or date change. The parameters are kept so
/// custom override templates keep the same call shape; the dynamic values they used to receive
/// are intentionally empty here.
///
/// `prompt` is the profile's choice for the agent prompt: a usable override replaces the
/// template picked by model, see [`render_override`].
pub fn render_system(
    api_type: AgentProviderApiType,
    model: &LLMId,
    _ctx: &[AIAgentContext],
    _available_tools: &[String],
    _plan_mode: bool,
    _user_rules: &[(Option<String>, String)],
    prompt: &PromptChoice,
) -> String {
    let model_id = model_id_from_llm_id(model);
    let template_name = pick_template(&model_id, api_type);
    let prompt_ctx = PromptContext {
        model_id: model_id.clone(),
        ..Default::default()
    };
    let prompt_ctx = Value::from_serialize(&prompt_ctx);

    if let Some(rendered) = render_override(PromptSlot::Agent, prompt, &prompt_ctx) {
        return rendered;
    }

    let env = env();
    let tmpl = match env.get_template(template_name) {
        Ok(t) => t,
        Err(e) => {
            log::error!("[byop prompt] failed to get template {template_name}: {e}");
            return fallback_system(&model_id);
        }
    };
    match tmpl.render(prompt_ctx) {
        Ok(s) => s,
        Err(e) => {
            log::error!("[byop prompt] render {template_name} failed: {e}");
            fallback_system(&model_id)
        }
    }
}

/// Render the changing facts of a request as an appended user-role context message.
///
/// dsh appends runtime context after retained history instead of rewriting the system prompt.
/// Only a changed snapshot is recorded; an unchanged one adds nothing, so requests keep a
/// byte-identical prefix.
pub fn render_runtime_context(
    ctx: &[AIAgentContext],
    available_tools: &[String],
    plan_mode: bool,
    user_rules: &[(Option<String>, String)],
) -> String {
    let mut prompt_ctx = collect_prompt_context("", ctx);
    prompt_ctx.available_tools = available_tools.to_vec();
    prompt_ctx.plan_mode = plan_mode;
    prompt_ctx.user_rules = user_rules
        .iter()
        .map(|(name, content)| UserRuleCtx {
            name: name.clone(),
            content: content.clone(),
        })
        .collect();
    let prompt_ctx = Value::from_serialize(&prompt_ctx);

    let env = env();
    match env
        .get_template("partials/runtime_context.j2")
        .and_then(|template| template.render(prompt_ctx))
    {
        Ok(text) => text
            .trim_end()
            .replace("</system-reminder>", "<\\/system-reminder>"),
        Err(e) => {
            log::error!("[byop prompt] render runtime context failed: {e}");
            String::new()
        }
    }
}

fn fallback_init_project_command(arguments: &str) -> String {
    format!(
        "Create or update `AGENTS.md` for this repository.\n\nUser-provided focus or constraints (honor these):\n{arguments}"
    )
}

/// 渲染兜底 system(只在模板加载/渲染失败时用,不应在正常路径触发)。
fn fallback_system(model_id: &str) -> String {
    format!(
        "You are the AI coding agent inside ZapNG, an AI Development Environment (ADE). \
         Model: {model_id}. \
         Use the registered tools (run_shell_command / read_files / apply_file_diffs / grep / file_glob / ...) \
         to take actions on the user's behalf. Be concise."
    )
}

#[cfg(test)]
#[path = "prompt_renderer_tests.rs"]
mod tests;
