//! `mcp.rs` 单元测试。
//!
//! 覆盖 P0-3 prompt cache 优化:`build_mcp_tool_defs` 必须**字典序稳定**,
//! 跨请求同一 `MCPContext` 调多次产出 byte-equal 的 tools 列表,否则
//! Anthropic 会判定 tools 字段改动 → 全部缓存层失效。
//!
//! 注:`rmcp::model::Tool` 与 `rmcp::model::Resource`
//! 来自上游 vendor crate,这里只用其公开构造路径(`Tool::new` / `Resource::new`)。

use std::sync::Arc;

use rmcp::model::{Resource, Tool};
use serde_json::json;
use warp_multi_agent_api as api;
use warp_multi_agent_api::message::tool_call_result::Result as ToolResult;

use super::{build_mcp_tool_defs, function_name, serialize_result, serialize_result_without_text};
use crate::ai::agent::{MCPContext, MCPServer};

/// 构造一个 `rmcp::model::Tool`,带最小输入 schema。
fn mk_tool(name: &'static str, desc: &'static str) -> Tool {
    let schema: serde_json::Map<String, serde_json::Value> = json!({
        "type": "object",
        "properties": {
            "x": { "type": "string" }
        }
    })
    .as_object()
    .unwrap()
    .clone();
    // `Tool::new` 接受 Arc<JsonObject>,这里直接传 Map(实现了 Into<Arc<JsonObject>>)。
    Tool::new(name, desc, Arc::new(schema))
}

/// 构造 MCPServer。tools 顺序与 resources 顺序按入参原样保留(模拟上游
/// 在 HashMap iterate 顺序下可能传入的乱序输入)。
fn mk_server(
    id: &str,
    name: &str,
    tools: Vec<Tool>,
    resources: Vec<rmcp::model::Resource>,
) -> MCPServer {
    MCPServer {
        id: id.to_owned(),
        name: name.to_owned(),
        description: String::new(),
        resources,
        tools,
    }
}

fn mk_resource(uri: &str, name: &str) -> rmcp::model::Resource {
    Resource::new(uri, name)
}

/// 同一 ctx,build 两次,产出 (name, description, schema) 三元组必须 byte-equal。
/// 这是 prompt cache 命中的最低门槛 —— 只要不稳定,Anthropic 缓存全部失效。
#[test]
fn build_mcp_tool_defs_is_stable_across_calls() {
    let ctx = MCPContext {
        #[allow(deprecated)]
        resources: vec![],
        #[allow(deprecated)]
        tools: vec![],
        servers: vec![
            mk_server(
                "id-b",
                "server-b",
                vec![mk_tool("zeta", "z"), mk_tool("alpha", "a")],
                vec![],
            ),
            mk_server(
                "id-a",
                "server-a",
                vec![mk_tool("beta", "b"), mk_tool("gamma", "g")],
                vec![],
            ),
        ],
    };
    let r1 = build_mcp_tool_defs(&ctx);
    let r2 = build_mcp_tool_defs(&ctx);
    assert_eq!(r1, r2, "build_mcp_tool_defs 必须确定性产出");
}

/// 输入服务器 / 工具乱序时,输出按 function_name 字典序排序。
/// 这是 P0-3 的核心断言:跨请求若上游 ctx.servers 顺序不同(HashMap iterate
/// 等导致),输出仍 byte-equal。
#[test]
fn build_mcp_tool_defs_outputs_lexicographic_order() {
    let ctx = MCPContext {
        #[allow(deprecated)]
        resources: vec![],
        #[allow(deprecated)]
        tools: vec![],
        servers: vec![
            mk_server(
                "id-b",
                "server-b",
                // 乱序: zeta 在 alpha 前
                vec![mk_tool("zeta", "z"), mk_tool("alpha", "a")],
                vec![],
            ),
            mk_server(
                "id-a",
                "server-a",
                vec![mk_tool("beta", "b"), mk_tool("gamma", "g")],
                vec![],
            ),
        ],
    };
    let out = build_mcp_tool_defs(&ctx);
    let names: Vec<&str> = out.iter().map(|(n, _, _)| n.as_str()).collect();
    // 按 function_name 排序后:server-a/beta < server-a/gamma < server-b/alpha < server-b/zeta
    let expected = [
        function_name(&mk_server("id-a", "server-a", vec![], vec![]), "beta"),
        function_name(&mk_server("id-a", "server-a", vec![], vec![]), "gamma"),
        function_name(&mk_server("id-b", "server-b", vec![], vec![]), "alpha"),
        function_name(&mk_server("id-b", "server-b", vec![], vec![]), "zeta"),
    ];
    assert_eq!(
        names,
        expected.iter().map(|s| s.as_str()).collect::<Vec<_>>()
    );
}

/// 跨请求入参 servers 顺序不同(模拟 HashMap 重排)产出依然 byte-equal。
#[test]
fn build_mcp_tool_defs_invariant_under_servers_permutation() {
    let server_a = mk_server(
        "id-a",
        "server-a",
        vec![mk_tool("beta", "b"), mk_tool("gamma", "g")],
        vec![],
    );
    let server_b = mk_server(
        "id-b",
        "server-b",
        vec![mk_tool("zeta", "z"), mk_tool("alpha", "a")],
        vec![],
    );
    let ctx1 = MCPContext {
        #[allow(deprecated)]
        resources: vec![],
        #[allow(deprecated)]
        tools: vec![],
        servers: vec![server_a.clone(), server_b.clone()],
    };
    let ctx2 = MCPContext {
        #[allow(deprecated)]
        resources: vec![],
        #[allow(deprecated)]
        tools: vec![],
        servers: vec![server_b, server_a],
    };
    assert_eq!(build_mcp_tool_defs(&ctx1), build_mcp_tool_defs(&ctx2));
}

