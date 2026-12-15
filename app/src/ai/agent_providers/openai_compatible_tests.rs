// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn a_status_error_keeps_a_short_body_and_cuts_a_long_one() {
    let OpenAiCompatibleError::Status { body, .. } =
        OpenAiCompatibleError::status(400, "context length exceeded")
    else {
        panic!("expected a status error");
    };
    assert_eq!(body, "context length exceeded");

    let page = "<html>界".repeat(2000);
    let OpenAiCompatibleError::Status { body, .. } = OpenAiCompatibleError::status(502, page)
    else {
        panic!("expected a status error");
    };
    assert_eq!(body.chars().count(), MAX_STATUS_BODY_CHARS + 1);
    assert!(body.ends_with('…'));
}
