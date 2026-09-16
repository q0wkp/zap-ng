use std::collections::HashMap;

use warpui::elements::ChildView;
use warpui::platform::WindowStyle;
use warpui::{App, SingletonEntity, ViewHandle};

use super::*;
use crate::ai::agent::conversation::ConversationStatus;
use crate::test_util::add_window_with_terminal;
use crate::test_util::terminal::initialize_app_for_terminal_view;

fn model(id: &str, warp_tokens: u32, category: &str) -> ModelTokenUsage {
    ModelTokenUsage {
        model_id: id.to_string(),
        warp_tokens,
        warp_token_usage_by_category: HashMap::from([(category.to_string(), warp_tokens)]),
        ..Default::default()
    }
}

fn token_usage(
    model_id: &str,
    total_input: u32,
    output: u32,
    input_cache_read: u32,
    input_cache_write: u32,
) -> TokenUsage {
    TokenUsage {
        model_id: model_id.to_string(),
        total_input,
        output,
        input_cache_read,
        input_cache_write,
        cost_in_cents: 0.0,
    }
}

#[test]
fn model_usage_rows_drops_zero_token_models() {
    let models = vec![
        model("gpt-5.5", 100, PRIMARY_AGENT_CATEGORY),
        ModelTokenUsage {
            model_id: "unused-model".to_string(),
            ..Default::default()
        },
    ];
    let rows = model_usage_rows(&models, &HashMap::new());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label, "gpt-5.5");
}

#[test]
fn model_usage_rows_sorts_primary_agent_first() {
    let models = vec![
        model("codex-model", 50, FULL_TERMINAL_USE_CATEGORY),
        model("primary-model", 100, PRIMARY_AGENT_CATEGORY),
        model("auto-model", 10, "other_category"),
    ];
    let rows = model_usage_rows(&models, &HashMap::new());
    assert_eq!(rows[0].label, "primary-model");
    assert_eq!(rows[0].role, Some(ModelRole::PrimaryAgent));
}

#[test]
fn model_usage_rows_assigns_full_terminal_use_role() {
    let models = vec![model("codex-model", 50, FULL_TERMINAL_USE_CATEGORY)];
    let rows = model_usage_rows(&models, &HashMap::new());
    assert_eq!(rows[0].role, Some(ModelRole::FullTerminalUse));
}

#[test]
fn model_usage_rows_has_no_role_for_unknown_categories() {
    let models = vec![model("auto-model", 10, "some_other_category")];
    let rows = model_usage_rows(&models, &HashMap::new());
    assert_eq!(rows[0].role, None);
}

/// The primary-agent role is the default, so it earns no badge; every other
/// known role does.
#[test]
fn primary_agent_role_has_no_badge_label() {
    crate::i18n::init(Some("en"));
    assert_eq!(ModelRole::PrimaryAgent.badge_label(), None);
    assert_eq!(
        ModelRole::FullTerminalUse.badge_label().as_deref(),
        Some("Full Terminal Use")
    );
}

#[test]
fn model_usage_rows_joins_token_counts_by_model_id() {
    let models = vec![
        model("gpt-5.5", 100, PRIMARY_AGENT_CATEGORY),
        model("codex-model", 50, FULL_TERMINAL_USE_CATEGORY),
    ];
    let charged_usage_by_key = HashMap::from([(
        "gpt-5.5".to_string(),
        ModelChargedUsage {
            input_tokens: 120,
            ..Default::default()
        },
    )]);
    let rows = model_usage_rows(&models, &charged_usage_by_key);
    let gpt_row = rows.iter().find(|r| r.label == "gpt-5.5").unwrap();
    let codex_row = rows.iter().find(|r| r.label == "codex-model").unwrap();
    assert_eq!(gpt_row.tokens, 120);
    assert!(gpt_row.charged_usage.is_some());
    assert_eq!(codex_row.tokens, 50);
    assert!(codex_row.charged_usage.is_none());
}

/// ZapNG's own agent reports per-request token counts without a persisted
/// usage row, so such counts must still get a row of their own.
#[test]
fn model_usage_rows_adds_counted_models_missing_from_token_usage() {
    let charged_usage_by_key = HashMap::from([
        (
            "byop-model".to_string(),
            ModelChargedUsage {
                input_tokens: 700,
                output_tokens: 30,
                ..Default::default()
            },
        ),
        ("empty-model".to_string(), ModelChargedUsage::default()),
    ]);
    let rows = model_usage_rows(&[], &charged_usage_by_key);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key, ModelRowKey::Standard("byop-model".to_string()));
    assert_eq!(rows[0].label, "byop-model");
    assert_eq!(rows[0].role, None);
    assert_eq!(rows[0].tokens, 730);
}