/// 当任意 server 暴露 resources 时,read_resource 描述里 available_uris
/// 也必须按字典序稳定,且 read_resource 永远在数组最末。
#[test]
fn read_resource_description_is_stable_and_sorted() {
    let ctx1 = MCPContext {
        #[allow(deprecated)]
        resources: vec![],
        #[allow(deprecated)]
        tools: vec![],
        servers: vec![mk_server(
            "id-a",
            "srv",
            vec![mk_tool("t", "")],
            vec![
                mk_resource("file:///z.txt", "Z"),
                mk_resource("file:///a.txt", "A"),
            ],
        )],
    };
    // 同 ctx 但 resources 顺序换一下
    let ctx2 = MCPContext {
        #[allow(deprecated)]
        resources: vec![],
        #[allow(deprecated)]
        tools: vec![],
        servers: vec![mk_server(
            "id-a",
            "srv",
            vec![mk_tool("t", "")],
            vec![
                mk_resource("file:///a.txt", "A"),
                mk_resource("file:///z.txt", "Z"),
            ],
        )],
    };
    let r1 = build_mcp_tool_defs(&ctx1);
    let r2 = build_mcp_tool_defs(&ctx2);
    assert_eq!(r1, r2, "read_resource 描述必须 byte-equal");

    let last = r1.last().expect("应至少含 read_resource");
    assert_eq!(last.0, "mcp_read_resource");
    // 排序后 a.txt 在 z.txt 前
    let pos_a = last.1.find("a.txt").expect("应含 a.txt");
    let pos_z = last.1.find("z.txt").expect("应含 z.txt");
    assert!(pos_a < pos_z, "available_uris 必须按字典序排");
}

fn text_resource() -> api::McpResourceContent {
    api::McpResourceContent {
        uri: "test://log".to_owned(),
        content_type: Some(api::mcp_resource_content::ContentType::Text(
            api::mcp_resource_content::Text {
                content: "Complete".to_owned(),
                mime_type: "text/plain".to_owned(),
            },
        )),
    }
}

fn tool_success(blocks: Vec<api::call_mcp_tool_result::success::result::Result>) -> ToolResult {
    use api::call_mcp_tool_result::{Result, Success, success};

    ToolResult::CallMcpTool(api::CallMcpToolResult {
        result: Some(Result::Success(Success {
            results: blocks
                .into_iter()
                .map(|block| success::Result {
                    result: Some(block),
                })
                .collect(),
        })),
    })
}

fn resource_success(contents: Vec<api::McpResourceContent>) -> ToolResult {
    ToolResult::ReadMcpResource(api::ReadMcpResourceResult {
        result: Some(api::read_mcp_resource_result::Result::Success(
            api::read_mcp_resource_result::Success { contents },
        )),
    })
}

#[test]
fn a_tool_result_reaches_the_model_as_json() {
    use api::call_mcp_tool_result::success::result::{Image, Result, Text};

    let result = tool_success(vec![
        Result::Text(Text {
            text: "line 1\nline \"2\"".to_owned(),
        }),
        Result::Image(Image {
            data: b"aW1hZ2U=".to_vec(),
            mime_type: "image/png".to_owned(),
        }),
        Result::Resource(text_resource()),
    ]);

    assert_eq!(
        serialize_result(&result),
        Some(json!({
            "status": "ok",
            "content": [
                { "type": "text", "text": "line 1\nline \"2\"" },
                { "type": "image", "mimeType": "image/png", "data": "aW1hZ2U=" },
                { "type": "resource", "resource": {
                    "uri": "test://log", "mimeType": "text/plain", "text": "Complete"
                } },
            ],
        }))
    );
}

#[test]
fn a_read_resource_reaches_the_model_as_json() {
    let result = resource_success(vec![
        text_resource(),
        api::McpResourceContent {
            uri: "test://logo".to_owned(),
            content_type: Some(api::mcp_resource_content::ContentType::Binary(
                api::mcp_resource_content::Binary {
                    data: b"bG9nbw==".to_vec(),
                    mime_type: "image/png".to_owned(),
                },
            )),
        },
    ]);

    assert_eq!(
        serialize_result(&result),
        Some(json!({
            "status": "ok",
            "contents": [
                { "uri": "test://log", "mimeType": "text/plain", "text": "Complete" },
                { "uri": "test://logo", "mimeType": "image/png", "blob": "bG9nbw==" },
            ],
        }))
    );
}

/// The exact text a conversation from before results went out as JSON has already sent.
#[test]
fn a_result_stored_without_its_text_is_replayed_as_it_was_first_sent() {
    use api::call_mcp_tool_result::success::result::{Result, Text};

    let tool = tool_success(vec![Result::Text(Text {
        text: "Found two runs.".to_owned(),
    })]);
    assert_eq!(
        serialize_result_without_text(&tool),
        Some(json!({
            "status": "ok",
            "content": "Success { results: [Result { result: Some(Text(Text { text: \"Found two \
                        runs.\" })) }] }",
        }))
    );
    assert_eq!(
        serialize_result_without_text(&resource_success(vec![text_resource()])),
        Some(json!({
            "status": "ok",
            "contents": "[McpResourceContent { uri: \"test://log\", content_type: \
                         Some(Text(Text { content: \"Complete\", mime_type: \"text/plain\" })) }]",
        }))
    );
}
