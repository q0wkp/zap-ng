use super::*;
use crate::ai::agent::request_metadata::{
    InferenceUsageType, RequestLlmGenerationSpan, RequestModelCharge, RequestPlatformCharge,
};

fn record(inference_cents: f32, platform_cents: f32) -> RequestMetadataRecord {
    RequestMetadataRecord {
        message_id: "m".to_string(),
        request_id: "req".to_string(),
        request_started_at: None,
        first_token_at: None,
        request_ended_at: None,
        llm_generation_spans: Vec::new(),
        model_charges: (inference_cents > 0.0)
            .then(|| RequestModelCharge {
                category: "primary_agent".to_string(),
                usage_type: InferenceUsageType::DirectApi,
                model_id: "model".to_string(),
                input_tokens: 10,
                output_tokens: 5,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                input_cost_in_cents: inference_cents,
                output_cost_in_cents: 0.0,
                cache_read_cost_in_cents: 0.0,
                cache_write_cost_in_cents: 0.0,
                input_cost_in_credits: 0.0,
                output_cost_in_credits: 0.0,
                cache_read_cost_in_credits: 0.0,
                cache_write_cost_in_credits: 0.0,
                web_search_count: 0,
                web_search_cost_in_cents: 0.0,
                web_search_cost_in_credits: 0.0,
            })
            .into_iter()
            .collect(),
        platform_charges: (platform_cents > 0.0)
            .then(|| RequestPlatformCharge {
                category: "primary_agent".to_string(),
                cost_in_cents: platform_cents,
                cost_in_credits: 0.0,
                duration_seconds: 30.0,
            })
            .into_iter()
            .collect(),
        tool_calls: None,
        commands_executed: None,
        files_changed: None,
        lines_added: None,
        lines_removed: None,
        context_window_usage: None,
    }
}

#[test]
fn format_tokens_and_searches_pluralize() {
    crate::i18n::init(Some("en"));

    assert_eq!(format_tokens(1), "1 token");
    assert_eq!(format_tokens(42), "42 tokens");
    assert_eq!(format_web_searches(1), "1 search");
    assert_eq!(format_web_searches(3), "3 searches");
}

#[test]
fn view_starts_with_collapsed_model_rows() {
    let view = RequestMetadataTurnView::new_for_test(vec![record(120.0, 0.0)]);
    assert_eq!(view.model_rows.len(), 1);
    assert!(!view.model_rows[0].expanded);
    assert_eq!(view.records().len(), 1);
    assert_eq!(view.records()[0].request_id, "req");
}

#[test]
fn view_aggregates_a_multi_record_turn() {
    let mut first = record(120.0, 30.0);
    first.request_id = "req-1".to_string();
    let mut second = record(60.0, 0.0);
    second.request_id = "req-2".to_string();

    let view = RequestMetadataTurnView::new_for_test(vec![first, second]);
    // Charges merge per model: one row, summed tokens and cost.
    assert_eq!(view.model_rows.len(), 1);
    assert_eq!(view.summary.total_tokens(), 30);
    assert_eq!(view.records().len(), 2);
}

#[test]
fn view_orders_model_rows_by_descending_tokens() {
    let mut cheap = record(10.0, 0.0);
    cheap.model_charges[0].model_id = "cheap-model".to_string();
    let mut pricey = record(120.0, 0.0);
    pricey.model_charges[0].model_id = "pricey-model".to_string();
    pricey.model_charges[0].input_tokens = 100;

    let view = RequestMetadataTurnView::new_for_test(vec![cheap, pricey]);
    assert_eq!(view.model_rows.len(), 2);
    assert_eq!(view.summary.model_charges[0].model_id, "pricey-model");
    assert_eq!(view.summary.model_charges[1].model_id, "cheap-model");
}

#[test]
fn view_rolls_up_llm_generation_spans_across_records() {
    let mut first = record(120.0, 0.0);
    first.llm_generation_spans = vec![RequestLlmGenerationSpan {
        started_at: None,
        ended_at: None,
    }];
    let mut second = record(60.0, 0.0);
    second.request_id = "req-2".to_string();

    let view = RequestMetadataTurnView::new_for_test(vec![first, second]);
    // The record without span timestamps contributes no measurable time; the span list
    // still keeps both records' spans.
    assert_eq!(view.summary.llm_generation_spans.len(), 1);
}
