// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use zap_ng_ui::elements::SelectionBound;
use zap_ng_ui::text::SelectionType;

use super::*;
use crate::ai::agent::{AIAgentOutputMessage, AgentOutputText, MessageId};

fn cli_subagent_test_text_output(
    message_id: &str,
    sections: Vec<AIAgentTextSection>,
) -> AIAgentOutput {
    AIAgentOutput {
        messages: vec![AIAgentOutputMessage::text(
            MessageId::new(message_id.to_string()),
            AIAgentText { sections },
        )],
        ..Default::default()
    }
}

fn cli_subagent_test_reasoning_message(message_id: &str) -> AIAgentOutputMessage {
    AIAgentOutputMessage::reasoning(
        MessageId::new(message_id.to_string()),
        AIAgentText {
            sections: vec![AIAgentTextSection::PlainText {
                text: AgentOutputText::from("hidden reasoning".to_string()),
            }],
        },
        None,
    )
}

fn cli_subagent_test_plain_text_section(text: &str) -> AIAgentTextSection {
    AIAgentTextSection::PlainText {
        text: AgentOutputText::from(text.to_string()),
    }
}

#[test]
fn restored_cli_subagent_view_renders_for_matching_metadata() {
    let conversation_id = AIConversationId::new();
    let task_id = TaskId::new("task-1".to_string());
    let metadata = AgentInteractionMetadata::new(
        None,
        conversation_id,
        Some(task_id.clone()),
        None,
        false,
        false,
    );

    assert!(cli_subagent_should_render_for_metadata(
        CLISubagentViewMode::RestoredReadOnly,
        Some(&metadata),
        conversation_id,
        &task_id,
        false,
        false,
    ));
}

#[test]
fn restored_cli_subagent_view_requires_matching_metadata() {
    let conversation_id = AIConversationId::new();
    let other_conversation_id = AIConversationId::new();
    let task_id = TaskId::new("task-1".to_string());
    let other_task_id = TaskId::new("task-2".to_string());
    let metadata = AgentInteractionMetadata::new(
        None,
        conversation_id,
        Some(task_id.clone()),
        None,
        false,
        false,
    );

    assert!(!cli_subagent_should_render_for_metadata(
        CLISubagentViewMode::RestoredReadOnly,
        None,
        conversation_id,
        &task_id,
        true,
        false,
    ));
    assert!(!cli_subagent_should_render_for_metadata(
        CLISubagentViewMode::RestoredReadOnly,
        Some(&metadata),
        other_conversation_id,
        &task_id,
        true,
        false,
    ));
    assert!(!cli_subagent_should_render_for_metadata(
        CLISubagentViewMode::RestoredReadOnly,
        Some(&metadata),
        conversation_id,
        &other_task_id,
        true,
        false,
    ));
}

#[test]
fn cli_subagent_resize_width_bounds_allow_nearly_full_window() {
    assert_eq!(cli_subagent_width_bounds(1000.0), (360.0, 984.0));
}

#[test]
fn cli_subagent_resize_width_bounds_do_not_drop_below_panel_minimum() {
    assert_eq!(cli_subagent_width_bounds(320.0), (360.0, 360.0));
}

#[test]
fn cli_subagent_resize_height_bounds_allow_nearly_full_window() {
    assert_eq!(cli_subagent_height_bounds(700.0), (40.0, 684.0));
}

#[test]
fn cli_subagent_resize_height_bounds_do_not_drop_below_panel_minimum() {
    assert_eq!(cli_subagent_height_bounds(50.0), (40.0, 40.0));
}

#[test]
fn cli_subagent_selection_handles_clear_other_items_only() {
    let handles = SelectionHandleList::default();
    let first_handle = selection_handle_for_index(&handles, 0);
    let second_handle = selection_handle_for_index(&handles, 1);

    first_handle.start_selection_outside(SelectionBound::TopLeft, SelectionType::Simple);
    second_handle.start_selection_outside(SelectionBound::TopLeft, SelectionType::Simple);

    clear_selection_handles_except(&handles, 1);

    assert!(!first_handle.is_selecting());
    assert!(second_handle.is_selecting());
}

#[test]
fn cli_subagent_active_selection_clears_peer_groups() {
    let query_handles = SelectionHandleList::default();
    let output_handles = SelectionHandleList::default();
    let action_handles = SelectionHandleList::default();
    let query_handle = selection_handle_for_index(&query_handles, 0);
    let output_handle = selection_handle_for_index(&output_handles, 0);
    let action_handle = selection_handle_for_index(&action_handles, 0);

    query_handle.start_selection_outside(SelectionBound::TopLeft, SelectionType::Simple);
    output_handle.start_selection_outside(SelectionBound::TopLeft, SelectionType::Simple);
    action_handle.start_selection_outside(SelectionBound::TopLeft, SelectionType::Simple);

    clear_selection_handles_for_active_area(
        &query_handles,
        &output_handles,
        &action_handles,
        SelectionHandleGroup::Output,
        0,
    );

    assert!(!query_handle.is_selecting());
    assert!(output_handle.is_selecting());
    assert!(!action_handle.is_selecting());
}

