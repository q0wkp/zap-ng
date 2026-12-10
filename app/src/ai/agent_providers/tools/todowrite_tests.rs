// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn intercepted_result_payloads_include_auto_resume_sentinel() {
    let ok = success_result_to_json("todo list updated");
    assert_eq!(ok["_byop_intercepted"], true);
    assert_eq!(ok["status"], "ok");
    let ok_string = serde_json::to_string(&ok).unwrap();
    assert!(ok_string.contains(r#""_byop_intercepted":true"#));

    let err = invalid_arguments_result_to_json("bad args".to_owned(), "{}");
    assert_eq!(err["_byop_intercepted"], true);
    assert_eq!(err["error"], "invalid_arguments");
    assert_eq!(err["tool"], TOOL_NAME);
    let err_string = serde_json::to_string(&err).unwrap();
    assert!(err_string.contains(r#""_byop_intercepted":true"#));
}
