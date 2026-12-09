use ::settings::Setting;
use settings_value::SettingsValue;
use strum::IntoEnumIterator;
use warp_cli::agent::Harness;
use warpui::{App, EntityId, SingletonEntity};

use super::*;
use crate::ai::blocklist::BlocklistAIHistoryModel;
use crate::settings::AISettings;
use crate::test_util::terminal::{add_window_with_terminal, initialize_app_for_terminal_view};

fn new_conversation(app: &mut App) -> AIConversationId {
    app.update(|ctx| {
        BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, ctx| {
            history.start_new_conversation(EntityId::new(), false, false, ctx)
        })
    })
}

fn set_default(app: &mut App, setting: AgentHarnessDefault) {
    app.update(|ctx| {
        AISettings::handle(ctx).update(ctx, |settings, ctx| {
            settings
                .agent_harness_default
                .set_value(setting, ctx)
                .expect("write the default agent setting");
        });
    });
}

#[test]
fn the_setting_defaults_to_zapngs_own_agent() {
    assert_eq!(AgentHarnessDefault::default(), AgentHarnessDefault::ZapNG);
    assert_eq!(
        AgentHarnessDefault::iter().collect::<Vec<_>>(),
        vec![
            AgentHarnessDefault::ZapNG,
            AgentHarnessDefault::Claude,
            AgentHarnessDefault::Codex,
            AgentHarnessDefault::AskEveryTime,
        ]
    );
}

#[test]
fn only_ask_every_time_asks_and_only_before_a_conversation_starts() {
    assert!(should_ask_for_new_conversation(
        AgentHarnessDefault::AskEveryTime,
        0,
        false
    ));
    assert!(!should_ask_for_new_conversation(
        AgentHarnessDefault::AskEveryTime,
        1,
        false
    ));
    assert!(!should_ask_for_new_conversation(
        AgentHarnessDefault::AskEveryTime,
        0,
        true
    ));
    assert!(!should_ask_for_new_conversation(
        AgentHarnessDefault::ZapNG,
        0,
        false
    ));
    assert!(!should_ask_for_new_conversation(
        AgentHarnessDefault::Claude,
        0,
        false
    ));
}

#[test]
fn ask_picker_is_shown_for_a_new_conversation_under_ask_every_time() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        set_default(&mut app, AgentHarnessDefault::AskEveryTime);
        let conversation_id = new_conversation(&mut app);
        app.update(|ctx| {
            let asking = AgentHarnessModel::handle(ctx)
                .update(ctx, |model, ctx| model.should_ask(conversation_id, ctx));
            assert!(asking);
            AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model.answer_ask(conversation_id, AgentHarnessChoice::Claude, ctx)
            });
            assert!(
                !AgentHarnessModel::handle(ctx)
                    .update(ctx, |model, ctx| model.should_ask(conversation_id, ctx))
            );
        });
    });
}

#[test]
fn an_explicit_default_is_used_without_asking() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        set_default(&mut app, AgentHarnessDefault::Codex);
        let conversation_id = new_conversation(&mut app);
        app.update(|ctx| {
            let current = AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model.state(conversation_id, ctx).current()
            });
            assert_eq!(current, Some(Harness::Codex));
            assert!(
                !AgentHarnessModel::handle(ctx)
                    .update(ctx, |model, ctx| model.should_ask(conversation_id, ctx))
            );
        });
    });
}

#[test]
fn a_switch_waits_for_the_next_send() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        set_default(&mut app, AgentHarnessDefault::ZapNG);
        let conversation_id = new_conversation(&mut app);
        app.update(|ctx| {
            AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model.select(conversation_id, AgentHarnessChoice::Claude, ctx)
            });
            let state = AgentHarnessModel::handle(ctx)
                .update(ctx, |model, ctx| model.state(conversation_id, ctx).clone());
            assert_eq!(state.current(), Some(Harness::Oz));
            assert_eq!(state.pending(), Some(Harness::Claude));
            assert!(state.is_banner_visible());

            let target = AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model.activate_for_send(conversation_id, ctx)
            });
            assert_eq!(target, Harness::Claude);
            let state = AgentHarnessModel::handle(ctx)
                .update(ctx, |model, ctx| model.state(conversation_id, ctx).clone());
            assert_eq!(state.current(), Some(Harness::Claude));
            assert_eq!(state.pending(), None);
            assert!(!state.is_banner_visible());
        });
    });
}