#[test]
fn cli_subagent_history_exchange_ids_append_new_rounds_in_order() {
    let first_exchange_id = crate::ai::agent::AIAgentExchangeId::new();
    let second_exchange_id = crate::ai::agent::AIAgentExchangeId::new();
    let mut exchange_ids = Vec::new();

    assert!(cli_subagent_append_history_exchange_id(
        &mut exchange_ids,
        first_exchange_id
    ));
    assert!(cli_subagent_append_history_exchange_id(
        &mut exchange_ids,
        second_exchange_id
    ));

    assert_eq!(exchange_ids, vec![first_exchange_id, second_exchange_id]);
}

#[test]
fn cli_subagent_history_exchange_ids_ignore_duplicate_exchange() {
    let exchange_id = crate::ai::agent::AIAgentExchangeId::new();
    let mut exchange_ids = Vec::new();

    assert!(cli_subagent_append_history_exchange_id(
        &mut exchange_ids,
        exchange_id
    ));
    assert!(!cli_subagent_append_history_exchange_id(
        &mut exchange_ids,
        exchange_id
    ));

    assert_eq!(exchange_ids, vec![exchange_id]);
}

#[test]
fn cli_subagent_output_redaction_section_count_matches_rendered_text_messages() {
    let mut output = cli_subagent_test_text_output(
        "message-1",
        vec![
            cli_subagent_test_plain_text_section("first"),
            cli_subagent_test_plain_text_section("second"),
        ],
    );
    output
        .messages
        .push(cli_subagent_test_reasoning_message("reasoning-message"));

    assert_eq!(cli_subagent_rendered_output_text_section_count(&output), 2);
}

#[test]
fn cli_subagent_output_redaction_section_indices_accumulate_across_history() {
    let history_output = cli_subagent_test_text_output(
        "history-message",
        vec![
            cli_subagent_test_plain_text_section("history 1"),
            cli_subagent_test_plain_text_section("history 2"),
        ],
    );
    let latest_output = cli_subagent_test_text_output(
        "latest-message",
        vec![cli_subagent_test_plain_text_section("latest")],
    );
    let history_start_index = 0;
    let latest_start_index =
        history_start_index + cli_subagent_rendered_output_text_section_count(&history_output);
    let final_section_index =
        latest_start_index + cli_subagent_rendered_output_text_section_count(&latest_output);

    assert_eq!(latest_start_index, 2);
    assert_eq!(final_section_index, 3);
}

#[test]
fn cli_subagent_conversation_scroll_unpins_after_manual_scroll() {
    let mut is_pinned = true;

    cli_subagent_mark_conversation_scroll_manually_moved(&mut is_pinned);

    assert!(!is_pinned);
}

#[test]
fn cli_subagent_conversation_scroll_pins_after_new_exchange() {
    let mut is_pinned = false;

    cli_subagent_mark_conversation_scroll_should_follow_latest(&mut is_pinned);

    assert!(is_pinned);
}

#[test]
fn cli_subagent_response_visibility_restores_saved_scroll_offset() {
    let mut saved_scroll_offset = None;

    let restored_scroll_offset =
        cli_subagent_response_visibility_scroll_offset(120.0, true, &mut saved_scroll_offset);

    assert_eq!(saved_scroll_offset, Some(120.0));
    assert_eq!(restored_scroll_offset, None);

    let restored_scroll_offset =
        cli_subagent_response_visibility_scroll_offset(0.0, false, &mut saved_scroll_offset);

    assert_eq!(saved_scroll_offset, None);
    assert_eq!(restored_scroll_offset, Some(120.0));
}

#[test]
fn cli_subagent_conversation_scroll_wheel_stops_parent_propagation() {
    assert!(matches!(
        cli_subagent_conversation_scroll_wheel_dispatch_result(),
        DispatchEventResult::StopPropagation
    ));
}

#[test]
fn cli_subagent_user_input_hidden_when_responses_are_hidden() {
    assert!(!cli_subagent_should_render_user_input(true, false));
}

#[test]
fn cli_subagent_user_input_visible_when_responses_are_shown() {
    assert!(cli_subagent_should_render_user_input(false, false));
}

#[test]
fn cli_subagent_user_input_hidden_after_manual_dismiss() {
    assert!(!cli_subagent_should_render_user_input(false, true));
}

#[test]
fn cli_subagent_conversation_scroll_keeps_pinned_when_confirming_bottom() {
    let mut is_pinned = true;

    cli_subagent_update_conversation_scroll_pin_after_wheel(&mut is_pinned, -1.);

    assert!(is_pinned);
}

#[test]
fn cli_subagent_conversation_scroll_unpins_when_scrolling_up_from_bottom() {
    let mut is_pinned = true;

    cli_subagent_update_conversation_scroll_pin_after_wheel(&mut is_pinned, 1.);

    assert!(!is_pinned);
}