/// A row's figure is what its expanded breakdown adds up to, cache buckets
/// included.
#[test]
fn model_usage_row_totals_match_the_breakdown_rows() {
    let charged_usage = ModelChargedUsage {
        input_tokens: 1_000,
        output_tokens: 500,
        input_cache_read_tokens: 300,
        input_cache_write_tokens: 200,
    };
    let models = vec![model("gpt-5.5", 42, PRIMARY_AGENT_CATEGORY)];
    let charged_usage_by_key = HashMap::from([("gpt-5.5".to_string(), charged_usage)]);

    let rows = model_usage_rows(&models, &charged_usage_by_key);

    assert_eq!(rows[0].tokens, 2_000);
}

/// Without per-request counts there is no breakdown to reconcile against, so
/// the row falls back to the reported token count.
#[test]
fn model_usage_row_falls_back_to_reported_tokens_without_counts() {
    let models = vec![model("gpt-5.5", 100, PRIMARY_AGENT_CATEGORY)];
    let rows = model_usage_rows(&models, &HashMap::new());
    assert_eq!(rows[0].tokens, 100);
    assert_eq!(rows[0].charged_usage, None);
}

/// The section summary is what users compare against the rows, so it must be
/// their exact sum.
#[test]
fn row_totals_sum_the_displayed_rows() {
    let models = vec![
        model("gpt-5.5", 100, PRIMARY_AGENT_CATEGORY),
        model("codex-model", 50, FULL_TERMINAL_USE_CATEGORY),
    ];
    let charged_usage_by_key = HashMap::from([(
        "byop-model".to_string(),
        ModelChargedUsage {
            output_tokens: 25,
            ..Default::default()
        },
    )]);
    let rows = model_usage_rows(&models, &charged_usage_by_key);
    assert_eq!(RowTotals::of_model_rows(&rows).tokens, 175);
}

/// The provider's input count includes the cached tokens, so the input bucket
/// holds only the uncached part and the buckets add up to input plus output.
#[test]
fn sum_charged_usage_by_key_takes_the_cached_tokens_out_of_the_input() {
    let by_key = sum_charged_usage_by_key(&[token_usage("model-a", 1_200, 300, 1_000, 50)]);
    let usage = by_key.get("model-a").unwrap();
    assert_eq!(usage.input_tokens, 150);
    assert_eq!(usage.input_cache_read_tokens, 1_000);
    assert_eq!(usage.input_cache_write_tokens, 50);
    assert_eq!(usage.output_tokens, 300);
    assert_eq!(usage.tokens(), 1_500);
}

#[test]
fn sum_charged_usage_by_key_sums_per_model() {
    let by_key = sum_charged_usage_by_key(&[
        token_usage("model-a", 100, 10, 0, 0),
        token_usage("model-b", 40, 4, 0, 0),
        token_usage("model-a", 200, 20, 0, 0),
    ]);
    assert_eq!(by_key.len(), 2);
    assert_eq!(by_key.get("model-a").unwrap().tokens(), 330);
    assert_eq!(by_key.get("model-b").unwrap().tokens(), 44);
}

/// A provider that reports more cached tokens than input tokens must not
/// wrap the input bucket around.
#[test]
fn sum_charged_usage_by_key_saturates_the_uncached_input() {
    let by_key = sum_charged_usage_by_key(&[token_usage("model-a", 10, 5, 20, 0)]);
    assert_eq!(by_key.get("model-a").unwrap().input_tokens, 0);
}

#[test]
fn format_token_count_abbreviates_above_1000() {
    assert_eq!(format_token_count(500), "500");
    assert_eq!(format_token_count(9600), "9.6k");
    assert_eq!(format_token_count(1000), "1.0k");
}

#[test]
fn format_token_count_abbreviates_above_1_000_000_as_m() {
    assert_eq!(format_token_count(1_000_000), "1.0M");
    assert_eq!(format_token_count(1_614_700), "1.6M");
}

/// A count that rounds up to the next unit is promoted rather than rendered as
/// "1000.0k".
#[test]
fn format_token_count_promotes_counts_that_round_up_to_the_next_unit() {
    assert_eq!(format_token_count(999_999), "1.0M");
    assert_eq!(format_token_count(999_500), "1.0M");
    assert_eq!(format_token_count(999_499), "999.5k");
}

#[test]
fn exact_token_count_tooltip_is_none_below_abbreviation_threshold() {
    assert_eq!(exact_token_count_tooltip(500), None);
    assert_eq!(exact_token_count_tooltip(999), None);
}

#[test]
fn exact_token_count_tooltip_shows_comma_separated_count_when_abbreviated() {
    crate::i18n::init(Some("en"));
    assert_eq!(
        exact_token_count_tooltip(9614),
        Some("9,614 tokens".to_string())
    );
    assert_eq!(
        exact_token_count_tooltip(1_614_700),
        Some("1,614,700 tokens".to_string())
    );
}

#[test]
fn format_token_total_abbreviates_and_pluralizes() {
    crate::i18n::init(Some("en"));
    assert_eq!(format_token_total(1), "1 token");
    assert_eq!(format_token_total(500), "500 tokens");
    assert_eq!(format_token_total(9600), "9.6k tokens");
}

