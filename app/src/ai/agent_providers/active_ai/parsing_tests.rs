use super::*;

#[test]
fn strip_fence_with_lang() {
    assert_eq!(strip_code_fence("```json\n{\"a\":1}\n```"), "{\"a\":1}");
}

#[test]
fn strip_fence_no_lang() {
    assert_eq!(strip_code_fence("```\n{\"a\":1}\n```"), "{\"a\":1}");
}

#[test]
fn parse_simple() {
    let raw = r#"{"kind":"simple","query":"check logs","should_plan_task":false}"#;
    let resp = parse_suggestion(raw).unwrap();
    match resp.suggestion.unwrap() {
        Suggestion::Simple(s) => {
            assert_eq!(s.query, "check logs");
            assert!(!s.should_plan_task);
        }
        _ => panic!("expected Simple"),
    }
}

#[test]
fn parse_coding_with_fence() {
    let raw =
        "```json\n{\"kind\":\"coding\",\"query\":\"fix bug\",\"files\":[\"a.rs\",\"b.rs\"]}\n```";
    let resp = parse_suggestion(raw).unwrap();
    match resp.suggestion.unwrap() {
        Suggestion::Coding(c) => {
            assert_eq!(c.query, "fix bug");
            assert_eq!(c.files.len(), 2);
        }
        _ => panic!("expected Coding"),
    }
}

#[test]
fn parse_invalid_json() {
    assert!(parse_suggestion("not json").is_none());
}

#[test]
fn parse_none_kind_returns_empty_suggestion() {
    // `kind:"none"` 表示模型选择沉默 — 必须返回 `Some(suggestion: None)`,
    // 不能返回 `None`(后者会被上层映射为 Error)。
    let resp = parse_suggestion(r#"{"kind":"none"}"#).unwrap();
    assert!(resp.suggestion.is_none());
}

#[test]
fn parse_none_kind_with_fence() {
    let resp = parse_suggestion("```json\n{\"kind\":\"none\"}\n```").unwrap();
    assert!(resp.suggestion.is_none());
}

#[test]
fn sanitize_basic() {
    assert_eq!(
        sanitize_predict("hello world").as_deref(),
        Some("hello world")
    );
}

#[test]
fn sanitize_strip_quotes() {
    assert_eq!(sanitize_predict("\"foo\"").as_deref(), Some("foo"));
}

#[test]
fn sanitize_multiline_takes_first() {
    assert_eq!(
        sanitize_predict("first line\nsecond").as_deref(),
        Some("first line")
    );
}

#[test]
fn sanitize_empty_returns_none() {
    assert!(sanitize_predict("").is_none());
    assert!(sanitize_predict("   ").is_none());
}

#[test]
fn relevant_files_filters_hallucinations() {
    let input = vec!["a.rs".to_owned(), "b.rs".to_owned()];
    let raw = r#"{"paths":["a.rs","fake.rs","b.rs"]}"#;
    let out = parse_relevant_files(raw, &input);
    assert_eq!(out, vec!["a.rs", "b.rs"]);
}

#[test]
fn relevant_files_invalid_returns_empty() {
    assert!(parse_relevant_files("garbage", &[]).is_empty());
}

#[test]
fn workflow_metadata_basic() {
    let raw = r#"{"title":"List by size","description":"List files in dir sorted by size","command":"ls -lhS {{dir}}","arguments":[{"name":"dir","description":"target directory","default_value":"."}]}"#;
    let dto = parse_workflow_metadata(raw).unwrap();
    assert_eq!(dto.title, "List by size");
    assert_eq!(dto.command, "ls -lhS {{dir}}");
    assert_eq!(dto.arguments.len(), 1);
    assert_eq!(dto.arguments[0].name, "dir");
    assert_eq!(dto.arguments[0].default_value, ".");
}

#[test]
fn workflow_metadata_with_fence_and_no_args() {
    let raw = "```json\n{\"title\":\"Show date\",\"description\":\"\",\"command\":\"date\",\"arguments\":[]}\n```";
    let dto = parse_workflow_metadata(raw).unwrap();
    assert_eq!(dto.command, "date");
    assert!(dto.arguments.is_empty());
}

#[test]
fn workflow_metadata_drops_unnamed_args() {
    let raw = r#"{"title":"x","description":"","command":"echo {{a}}","arguments":[{"name":"a","description":"","default_value":""},{"name":"","description":"","default_value":""}]}"#;
    let dto = parse_workflow_metadata(raw).unwrap();
    assert_eq!(dto.arguments.len(), 1);
    assert_eq!(dto.arguments[0].name, "a");
}

#[test]
fn workflow_metadata_empty_command_rejected() {
    let raw = r#"{"title":"","description":"","command":"","arguments":[]}"#;
    assert!(parse_workflow_metadata(raw).is_none());
}

#[test]
fn workflow_metadata_invalid_returns_none() {
    assert!(parse_workflow_metadata("not json").is_none());
}
