// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use instant::Duration;

use super::timeout_message;

#[test]
fn says_which_step_the_test_stood_at() {
    assert_eq!(
        timeout_message(
            "test_tour",
            Duration::from_secs(300),
            Some(("Close the tab", Duration::from_secs(250))),
        ),
        "Test test_tour reached its limit of 300s at the step 'Close the tab', 250s after it \
         started; terminating..."
    );
}

#[test]
fn says_when_no_step_had_started() {
    assert_eq!(
        timeout_message("test_tour", Duration::from_secs(300), None),
        "Test test_tour reached its limit of 300s before its first step; terminating..."
    );
}
