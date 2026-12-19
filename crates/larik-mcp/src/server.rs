use std::sync::Arc;

use serde_json::{Value, json};
use studio_mcp::{
    BoxFuture, ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND, McpHandler, McpServerInfo, jsonrpc_error,
    jsonrpc_result, negotiate_protocol_version, tool_error, tool_success_text,
};
use tokio::io::{AsyncBufRead, AsyncWrite};

use crate::context::StudioContext;
use crate::tools;

const SERVER_INSTRUCTIONS: &str = "Use list_connections first to find exposed database workspaces. Never invent table or column names; call list_databases and get_schema before writing SQL. Pass a one-sentence description on run_query (required on write workspaces).";

struct LarikMcpHandler(Arc<StudioContext>);

impl McpHandler for LarikMcpHandler {
    fn server_info(&self) -> McpServerInfo {
        McpServerInfo {
            name: "larik-mcp".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            instructions: SERVER_INSTRUCTIONS.to_string(),
            supports_resources: false,
        }
    }

    fn list_tools(&self) -> Value {
        json!({ "tools": tools::tool_definitions() })
    }

    fn call_tool(&self, name: String, arguments: Value) -> BoxFuture<'_, Result<Value, Value>> {
        let ctx = Arc::clone(&self.0);
        Box::pin(async move {
            let reply = match tools::call_tool(&ctx, &name, &arguments).await {
                Ok(text) => tool_success_text(text),
                Err(err) => tool_error(err.to_string()),
            };
            Ok(reply)
        })
    }
}

pub async fn run_transport<R, W>(
    ctx: Arc<StudioContext>,
    reader: R,
    writer: W,
) -> anyhow::Result<()>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    studio_mcp::run_transport(Arc::new(LarikMcpHandler(ctx)), reader, writer)
        .await
        .map_err(anyhow::Error::from)
}

pub async fn run_stdio(ctx: Arc<StudioContext>) -> anyhow::Result<()> {
    studio_mcp::run_stdio(Arc::new(LarikMcpHandler(ctx)))
        .await
        .map_err(anyhow::Error::from)
}

pub async fn handle_request(ctx: &StudioContext, id: Value, method: &str, params: &Value) -> Value {
    match method {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(Value::as_str);
            jsonrpc_result(
                id,
                json!({
                    "protocolVersion": negotiate_protocol_version(requested),
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": {
                        "name": "larik-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": SERVER_INSTRUCTIONS
                }),
            )
        }
        "ping" => jsonrpc_result(id, json!({})),
        "tools/list" => jsonrpc_result(id, json!({ "tools": tools::tool_definitions() })),
        "tools/call" => {
            let Some(tool_name) = params.get("name").and_then(Value::as_str) else {
                return jsonrpc_error(
                    id,
                    ERR_INVALID_PARAMS,
                    "Missing tool 'name' in tools/call params.",
                );
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let reply = match tools::call_tool(ctx, tool_name, &args).await {
                Ok(text) => tool_success_text(text),
                Err(err) => tool_error(err.to_string()),
            };
            jsonrpc_result(id, reply)
        }
        "resources/list" => jsonrpc_result(id, json!({ "resources": [] })),
        "prompts/list" => jsonrpc_result(id, json!({ "prompts": [] })),
        other => jsonrpc_error(
            id,
            ERR_METHOD_NOT_FOUND,
            format!("Method not found: {other}"),
        ),
    }
}
