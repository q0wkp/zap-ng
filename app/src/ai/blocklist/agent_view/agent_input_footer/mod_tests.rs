use warp_multi_agent_api::response_event::stream_finished::TokenUsage;
use warpui::{App, SingletonEntity};

use super::*;
use crate::ai::agent::conversation::ConversationStatus;
use crate::ai::blocklist::history_model::BlocklistAIHistoryModel;
use crate::test_util::add_window_with_terminal;
use crate::test_util::terminal::initialize_app_for_terminal_view;

fn token_usage(total_input: u32, output: u32) -> Vec<TokenUsage> {
    vec![TokenUsage {
        model_id: "model-a".to_string(),
        total_input,
        output,
        input_cache_read: 0,
        input_cache_write: 0,
        cost_in_cents: 0.0,
    }]
}

/// The footer's usage tooltip must track real usage: a conversation without
/// token counts shows an em dash rather than a zero, and a finished request
/// moves the tooltip's figure.
#[test]
fn agent_footer_usage_tooltip_updates_on_usage_events() {
    App::test((), |mut app| async move {
        crate::i18n::init(Some("en"));
        initialize_app_for_terminal_view(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);

        // Events flush when the outermost update finishes, so the usage events
        // are driven at the app level and asserted afterwards.
        let conversation_id = app.update(|ctx| {
            BlocklistAIHistoryModel::handle(ctx).update(ctx, |model, ctx| {
                let conversation_id =
                    model.start_new_conversation(terminal.id(), false, false, ctx);
                model.set_active_conversation_id(conversation_id, terminal.id(), ctx);
                conversation_id
            })
        });

        let tooltip = terminal.update(&mut app, |view, ctx| {
            let footer = view.input().as_ref(ctx).agent_input_footer().as_ref(ctx);
            footer.usage_tooltip_for_test(ctx)
        });
        assert_eq!(tooltip.as_deref(), Some("Conversation usage: \u{2014}"));

        app.update(|ctx| {
            BlocklistAIHistoryModel::handle(ctx).update(ctx, |model, ctx| {
                model.update_conversation_cost_and_usage_for_request(
                    conversation_id,
                    None,
                    token_usage(4_400, 100),
                    None,
                    true,
                );
                model.update_conversation_status(
                    terminal.id(),
                    conversation_id,
                    ConversationStatus::Success,
                    ctx,
                );
            });
        });

        let tooltip = terminal.update(&mut app, |view, ctx| {
            let footer = view.input().as_ref(ctx).agent_input_footer().as_ref(ctx);
            footer.usage_tooltip_for_test(ctx)
        });
        assert_eq!(tooltip.as_deref(), Some("Conversation usage: 4.5k tokens"));
    });
}

/// Opening the popover makes the footer consult the terminal's menu positioning provider,
/// which locks the terminal model. Rendering must not still be holding that lock.
#[test]
fn agent_footer_usage_popover_renders_with_terminal_positioning_provider() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);

        let conversation_id = app.update(|ctx| {
            BlocklistAIHistoryModel::handle(ctx).update(ctx, |model, ctx| {
                let conversation_id =
                    model.start_new_conversation(terminal.id(), false, false, ctx);
                model.set_active_conversation_id(conversation_id, terminal.id(), ctx);
                model.update_conversation_cost_and_usage_for_request(
                    conversation_id,
                    None,
                    token_usage(1_000, 10),
                    None,
                    true,
                );
                conversation_id
            })
        });

        let footer = terminal.read(&app, |view, ctx| {
            view.input().as_ref(ctx).agent_input_footer().clone()
        });

        footer.update(&mut app, |footer, ctx| {
            footer.handle_action(&AgentInputFooterAction::ToggleUsagePopover, ctx);
        });

        footer.read(&app, |footer, ctx| {
            assert!(footer.usage_popover_open);
            assert_eq!(
                footer.usage_popover.as_ref(ctx).conversation_id(),
                Some(conversation_id)
            );
            // Would deadlock if the render path still held the terminal model's lock
            // while the usage item asks the positioning provider.
            let _ = footer.render(ctx);
        });
    });
}