#[test]
fn format_tool_call_count_pluralizes() {
    crate::i18n::init(Some("en"));
    assert_eq!(format_tool_call_count(1), "1 call");
    assert_eq!(format_tool_call_count(2), "2 calls");
    assert_eq!(format_tool_call_count(0), "0 calls");
}

/// A conversation with no token counts renders an em dash rather than a
/// fabricated zero, and has no usage to show.
#[test]
fn conversation_total_text_shows_em_dash_without_usage_data() {
    let conversation = AIConversation::new(false);
    assert_eq!(conversation_total_text(&conversation), EM_DASH);
    assert!(!conversation_has_usage(&conversation));
}

#[test]
fn conversation_total_text_sums_the_reported_token_counts() {
    crate::i18n::init(Some("en"));
    let mut conversation = AIConversation::new(false);
    conversation
        .update_cost_and_usage_for_request(
            None,
            vec![
                token_usage("model-a", 1_200, 300, 1_000, 50),
                token_usage("model-b", 100, 20, 0, 0),
            ],
            None,
            true,
        )
        .unwrap();
    assert!(conversation_has_usage(&conversation));
    assert_eq!(conversation_total_text(&conversation), "1.6k tokens");
}

/// Hosts the popover in a window's rendered tree, so the framework's
/// invalidation-driven render pass can be observed through render counts.
struct UsagePopoverHostView {
    popover: ViewHandle<UsagePopoverView>,
}

impl Entity for UsagePopoverHostView {
    type Event = ();
}

impl TypedActionView for UsagePopoverHostView {
    type Action = ();
}

impl UsagePopoverHostView {
    fn new(conversation_id: AIConversationId, ctx: &mut ViewContext<Self>) -> Self {
        let popover =
            ctx.add_typed_action_view(|ctx| UsagePopoverView::new(Some(conversation_id), ctx));
        Self { popover }
    }
}

impl View for UsagePopoverHostView {
    fn ui_name() -> &'static str {
        "UsagePopoverHostView"
    }

    fn render(&self, _app: &AppContext) -> Box<dyn Element> {
        ChildView::new(&self.popover).finish()
    }
}

/// The popover must react to the events that follow a usage update of its own
/// conversation (the footer's re-renders don't reach it as a child view) and
/// ignore those of other conversations. The observable is the framework's
/// render pass: such an event for the popover's conversation must produce a
/// re-render.
#[test]
fn usage_popover_reacts_to_its_conversations_usage_events() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);

        let (conversation_id, other_conversation_id) = app.update(|ctx| {
            BlocklistAIHistoryModel::handle(ctx).update(ctx, |model, ctx| {
                let conversation_id =
                    model.start_new_conversation(terminal.id(), false, false, ctx);
                let other_conversation_id =
                    model.start_new_conversation(terminal.id(), false, false, ctx);
                (conversation_id, other_conversation_id)
            })
        });

        let (_, host) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            UsagePopoverHostView::new(conversation_id, ctx)
        });
        let popover_render_count = |app: &mut App, host: &ViewHandle<UsagePopoverHostView>| {
            host.update(app, |host_view, ctx| {
                host_view.popover.as_ref(ctx).render_count_for_test()
            })
        };
        let baseline = popover_render_count(&mut app, &host);

        // A finished request stores its token counts, then the stream's status
        // update follows. Events flush when the outermost update finishes, so
        // event dispatch and the assertion are kept in separate app-level
        // updates.
        let report_usage = |app: &mut App, id: AIConversationId, input: u32| {
            app.update(|ctx| {
                BlocklistAIHistoryModel::handle(ctx).update(ctx, |model, ctx| {
                    model.update_conversation_cost_and_usage_for_request(
                        id,
                        None,
                        vec![token_usage("model-a", input, 10, 0, 0)],
                        None,
                        true,
                    );
                    model.update_conversation_status(
                        terminal.id(),
                        id,
                        ConversationStatus::Success,
                        ctx,
                    );
                });
            });
        };
        report_usage(&mut app, conversation_id, 2_490);
        let after_own_event = popover_render_count(&mut app, &host);
        assert!(
            after_own_event > baseline,
            "a usage event for the popover's conversation must re-render it"
        );

        // Another conversation's usage events don't re-render this popover.
        report_usage(&mut app, other_conversation_id, 99_990);
        let after_other_event = popover_render_count(&mut app, &host);
        assert_eq!(after_other_event, after_own_event);

        // The event changed the headline's data source, not just a flag.
        let headline = app.read(|ctx| {
            crate::i18n::init(Some("en"));
            let history = BlocklistAIHistoryModel::as_ref(ctx);
            let conversation = history.conversation(&conversation_id).unwrap();
            conversation_total_text(conversation)
        });
        assert_eq!(headline, "2.5k tokens");
    });
}