#[test]
fn the_banner_can_be_dismissed_and_goes_away_when_the_agent_starts() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        set_default(&mut app, AgentHarnessDefault::ZapNG);
        let conversation_id = new_conversation(&mut app);
        app.update(|ctx| {
            AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model.select(conversation_id, AgentHarnessChoice::Codex, ctx)
            });
            assert!(
                AgentHarnessModel::handle(ctx)
                    .update(ctx, |model, ctx| model.banner_visible(conversation_id, ctx))
            );
            AgentHarnessModel::handle(ctx)
                .update(ctx, |model, ctx| model.dismiss_banner(conversation_id, ctx));
            assert!(
                !AgentHarnessModel::handle(ctx)
                    .update(ctx, |model, ctx| model.banner_visible(conversation_id, ctx))
            );

            AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model.select(conversation_id, AgentHarnessChoice::Claude, ctx)
            });
            assert!(
                AgentHarnessModel::handle(ctx)
                    .update(ctx, |model, ctx| model.banner_visible(conversation_id, ctx))
            );
            AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model.note_run_started(conversation_id, Harness::Claude, ctx)
            });
            assert!(
                !AgentHarnessModel::handle(ctx)
                    .update(ctx, |model, ctx| model.banner_visible(conversation_id, ctx))
            );
        });
    });
}

#[test]
fn choosing_the_current_agent_cancels_the_pending_switch() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        set_default(&mut app, AgentHarnessDefault::ZapNG);
        let conversation_id = new_conversation(&mut app);
        app.update(|ctx| {
            AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model.select(conversation_id, AgentHarnessChoice::Claude, ctx);
                model.select(conversation_id, AgentHarnessChoice::ZapNG, ctx);
            });
            let state = AgentHarnessModel::handle(ctx)
                .update(ctx, |model, ctx| model.state(conversation_id, ctx).clone());
            assert_eq!(state.current(), Some(Harness::Oz));
            assert_eq!(state.pending(), None);
            assert!(!state.is_banner_visible());
        });
    });
}

#[test]
fn harness_names_parse_and_complete() {
    assert_eq!(
        AgentHarnessChoice::parse("claude"),
        Some(AgentHarnessChoice::Claude)
    );
    assert_eq!(
        AgentHarnessChoice::parse("claude-code"),
        Some(AgentHarnessChoice::Claude)
    );
    assert_eq!(
        AgentHarnessChoice::parse("codex"),
        Some(AgentHarnessChoice::Codex)
    );
    assert_eq!(
        AgentHarnessChoice::parse("zapng"),
        Some(AgentHarnessChoice::ZapNG)
    );
    assert_eq!(
        AgentHarnessChoice::parse("zap-ng"),
        Some(AgentHarnessChoice::ZapNG)
    );
    assert_eq!(AgentHarnessChoice::parse("oz"), None);
    assert_eq!(AgentHarnessChoice::parse("gemini"), None);
    assert_eq!(AgentHarnessChoice::ZapNG.config_name(), "zapng");
    assert_eq!(
        AgentHarnessChoice::completion_names(),
        ["zapng", "claude", "codex"]
    );
}

#[test]
fn the_old_oz_harness_name_is_rejected_with_the_invalid_agent_text() {
    crate::i18n::init(Some("en"));
    assert_eq!(AgentHarnessChoice::parse("oz"), None);
    let message = crate::t!("agent-harness-command-invalid");
    assert!(
        message.contains("/harness zapng"),
        "the invalid-agent text should name the accepted command, got {message:?}"
    );
    assert!(
        !message.contains("/harness oz"),
        "the invalid-agent text should not offer the old name, got {message:?}"
    );
}

