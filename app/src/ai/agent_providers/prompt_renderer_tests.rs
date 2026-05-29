// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use warp_util::local_or_remote_path::LocalOrRemotePath;

use super::*;
use crate::ai::agent::AIAgentContext;
use crate::ai_assistant::execution_context::{WarpAiExecutionContext, WarpAiOsContext};

#[test]
fn render_init_project_command_uses_command_template_arguments() {
    let out = render_init_project_command(Some("focus on test commands"));
    assert!(out.contains("Create or update `AGENTS.md`"), "{out}");
    assert!(out.contains("focus on test commands"), "{out}");
    assert!(out.contains("## Writing rules"), "{out}");
}

#[test]
fn pick_template_ollama_uses_local_template() {
    assert_eq!(
        pick_template("qwen2.5-coder", AgentProviderApiType::Ollama),
        "system/local.j2"
    );
    assert_eq!(
        pick_template("llama3.1", AgentProviderApiType::Ollama),
        "system/local.j2"
    );
}

#[test]
fn pick_template_dispatches_by_model_family() {
    // 直连形式
    for (id, want) in [
        ("claude-sonnet-4-5", "system/anthropic.j2"),
        ("claude-opus-4-1", "system/anthropic.j2"),
        ("haiku-3-5", "system/anthropic.j2"),
        ("gpt-4o", "system/beast.j2"),
        ("gpt-4-turbo", "system/beast.j2"),
        ("o1-preview", "system/beast.j2"),
        ("o3-mini", "system/beast.j2"),
        ("o4-mini", "system/beast.j2"),
        ("gpt-5-codex", "system/codex.j2"),
        ("gpt-3.5-turbo", "system/gpt.j2"),
        ("gemini-2.0-flash", "system/gemini.j2"),
        ("gemini-2.5-pro", "system/gemini.j2"),
        ("kimi-k2", "system/kimi.j2"),
        ("trinity-v1", "system/trinity.j2"),
        // 兜底
        ("deepseek-chat", "system/default.j2"),
        ("qwen2.5-coder", "system/default.j2"),
        ("glm-4", "system/default.j2"),
        ("my-custom-model", "system/default.j2"),
        ("", "system/default.j2"),
    ] {
        assert_eq!(
            pick_template(id, AgentProviderApiType::OpenAi),
            want,
            "id={id}"
        );
    }
}

#[test]
fn pick_template_handles_openrouter_path_form() {
    // OpenRouter 形式 `provider/model`,子串匹配仍命中正确家族
    for (id, want) in [
        ("anthropic/claude-3.5-sonnet", "system/anthropic.j2"),
        ("anthropic/claude-opus-4", "system/anthropic.j2"),
        ("openai/gpt-4o", "system/beast.j2"),
        ("openai/gpt-5-codex", "system/codex.j2"),
        ("openai/o1-preview", "system/beast.j2"),
        ("google/gemini-2.5-flash", "system/gemini.j2"),
        ("moonshot/kimi-k2", "system/kimi.j2"),
    ] {
        assert_eq!(
            pick_template(id, AgentProviderApiType::OpenAi),
            want,
            "id={id}"
        );
    }
}

#[test]
fn pick_template_is_case_insensitive() {
    for (id, want) in [
        ("Claude-Sonnet-4", "system/anthropic.j2"),
        ("GPT-4o", "system/beast.j2"),
        ("Gemini-2.5-Pro", "system/gemini.j2"),
        ("KIMI-K2", "system/kimi.j2"),
        ("Anthropic/Claude-3.5", "system/anthropic.j2"),
    ] {
        assert_eq!(
            pick_template(id, AgentProviderApiType::OpenAi),
            want,
            "id={id}"
        );
    }
}

#[test]
fn render_includes_env_block_with_cwd_and_shell() {
    let ctx = vec![
        AIAgentContext::Directory {
            pwd: Some("/home/user/project".into()),
            home_dir: Some("/home/user".into()),
            are_file_symbols_indexed: false,
        },
        AIAgentContext::ExecutionEnvironment(WarpAiExecutionContext {
            os: WarpAiOsContext {
                category: Some("linux".into()),
                distribution: Some("Ubuntu 22.04".into()),
            },
            shell_name: "bash".into(),
            shell_version: Some("5.1".into()),
        }),
    ];
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:deepseek-chat"),
        &ctx,
        &[],
        false,
        &[],
        &PromptChoice::Auto,
    );
    assert!(
        out.contains("Working directory: /home/user/project"),
        "{out}"
    );
    assert!(out.contains("Shell: bash 5.1"), "{out}");
    assert!(out.contains("linux (Ubuntu 22.04)"), "{out}");
    // home 字段已对齐 opencode 砍掉,不再渲染
    assert!(!out.contains("Home directory:"), "{out}");
}

