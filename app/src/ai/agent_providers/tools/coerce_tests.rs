use serde_json::json;

use super::*;

fn shell_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "command": {"type": "string"},
            "is_read_only": {"type": "boolean"},
            "uses_pager": {"type": "boolean"},
            "is_risky": {"type": "boolean"},
            "wait_until_complete": {"type": "boolean"}
        },
        "required": ["command"]
    })
}

#[test]
fn boolean_strings_coerced() {
    let args = r#"{"command":"echo b","is_read_only":"true","is_risky":"False","uses_pager":"0"}"#;
    let out = coerce_args_against_schema(args, &shell_schema()).expect("coerced");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["is_read_only"], json!(true));
    assert_eq!(v["is_risky"], json!(false));
    assert_eq!(v["uses_pager"], json!(false));
}

#[test]
fn no_change_returns_none() {
    let args = r#"{"command":"echo b","is_read_only":true}"#;
    assert!(coerce_args_against_schema(args, &shell_schema()).is_none());
}

#[test]
fn malformed_json_returns_none() {
    let args = r#"{not json"#;
    assert!(coerce_args_against_schema(args, &shell_schema()).is_none());
}

fn grep_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "queries": {"type": "array", "items": {"type": "string"}},
            "path": {"type": "string"}
        }
    })
}

#[test]
fn array_string_coerced_to_array() {
    let args = r#"{"queries":"[\"mod menu\",\"foo\"]","path":"app/src/lib.rs"}"#;
    let out = coerce_args_against_schema(args, &grep_schema()).expect("coerced");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["queries"], json!(["mod menu", "foo"]));
}

#[test]
fn integer_string_coerced() {
    let schema = json!({
        "type": "object",
        "properties": {"count": {"type": "integer"}}
    });
    let args = r#"{"count":"42"}"#;
    let out = coerce_args_against_schema(args, &schema).expect("coerced");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["count"], json!(42));
}

#[test]
fn nested_array_items_coerced() {
    let schema = json!({
        "type": "object",
        "properties": {
            "items": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {"flag": {"type": "boolean"}}
                }
            }
        }
    });
    let args = r#"{"items":[{"flag":"true"},{"flag":"false"}]}"#;
    let out = coerce_args_against_schema(args, &schema).expect("coerced");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["items"][0]["flag"], json!(true));
    assert_eq!(v["items"][1]["flag"], json!(false));
}

#[test]
fn number_to_string_field() {
    let schema = json!({
        "type": "object",
        "properties": {"path": {"type": "string"}}
    });
    let args = r#"{"path":42}"#;
    let out = coerce_args_against_schema(args, &schema).expect("coerced");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["path"], json!("42"));
}

#[test]
fn stringified_object_coerced() {
    let schema = json!({
        "type": "object",
        "properties": {
            "config": {
                "type": "object",
                "properties": {"enabled": {"type": "boolean"}}
            }
        }
    });
    let args = r#"{"config":"{\"enabled\":\"true\"}"}"#;
    let out = coerce_args_against_schema(args, &schema).expect("coerced");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["config"]["enabled"], json!(true));
}

#[test]
fn web_tool_numeric_strings_parse() {
    let args: super::super::web_runtime::SearchToolArgs = parse_with_coercion(
        r#"{"query":"rust","numResults":"5","contextMaxCharacters":"3000"}"#,
        &(super::super::websearch::WEBSEARCH.parameters)(),
    )
    .unwrap();
    assert_eq!(args.num_results, Some(5));
    assert_eq!(args.context_max_characters, Some(3000));

    let args: super::super::web_runtime::FetchArgs = parse_with_coercion(
        r#"{"url":"https://example.com","timeout":"30"}"#,
        &(super::super::webfetch::WEBFETCH.parameters)(),
    )
    .unwrap();
    assert_eq!(args.timeout, Some(30));
}

#[test]
fn web_tool_bad_numbers_still_fail() {
    let schema = (super::super::websearch::WEBSEARCH.parameters)();
    for args in [
        r#"{"query":"rust","numResults":"five"}"#,
        r#"{"query":"rust","numResults":"-1"}"#,
        r#"{"numResults":"5"}"#,
    ] {
        assert!(
            parse_with_coercion::<super::super::web_runtime::SearchToolArgs>(args, &schema)
                .is_err(),
            "{args}"
        );
    }
    let args: super::super::web_runtime::SearchToolArgs =
        parse_with_coercion(r#"{"query":"rust","numResults":null}"#, &schema).unwrap();
    assert_eq!(args.num_results, None);
}
