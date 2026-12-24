// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn exit_or_ctrl_d_last_ends_on_purpose() {
    let mut tail = InputTail::default();
    tail.push("ls\r");
    assert!(!tail.ended_on_purpose());
    tail.push("ex");
    tail.push("it\r");
    assert!(tail.ended_on_purpose());
    tail.push("x");
    assert!(!tail.ended_on_purpose());
    tail.push("\x04");
    assert!(tail.ended_on_purpose());
}

#[test]
fn only_the_last_characters_are_kept() {
    let mut tail = InputTail::default();
    tail.push(&"é".repeat(100));
    tail.push("exit\r");
    assert!(tail.ended_on_purpose());
    assert_eq!(tail.tail.chars().count(), 32);
}

#[test]
fn the_setting_decides_what_becomes_of_the_tab() {
    use SessionEndAction as Action;
    use SessionEndBehavior as Behavior;
    assert_eq!(
        on_session_end(Behavior::Close, false, true),
        Action::CloseTab
    );
    assert_eq!(
        on_session_end(Behavior::Reconnect, true, false),
        Action::Reconnect
    );
    assert_eq!(
        on_session_end(Behavior::Keep, false, true),
        Action::OfferReconnect
    );
    assert_eq!(on_session_end(Behavior::Auto, true, true), Action::CloseTab);
    assert_eq!(
        on_session_end(Behavior::Auto, false, true),
        Action::Reconnect
    );
    // The remote shell ended by itself, not the connection: nothing is tried by itself.
    assert_eq!(
        on_session_end(Behavior::Auto, false, false),
        Action::OfferReconnect
    );
}

#[test]
fn a_connection_that_never_opened_keeps_its_tab_and_offers_to_connect_again() {
    use SessionEndBehavior::*;
    for behavior in [Auto, Keep, Reconnect, Close] {
        assert_eq!(
            on_ssh_exit(false, behavior, true, true),
            SessionEndAction::OfferReconnect
        );
    }
    assert_eq!(
        on_ssh_exit(true, Close, false, true),
        SessionEndAction::CloseTab
    );
    assert_eq!(
        on_ssh_exit(true, Reconnect, false, false),
        SessionEndAction::Reconnect
    );
}

#[test]
fn only_ssh_s_own_error_status_says_the_connection_was_lost() {
    assert!(connection_was_lost(Some(255)));
    assert!(connection_was_lost(None));
    assert!(!connection_was_lost(Some(0)));
    assert!(!connection_was_lost(Some(130)));
}

#[test]
fn an_interrupt_typed_last_is_seen() {
    let mut tail = InputTail::default();
    tail.push("\x03");
    assert!(tail.ended_with_interrupt());
    tail.push("a");
    assert!(!tail.ended_with_interrupt());
}