#[test]
fn render_produces_non_empty_for_all_families() {
    // 任意 model id 都能渲染出非空字符串(包含 ZapNG 自我标识)。
    for id in [
        "claude-sonnet-4-5",
        "gpt-4o",
        "gpt-5-codex",
        "gemini-2.5-pro",
        "kimi-k2",
        "trinity-v1",
        "deepseek-chat",
        "weird-model",
    ] {
        let out = render_system(
            AgentProviderApiType::OpenAi,
            &LLMId::from(format!("byop:p:{id}").as_str()),
            &[],
            &[],
            false,
            &[],
            &PromptChoice::Auto,
        );
        assert!(
            out.contains("ZapNG"),
            "id={id} should mention ZapNG, got: {out}"
        );
    }
}

#[test]
fn render_omits_skills_block_when_empty() {
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:deepseek-chat"),
        &[],
        &[],
        false,
        &[],
        &PromptChoice::Auto,
    );
    // 没 skills 时 skills 区块不应出现
    assert!(
        !out.contains("Skills provide specialized instructions"),
        "{out}"
    );
}

/// Issue #169 回归:系统 prompt 中的 skill 区块必须包含 skill_path(绝对路径),
/// 而非仅 name/description,否则模型无法正确调用 read_skill 工具。
#[test]
fn render_includes_skill_path_for_read_skill_tool() {
    use ai::skills::{SkillProvider, SkillReference, SkillScope};

    use crate::ai::skills::SkillDescriptor;

    let skill_path = "/home/user/.agents/skills/open-browser-use/SKILL.md";
    let skill = SkillDescriptor {
        reference: SkillReference::Path(LocalOrRemotePath::Local(skill_path.into())),
        name: "open-browser-use".into(),
        description: "Automates Chrome browser operations.".into(),
        scope: SkillScope::Project,
        provider: SkillProvider::Agents,
        icon_override: None,
    };
    let ctx = vec![AIAgentContext::Skills {
        skills: vec![skill],
    }];
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:deepseek-chat"),
        &ctx,
        &[],
        false,
        &[],
        &PromptChoice::Auto,
    );
    assert!(
        out.contains(skill_path),
        "system prompt must expose the skill_path so the model can pass it to read_skill; got: {out}"
    );
}

/// Issue #169 后续:bundled skill 的 BundledSkillId 变体在 BYOP 路径下不可通过
/// read_skill 加载(走 InvokeSkill),因此 system prompt 中不应输出 <skill_path>
/// 以避免模型使用必然失败的 @warp-skill:{id} 值。
#[test]
fn render_omits_skill_path_for_bundled_skill() {
    use ai::skills::{SkillProvider, SkillReference, SkillScope};
    use warp_core::ui::icons::Icon;

    use crate::ai::skills::SkillDescriptor;

    let skill = SkillDescriptor {
        reference: SkillReference::BundledSkillId("find-skills".into()),
        name: "find-skills".into(),
        description: "Help discover and install new agent skills.".into(),
        scope: SkillScope::Bundled,
        provider: SkillProvider::Warp,
        icon_override: Some(Icon::WarpLogoLight),
    };
    let ctx = vec![AIAgentContext::Skills {
        skills: vec![skill],
    }];
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:deepseek-chat"),
        &ctx,
        &[],
        false,
        &[],
        &PromptChoice::Auto,
    );
    assert!(
        out.contains("find-skills"),
        "bundled skill name should still appear in prompt: {out}"
    );
    assert!(
        !out.contains("@warp-skill:"),
        "bundled skill must NOT emit <skill_path> to avoid misleading the model: {out}"
    );
    assert!(
        !out.contains("<skill_path>"),
        "no <skill_path> tag should be rendered for bundled skills: {out}"
    );
}

#[test]
fn fallback_does_not_panic() {
    // render_system 永远不会 panic,失败也走 fallback_system
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:any"),
        &[],
        &[],
        false,
        &[],
        &PromptChoice::Auto,
    );
    assert!(!out.is_empty());
}