#[test]
fn the_default_agent_setting_stores_zapng_for_zapngs_own_agent() {
    assert_eq!(
        AgentHarnessDefault::ZapNG.to_file_value(),
        serde_json::json!("zapng")
    );
    assert_eq!(
        AgentHarnessDefault::from_file_value(&serde_json::json!("zapng")),
        Some(AgentHarnessDefault::ZapNG)
    );
    assert_eq!(
        AgentHarnessDefault::from_file_value(&serde_json::json!("oz")),
        None,
        "the unreleased setting has no migration from Warp's old value"
    );
}

#[test]
fn the_harness_command_is_registered_with_its_agent_names() {
    crate::i18n::init(Some("en"));
    assert!(
        crate::search::slash_command_menu::static_commands::commands::COMMAND_REGISTRY
            .get_command_with_name("/harness")
            .is_some()
    );
    assert_eq!(
        crate::search::slash_command_menu::static_commands::commands::HARNESS
            .argument
            .as_ref()
            .and_then(|argument| argument.hint_text),
        Some("zapng | claude | codex")
    );
}

#[test]
fn the_next_queued_message_takes_the_pending_switch_too() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        set_default(&mut app, AgentHarnessDefault::ZapNG);
        let conversation_id = new_conversation(&mut app);
        app.update(|ctx| {
            AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model.select(conversation_id, AgentHarnessChoice::Codex, ctx)
            });
            // A message queued while the previous agent was busy is dispatched through the same
            // `activate_for_send` boundary as a direct send.
            let target = AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model.activate_for_send(conversation_id, ctx)
            });
            assert_eq!(target, Harness::Codex);
            let state = AgentHarnessModel::handle(ctx)
                .update(ctx, |model, ctx| model.state(conversation_id, ctx).clone());
            assert_eq!(state.current(), Some(Harness::Codex));
            assert_eq!(state.pending(), None);
        });
    });
}

#[test]
fn the_harness_slash_command_parses_its_argument() {
    use crate::ai::blocklist::SlashCommandRequest;

    assert!(matches!(
        SlashCommandRequest::from_query("/harness claude"),
        Some(SlashCommandRequest::Harness {
            choice: Some(AgentHarnessChoice::Claude)
        })
    ));
    assert!(matches!(
        SlashCommandRequest::from_query("/harness codex"),
        Some(SlashCommandRequest::Harness {
            choice: Some(AgentHarnessChoice::Codex)
        })
    ));
    assert!(matches!(
        SlashCommandRequest::from_query("/harness"),
        Some(SlashCommandRequest::Harness { choice: None })
    ));
    assert!(SlashCommandRequest::from_query("/agent").is_none());
}

#[test]
fn an_interface_run_stays_alive_between_turns_until_it_is_switched_away() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        set_default(&mut app, AgentHarnessDefault::ZapNG);
        let terminal = add_window_with_terminal(&mut app, None);
        let conversation_id = terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                controller.bind_native_prompt_conversation(None, ctx)
            })
        });

        app.update(|ctx| {
            let terminal = terminal.clone();
            AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model
                    .start_run(
                        conversation_id,
                        Harness::Claude,
                        Some(Harness::Oz),
                        "keep the session open".to_owned(),
                        None,
                        std::env::temp_dir(),
                        terminal,
                        ctx,
                    )
                    .expect("the run should be hosted in the conversation's pane");
                let driver = model
                    .runs
                    .get(&conversation_id)
                    .expect("the run's driver is kept for the next prompt")
                    .clone();
                assert_eq!(
                    driver.as_ref(ctx).idle_on_complete(),
                    Some(INTERFACE_RUN_IDLE_TIMEOUT),
                    "a completed turn must not end the run the next prompt is meant to join"
                );
            });
        });
    });
}
