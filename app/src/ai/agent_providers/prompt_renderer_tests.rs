// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use ai_types::{WarpAiExecutionContext, WarpAiOsContext};
use warp_util::local_or_remote_path::LocalOrRemotePath;

use super::*;
use crate::ai::agent::AIAgentContext;

fn runtime(
    ctx: &[AIAgentContext],
    tools: &[String],
    plan_mode: bool,
    rules: &[(Option<String>, String)],
) -> String {
    render_runtime_context(ctx, tools, plan_mode, rules)
}

#[test]
fn render_init_project_command_uses_command_template_arguments() {
    let out = render_init_project_command(Some("focus on test commands"));
    assert!(out.contains("Create or update `AGENTS.md`"), "{out}");
    assert!(out.contains("focus on test commands"), "{out}");
    assert!(out.contains("## Writing rules"), "{out}");
}

#[test]
fn runtime_context_includes_env_block_with_cwd_and_shell() {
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
    let out = runtime(&ctx, &[], false, &[]);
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
fn render_produces_non_empty_for_all_models() {
    // Any model id renders a prompt that names ZapNG.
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
fn runtime_context_includes_skill_path_for_read_skill_tool() {
    use ai::skills::{SkillDescriptor, SkillProvider, SkillReference, SkillScope};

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
    let out = runtime(&ctx, &[], false, &[]);
    assert!(
        out.contains(skill_path),
        "system prompt must expose the skill_path so the model can pass it to read_skill; got: {out}"
    );
}

/// Issue #169 后续:bundled skill 的 BundledSkillId 变体在 BYOP 路径下不可通过
/// read_skill 加载(走 InvokeSkill),因此 system prompt 中不应输出 <skill_path>
/// 以避免模型使用必然失败的 @warp-skill:{id} 值。
#[test]
fn runtime_context_omits_skill_path_for_bundled_skill() {
    use ai::skills::{SkillDescriptor, SkillProvider, SkillReference, SkillScope};
    use warp_core::ui::icons::Icon;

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
    let out = runtime(&ctx, &[], false, &[]);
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
    // render_system never panics; a failed assembly falls back to fallback_system.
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
fn runtime_context_lists_available_tools_dynamically() {
    // 传入的 tool 名字必须出现在 system prompt 里(动态白名单)
    let tools: Vec<String> = vec![
        "run_shell_command".into(),
        "webfetch".into(),
        "websearch".into(),
        "mcp__github__create_issue".into(),
    ];
    let out = runtime(&[], &tools, false, &[]);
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
fn runtime_context_omits_tool_list_when_empty() {
    // tool_names 为空时不渲染白名单段
    let out = runtime(&[], &[], false, &[]);
    assert!(!out.contains("Available Tools"), "{out}");
}

#[test]
fn plan_mode_off_omits_plan_block() {
    let out = runtime(&[], &[], false, &[]);
    assert!(
        !out.contains("Plan Mode (Read-Only)"),
        "plan_mode=false 不应包含 Plan Mode 段: {out}"
    );
}

#[test]
fn plan_mode_on_injects_plan_block() {
    let out = runtime(&[], &[], true, &[]);
    assert!(
        out.contains("Plan Mode (Read-Only)"),
        "plan_mode=true 应包含 Plan Mode 段: {out}"
    );
    assert!(
        out.contains("Stop and wait"),
        "plan_mode=true 应包含 Stop and wait 引导: {out}"
    );
}

// Issue #116:全局 Rules(用户在 设置 → Agents → Rules 创建)必须注入 system prompt。
// 下面三个用例覆盖 `partials/user_rules.j2` 的关键分支。

#[test]
fn runtime_context_omits_user_rules_block_when_empty() {
    let out = runtime(&[], &[], false, &[]);
    assert!(
        !out.contains("# User rules"),
        "user_rules 为空时不应渲染 user rules 区块: {out}"
    );
}

#[test]
fn runtime_context_includes_user_rules_when_present() {
    let rules = vec![(
        Some("My rule".to_string()),
        "Always use snake_case in Rust.".to_string(),
    )];
    let out = runtime(&[], &[], false, &rules);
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
fn runtime_context_includes_user_rules() {
    let rules = vec![(Some("家族覆盖".to_string()), "snake_case only.".to_string())];
    let out = runtime(&[], &[], false, &rules);
    assert!(out.contains("snake_case only."), "{out}");
}

#[test]
fn render_user_rules_separates_multiple_rules_with_blank_line() {
    // 多条规则之间应有空行分隔(`{% if not loop.last %}`),最后一条之后不留空行。
    let rules = vec![
        (Some("R1".to_string()), "first content".to_string()),
        (Some("R2".to_string()), "second content".to_string()),
        (Some("R3".to_string()), "third content".to_string()),
    ];
    let out = runtime(&[], &[], false, &rules);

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
    let out = runtime(&[], &[], false, &rules);
    assert!(out.contains("# User rules"), "{out}");
    assert!(out.contains("Be terse."), "{out}");
    // 无 name 时不应渲染空的 `## ` 标题行
    assert!(
        !out.contains("## \n"),
        "无 name 时不应渲染空的 '## ' 标题: {out}"
    );
}

#[test]
fn render_includes_thinking_language_for_every_model() {
    // The thinking-language section closes the prompt whatever the model's traits, so a model
    // asked in Chinese does not reason in English.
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
            out.trim_end()
                .ends_with("Your user-facing response should also use the same language."),
            "id={id} should end with the thinking-language section: {out}"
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
fn thinking_language_is_in_the_system_prompt_and_tools_in_runtime_context() {
    // The system prompt keeps the stable reasoning-language meta-rule; the visible tool list
    // is a changing runtime fact and lives in the appended context snapshot.
    let system = render_system(
        AgentProviderApiType::OpenAi,
        &LLMId::from("byop:p:claude-sonnet-4-5"),
        &[],
        &["read_files".to_string()],
        false,
        &[],
        &PromptChoice::Auto,
    );
    assert!(system.contains("# Thinking language"), "{system}");
    assert!(!system.contains("# Available Tools"), "{system}");
    let context = runtime(&[], &["read_files".to_string()], false, &[]);
    assert!(context.contains("# Available Tools"), "{context}");
    assert!(context.contains("read_files"), "{context}");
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
fn auto_renders_the_prompt_assembled_for_the_model() {
    // Auto must stay byte-identical to assembling the model's sections directly.
    for model in [
        "claude-sonnet-4-5",
        "gpt-4o",
        "gpt-5-codex",
        "trinity-v1",
        "deepseek-chat",
    ] {
        let config = PromptConfig::builtin();
        let expected = config
            .assemble(
                env(),
                &config.traits(model, AgentProviderApiType::OpenAi),
                &Value::from_serialize(&PromptContext {
                    model_id: model.to_owned(),
                    ..Default::default()
                }),
            )
            .unwrap();
        assert_eq!(
            render_agent(model, &PromptChoice::Auto),
            expected,
            "{model}"
        );
    }
}

#[test]
fn system_prompt_ignores_everything_but_the_model() {
    // The cached prefix: the working directory, the date, the tools, the rules and plan mode
    // never reach the system prompt, so it is the same bytes through a conversation.
    let model = LLMId::from("byop:p:deepseek-chat");
    let bare = render_system(
        AgentProviderApiType::OpenAi,
        &model,
        &[],
        &[],
        false,
        &[],
        &PromptChoice::Auto,
    );
    let ctx = vec![AIAgentContext::Directory {
        pwd: Some("/home/user/project".into()),
        home_dir: Some("/home/user".into()),
        are_file_symbols_indexed: false,
    }];
    let loaded = render_system(
        AgentProviderApiType::OpenAi,
        &model,
        &ctx,
        &["read_files".to_string()],
        true,
        &[(None, "Be terse.".to_string())],
        &PromptChoice::Auto,
    );
    assert_eq!(bare, loaded);
    assert!(
        bare.contains("powered by the deepseek-chat model"),
        "{bare}"
    );
}

#[test]
fn unusable_choices_fall_back_to_auto() {
    let auto = render_agent("gpt-4o", &PromptChoice::Auto);
    for choice in [
        PromptChoice::Custom("no-such-file.j2".into()),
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
fn override_custom_file_can_include_agent_sections() {
    let dir = tempfile::tempdir().unwrap();
    write_prompt(
        dir.path(),
        "agent.j2",
        "My persona.\n{% include \"sections/tool_shell.j2\" %}",
    );
    let out = render_override_in(
        Some(dir.path()),
        PromptSlot::Agent,
        &PromptChoice::Custom("agent.j2".into()),
        &minijinja::context! { model_id => "m1" },
    )
    .unwrap();
    assert!(out.starts_with("My persona.\n`run_shell_command`"), "{out}");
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
    ] {
        assert_eq!(
            render_override_in(custom_dir, slot, &choice, &ctx),
            None,
            "{slot:?} {choice:?}"
        );
    }
}

#[test]
fn no_section_trusts_system_reminder_tags() {
    // ZapNG's runtime context is appended as its own message, and no system prompt may tell
    // the model that a <system-reminder> tag in tool output or other untrusted text speaks for
    // the system: only text ZapNG itself appends may.
    let ctx = Value::from_serialize(collect_prompt_context("test-model", &[]));
    for section in &PromptConfig::builtin().sections {
        let template = system_prompt::template_name(&section.name);
        let out = super::env()
            .get_template(&template)
            .and_then(|template| template.render(&ctx))
            .unwrap_or_else(|e| panic!("{template} failed to render: {e}"));
        assert!(!out.trim().is_empty(), "{template} rendered empty");
        assert!(
            !out.contains("system-reminder"),
            "{template} mentions system-reminder"
        );
    }
}

// -- Prompt configurations -------------------------------------------------

fn render_with_config(dir: &Path, model: &str, relative: &str) -> String {
    render_system_in(
        Some(dir),
        AgentProviderApiType::OpenAi,
        model,
        &PromptChoice::Custom(relative.into()),
    )
}

#[test]
fn configuration_file_is_laid_over_the_default() {
    let dir = tempfile::tempdir().unwrap();
    write_prompt(
        dir.path(),
        "terse.toml",
        r#"
[[model]]
id_contains = ["deepseek"]
tool_calls = "serial"

[[section]]
name = "objectivity"
enabled = false

[[section]]
name = "tone_and_style"
text = "Answer in one line for {{ model_id }}."

[[section]]
name = "house_rules"
text = "Never touch the vendor directory."
"#,
    );
    let default = render_agent("deepseek-chat", &PromptChoice::Auto);
    let out = render_with_config(dir.path(), "deepseek-chat", "terse.toml");

    assert!(
        out.contains("Answer in one line for deepseek-chat."),
        "{out}"
    );
    assert!(!out.contains("# Tone and style"), "{out}");
    assert!(!out.contains("# Professional objectivity"), "{out}");
    assert!(out.contains("Use exactly one tool per message."), "{out}");
    // The added section sits between the behaviour sections and the tool-call section.
    let house = out.find("Never touch the vendor directory.").unwrap();
    assert!(out.find("# Code references").unwrap() < house, "{out}");
    assert!(house < out.find("# Tool calls").unwrap(), "{out}");
    // What the file does not name is the default's.
    for kept in ["# Doing tasks", "`run_shell_command`: check the exit code"] {
        assert!(default.contains(kept) && out.contains(kept), "{kept}");
    }
    // The same file gives the same bytes: the cached prefix holds through a conversation.
    assert_eq!(
        out,
        render_with_config(dir.path(), "deepseek-chat", "terse.toml")
    );
}

#[test]
fn empty_configuration_is_the_default() {
    let dir = tempfile::tempdir().unwrap();
    write_prompt(dir.path(), "empty.toml", "");
    for model in ["deepseek-chat", "gpt-4o", "trinity-v1"] {
        assert_eq!(
            render_with_config(dir.path(), model, "empty.toml"),
            render_agent(model, &PromptChoice::Auto),
            "{model}"
        );
    }
}

#[test]
fn unusable_configuration_falls_back_to_the_default() {
    let dir = tempfile::tempdir().unwrap();
    write_prompt(dir.path(), "syntax.toml", "[[section]\nname = ");
    write_prompt(
        dir.path(),
        "unknown.toml",
        "[[section]]\nname = \"a\"\ncolour = 1\n",
    );
    write_prompt(
        dir.path(),
        "notext.toml",
        "[[section]]\nname = \"brand_new\"\n",
    );
    write_prompt(
        dir.path(),
        "template.toml",
        "[[section]]\nname = \"tools\"\ntext = \"{% if %}\"\n",
    );
    let default = render_agent("gpt-4o", &PromptChoice::Auto);
    for file in [
        "syntax.toml",
        "unknown.toml",
        "notext.toml",
        "template.toml",
        "missing.toml",
        "../outside.toml",
    ] {
        assert_eq!(
            render_with_config(dir.path(), "gpt-4o", file),
            default,
            "{file}"
        );
    }
}