#[test]
fn render_lists_available_tools_dynamically() {
    // 传入的 tool 名字必须出现在 system prompt 里(动态白名单)
    let tools: Vec<String> = vec![
        "run_shell_command".into(),
        "webfetch".into(),
        "websearch".into(),
        "mcp__github__create_issue".into(),
    ];
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:deepseek-chat"),
        &[],
        &tools,
        false,
        &[],
        &PromptChoice::Auto,
    );
    for name in &tools {
        assert!(
            out.contains(name),
            "expected `{name}` in prompt, got: {out}"
        );
    }
    // 不应再出现旧黑名单措辞
    assert!(
        !out.contains("Do not call unavailable tools"),
        "黑名单段已删除: {out}"
    );
}

#[test]
fn render_omits_tool_list_when_empty() {
    // tool_names 为空(理论上不会发生,兜底:不渲染白名单段)
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:deepseek-chat"),
        &[],
        &[],
        false,
        &[],
        &PromptChoice::Auto,
    );
    assert!(!out.contains("Available Tools"), "{out}");
}

#[test]
fn plan_mode_off_omits_plan_block() {
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:deepseek-chat"),
        &[],
        &[],
        false,
        &[],
        &PromptChoice::Auto,
    );
    assert!(
        !out.contains("Plan Mode (Read-Only)"),
        "plan_mode=false 不应包含 Plan Mode 段: {out}"
    );
}

#[test]
fn plan_mode_on_injects_plan_block_for_all_families() {
    for id in [
        "claude-sonnet-4-5",
        "gpt-4o",
        "gpt-5-codex",
        "gemini-2.5-pro",
        "kimi-k2",
        "trinity-v1",
        "deepseek-chat",
        "weird-model",
    ] {
        let out = render_system(
            AgentProviderApiType::OpenAi,
            &LLMId::from(format!("byop:p:{id}").as_str()),
            &[],
            &[],
            true,
            &[],
            &PromptChoice::Auto,
        );
        assert!(
            out.contains("Plan Mode (Read-Only)"),
            "id={id} plan_mode=true 应包含 Plan Mode 段: {out}"
        );
        assert!(
            out.contains("Stop and wait"),
            "id={id} plan_mode=true 应包含 Stop and wait 引导: {out}"
        );
    }
}

// Issue #116:全局 Rules(用户在 设置 → Agents → Rules 创建)必须注入 system prompt。
// 下面三个用例覆盖 `partials/user_rules.j2` 的关键分支。

#[test]
fn render_omits_user_rules_block_when_empty() {
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:deepseek-chat"),
        &[],
        &[],
        false,
        &[],
        &PromptChoice::Auto,
    );
    assert!(
        !out.contains("# User rules"),
        "user_rules 为空时不应渲染 user rules 区块: {out}"
    );
}

#[test]
fn render_includes_user_rules_when_present() {
    let rules = vec![(
        Some("My rule".to_string()),
        "Always use snake_case in Rust.".to_string(),
    )];
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:deepseek-chat"),
        &[],
        &[],
        false,
        &rules,
        &PromptChoice::Auto,
    );
    assert!(
        out.contains("# User rules"),
        "应渲染 user rules 区块: {out}"
    );
    assert!(out.contains("## My rule"), "应包含规则名: {out}");
    assert!(
        out.contains("Always use snake_case in Rust."),
        "应包含规则内容: {out}"
    );
}

#[test]
fn render_includes_user_rules_across_all_template_families() {
    // user_rules.j2 经 footer.j2 注入,所有 system 模板族都引用了 footer。
    // 这个回归用例确保 anthropic / beast / codex / gemini / kimi / trinity /
    // default 任一模板族都会渲染 user rules,不会因为某条家族没拉 footer 而漏注入。
    let rules = vec![(Some("家族覆盖".to_string()), "snake_case only.".to_string())];
    for id in [
        "claude-sonnet-4-5",
        "gpt-4o",
        "gpt-5-codex",
        "gemini-2.5-pro",
        "kimi-k2",
        "trinity-v1",
        "deepseek-chat",
        "weird-model",
    ] {
        let out = render_system(
            AgentProviderApiType::OpenAi,
            &LLMId::from(format!("byop:p:{id}").as_str()),
            &[],
            &[],
            false,
            &rules,
            &PromptChoice::Auto,
        );
        assert!(
            out.contains("snake_case only."),
            "id={id} 应包含 user rule 内容: {out}"
        );
    }
}

