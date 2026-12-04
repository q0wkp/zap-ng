// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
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
        on_session_end(Behavior::Close, false, false),
        Action::CloseTab
    );
    assert_eq!(
        on_session_end(Behavior::Reconnect, false, true),
        Action::Reconnect
    );
    assert_eq!(
        on_session_end(Behavior::Keep, false, true),
        Action::OfferReconnect
    );
    assert_eq!(
        on_session_end(Behavior::Auto, false, true),
        Action::CloseTab
    );
    assert_eq!(
        on_session_end(Behavior::Auto, false, false),
        Action::OfferReconnect
    );
}

#[test]
fn a_session_disconnected_by_hand_never_closes_or_reconnects_by_itself() {
    use SessionEndBehavior::*;
    for behavior in [Auto, Keep, Reconnect, Close] {
        assert_eq!(
            on_session_end(behavior, true, true),
            SessionEndAction::OfferReconnect
        );
    }
}

#[test]
fn a_connection_that_never_opened_keeps_its_tab_and_offers_to_connect_again() {
    use SessionEndBehavior::*;
    for behavior in [Auto, Keep, Reconnect, Close] {
        assert_eq!(
            on_ssh_exit(false, behavior, false, true),
            SessionEndAction::OfferReconnect
        );
    }
    assert_eq!(
        on_ssh_exit(true, Close, false, false),
        SessionEndAction::CloseTab
    );
    assert_eq!(
        on_ssh_exit(true, Reconnect, false, false),
        SessionEndAction::Reconnect
    );
}
