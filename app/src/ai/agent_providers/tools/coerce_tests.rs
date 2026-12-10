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