#[test]
fn render_user_rules_separates_multiple_rules_with_blank_line() {
    // 多条规则之间应有空行分隔(`{% if not loop.last %}`),最后一条之后不留空行。
    let rules = vec![
        (Some("R1".to_string()), "first content".to_string()),
        (Some("R2".to_string()), "second content".to_string()),
        (Some("R3".to_string()), "third content".to_string()),
    ];
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:deepseek-chat"),
        &[],
        &[],
        false,
        &rules,
        &PromptChoice::Auto,
    );

    // 两条规则之间应至少包含一个 "blank line"(两个相邻换行)。
    // 不写死具体换行数,因为 minijinja 的 trim_blocks/lstrip_blocks 默认行为
    // 决定的具体换行数容易随模板微调而变(reviewer 实测出过 3 个换行的形态)。
    // 我们要的契约是"有视觉空行 + 顺序正确"。
    let pos_r1 = out.find("first content").expect("找不到 R1 content");
    let pos_r2 = out.find("## R2").expect("找不到 R2 标题");
    let pos_r3 = out.find("## R3").expect("找不到 R3 标题");
    assert!(pos_r1 < pos_r2 && pos_r2 < pos_r3, "顺序应保持: {out}");
    let between_r1_r2 = &out[pos_r1 + "first content".len()..pos_r2];
    let between_r2_r3 = &out[pos_r2..pos_r3];
    assert!(
        between_r1_r2.contains("\n\n"),
        "R1 与 R2 之间应有空行,实际:{between_r1_r2:?}"
    );
    assert!(
        between_r2_r3.contains("\n\n"),
        "R2 与 R3 之间应有空行,实际:{between_r2_r3:?}"
    );
}

#[test]
fn render_user_rules_handles_no_name() {
    let rules = vec![(None, "Be terse.".to_string())];
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:deepseek-chat"),
        &[],
        &[],
        false,
        &rules,
        &PromptChoice::Auto,
    );
    assert!(out.contains("# User rules"), "{out}");
    assert!(out.contains("Be terse."), "{out}");
    // 无 name 时不应渲染空的 `## ` 标题行
    assert!(
        !out.contains("## \n"),
        "无 name 时不应渲染空的 '## ' 标题: {out}"
    );
}

#[test]
fn render_includes_thinking_language_across_all_template_families() {
    // thinking_language.j2 经 footer.j2 注入,所有 system 模板族都引用了 footer。
    // 回归用例确保 8 族模板都会渲染 thinking_language,不会因为某条家族没拉 footer
    // 而漏注入,导致 LLM 在中文用户提问时仍用英文思考。
    // 8 族对应: anthropic / gpt / beast / codex / gemini / kimi / trinity / default
    for id in [
        "claude-sonnet-4-5",
        "gpt-3.5-turbo",
        "gpt-4o",
        "gpt-5-codex",
        "gemini-2.5-pro",
        "kimi-k2",
        "trinity-v1",
        "weird-model",
    ] {
        let out = render_system(
            AgentProviderApiType::OpenAi,
            &LLMId::from(format!("byop:p:{id}").as_str()),
            &[],
            &[],
            false,
            &[],
            &PromptChoice::Auto,
        );
        assert!(
            out.contains("# Thinking language"),
            "id={id} 应渲染 thinking_language 区块: {out}"
        );
        assert!(
            out.contains("internal reasoning"),
            "id={id} 应包含 thinking_language 锚点: {out}"
        );
    }
}

#[test]
fn render_thinking_language_precedes_tool_aliases() {
    // meta-rule 应在工具列表之前,不被 user_rules / project_rules 覆盖。
    // 需要传一个非空 tool 列表,否则 tool_aliases.j2 整个块被 {% if available_tools %} 跳过。
    let tools = vec!["read_files".to_string()];
    let out = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:claude-sonnet-4-5"),
        &[],
        &tools,
        false,
        &[],
        &PromptChoice::Auto,
    );
    let pos_thinking = out
        .find("# Thinking language")
        .expect("应包含 thinking_language");
    let pos_tools = out.find("# Available Tools").expect("应包含 tool_aliases");
    assert!(
        pos_thinking < pos_tools,
        "thinking_language 应在 tool_aliases 之前: thinking={pos_thinking}, tools={pos_tools}\n{out}"
    );
}

// -- Prompt overrides ----------------------------------------------------

fn render_agent(model: &str, prompt: &PromptChoice) -> String {
    render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from(format!("byop:p:{model}").as_str()),
        &[],
        &["read_files".to_string()],
        false,
        &[],
        prompt,
    )
}

fn write_prompt(dir: &Path, relative: &str, content: &str) {
    let path = dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

#[test]
fn every_builtin_system_template_is_registered() {
    for name in BUILTIN_SYSTEM_TEMPLATES {
        assert!(
            env().get_template(&format!("system/{name}.j2")).is_ok(),
            "{name}"
        );
    }
}

#[test]
fn auto_renders_the_template_picked_by_model() {
    // Auto must stay byte-identical to rendering the auto-picked template directly.
    for model in ["claude-sonnet-4-5", "gpt-4o", "deepseek-chat"] {
        let expected = env()
            .get_template(pick_template(model, AgentProviderApiType::OpenAi))
            .unwrap()
            .render(Value::from_serialize(&PromptContext {
                available_tools: vec!["read_files".to_string()],
                ..collect_prompt_context(model, &[])
            }))
            .unwrap();
        assert_eq!(
            render_agent(model, &PromptChoice::Auto),
            expected,
            "{model}"
        );
    }
}

#[test]
fn builtin_choice_replaces_the_model_pick() {
    let local = render_agent("claude-sonnet-4-5", &PromptChoice::Builtin("local".into()));
    let ollama = render_system(
        AgentProviderApiType::Ollama,
        &LLMId::from("byop:p:claude-sonnet-4-5"),
        &[],
        &["read_files".to_string()],
        false,
        &[],
        &PromptChoice::Auto,
    );
    assert_eq!(local, ollama);
    assert_ne!(
        local,
        render_agent("claude-sonnet-4-5", &PromptChoice::Auto)
    );
}

#[test]
fn unusable_choices_fall_back_to_auto() {
    let auto = render_agent("gpt-4o", &PromptChoice::Auto);
    for choice in [
        PromptChoice::Builtin("no-such-family".into()),
        PromptChoice::Builtin("../partials/env".into()),
        PromptChoice::Custom("../../etc/passwd".into()),
    ] {
        assert_eq!(render_agent("gpt-4o", &choice), auto, "{choice:?}");
    }
}

#[test]
fn override_renders_custom_file_with_agent_context() {
    let dir = tempfile::tempdir().unwrap();
    write_prompt(
        dir.path(),
        "agent.j2",
        "Custom for {{ model_id }}\n{% include \"partials/tool_aliases.j2\" %}",
    );
    let ctx = Value::from_serialize(&PromptContext {
        model_id: "m1".into(),
        available_tools: vec!["grep".into()],
        ..Default::default()
    });

    let out = render_override_in(
        Some(dir.path()),
        PromptSlot::Agent,
        &PromptChoice::Custom("agent.j2".into()),
        &ctx,
    )
    .unwrap();
    assert!(out.starts_with("Custom for m1"), "{out}");
    assert!(out.contains("grep"), "{out}");
}

#[test]
fn override_custom_file_can_extend_an_auxiliary_builtin() {
    let dir = tempfile::tempdir().unwrap();
    write_prompt(
        dir.path(),
        "next.j2",
        "{% include \"active_ai/next_command_system.j2\" %}\nEXTRA",
    );
    let ctx = minijinja::context! { user_rules => Vec::<String>::new() };

    let out = render_override_in(
        Some(dir.path()),
        PromptSlot::NextCommand,
        &PromptChoice::Custom("next.j2".into()),
        &ctx,
    )
    .unwrap();
    let builtin = env()
        .get_template("active_ai/next_command_system.j2")
        .unwrap()
        .render(&ctx)
        .unwrap();
    assert_eq!(out, format!("{builtin}\nEXTRA"));
}

#[test]
fn override_falls_back_when_it_cannot_be_used() {
    let dir = tempfile::tempdir().unwrap();
    write_prompt(dir.path(), "broken.j2", "{% if unclosed %}");
    write_prompt(dir.path(), "undefined.j2", "{{ missing.field }}");
    let ctx = minijinja::context! {};

    for (custom_dir, slot, choice) in [
        (Some(dir.path()), PromptSlot::Agent, PromptChoice::Auto),
        (
            Some(dir.path()),
            PromptSlot::Agent,
            PromptChoice::Custom("missing.j2".into()),
        ),
        (
            Some(dir.path()),
            PromptSlot::Agent,
            PromptChoice::Custom("broken.j2".into()),
        ),
        (
            Some(dir.path()),
            PromptSlot::Agent,
            PromptChoice::Custom("undefined.j2".into()),
        ),
        (
            Some(dir.path()),
            PromptSlot::Agent,
            PromptChoice::Custom("/etc/hostname".into()),
        ),
        (
            None,
            PromptSlot::Agent,
            PromptChoice::Custom("broken.j2".into()),
        ),
        // Only the agent slot has built-in alternatives.
        (
            Some(dir.path()),
            PromptSlot::Title,
            PromptChoice::Builtin("default".into()),
        ),
    ] {
        assert_eq!(
            render_override_in(custom_dir, slot, &choice, &ctx),
            None,
            "{slot:?} {choice:?}"
        );
    }
}
