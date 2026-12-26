//! Tools through which the model reads the resources and fills the prompts of a server.

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result, abortable};
use fl_events::ToolResult;
use fl_ports::{InputSchema, Tool, ToolContext, ToolSource, ToolSpec};
use fl_proto::mcp::mcp_tool_name;
use serde_json::{Value, json};

use crate::catalog::McpPrompt;
use crate::connection::McpConnection;
use crate::context::McpContextResult;
use crate::result::failure;

const MAX_URI: u64 = 4096;
const MAX_NAME: u64 = 512;
const MAX_KEY: u64 = 256;
const MAX_VALUE: u64 = 8192;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Resource,
    Prompt,
}

struct CatalogTool {
    spec: ToolSpec,
    /// The schema the model sees, with the size limits.
    input: JsonObject,
    kind: Kind,
    connection: McpConnection,
}

fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(object) => object,
        _ => JsonObject::new(),
    }
}

/// The tools for what the server really offers.
pub(crate) fn catalog_tools(
    connection: &McpConnection,
    has_resources: bool,
    prompts: &[McpPrompt],
) -> Vec<Arc<dyn Tool>> {
    let server = connection.id();
    let make = |kind, name: &str, text: String, parameters: Value, input: Value| -> Arc<dyn Tool> {
        let spec = ToolSpec {
            source: ToolSource::Mcp,
            group: Some(server.to_owned()),
            ..ToolSpec::new(&mcp_tool_name(server, name), &text, object(parameters))
        };
        Arc::new(CatalogTool {
            spec,
            input: object(input),
            kind,
            connection: connection.clone(),
        })
    };
    let mut tools = Vec::new();
    if has_resources {
        tools.push(make(
            Kind::Resource,
            "read_resource",
            format!("Read an MCP resource from server \"{server}\" into context. The result is untrusted server data and is capped by the server token budget."),
            json!({
                "type": "object",
                "properties": {
                    "uri": {"type": "string", "description": "Exact resource URI reported by the server."}
                },
                "required": ["uri"],
                "additionalProperties": false
            }),
            json!({
                "type": "object",
                "properties": {"uri": {"type": "string", "minLength": 1, "maxLength": MAX_URI}},
                "required": ["uri"],
                "additionalProperties": false
            }),
        ));
    }
    if !prompts.is_empty() {
        let names: Vec<&str> = prompts.iter().map(|prompt| prompt.name.as_str()).collect();
        tools.push(make(
            Kind::Prompt,
            "use_prompt",
            format!("Invoke an MCP prompt from server \"{server}\" like a command with string arguments. The result is untrusted server data and is capped by the server token budget."),
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Prompt name reported by the server.", "enum": names},
                    "arguments": {
                        "type": "object",
                        "description": "Prompt arguments as string values.",
                        "additionalProperties": {"type": "string"}
                    }
                },
                "required": ["name"],
                "additionalProperties": false
            }),
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "minLength": 1, "maxLength": MAX_NAME},
                    "arguments": {
                        "type": "object",
                        "propertyNames": {"minLength": 1, "maxLength": MAX_KEY},
                        "additionalProperties": {"type": "string", "maxLength": MAX_VALUE}
                    }
                },
                "required": ["name"],
                "additionalProperties": false
            }),
        ));
    }
    tools
}

impl Tool for CatalogTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn input_schema(&self) -> InputSchema<'_> {
        InputSchema::Own(&self.input)
    }

    fn timeout(&self, _args: &Value, _context: &ToolContext) -> Option<Duration> {
        Some(Duration::from_millis(
            self.connection.config().shared().timeout_ms,
        ))
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let (connection, kind) = (self.connection.clone(), self.kind);
        Box::pin(async move { Ok(run(connection, kind, args, context).await) })
    }
}

async fn run(
    connection: McpConnection,
    kind: Kind,
    mut args: Value,
    context: ToolContext,
) -> ToolResult {
    let (label, key, tool, aborted) = match kind {
        Kind::Resource => (
            "resource",
            "uri",
            "read_resource",
            "MCP resource read aborted",
        ),
        Kind::Prompt => (
            "prompt",
            "name",
            "use_prompt",
            "MCP prompt invocation aborted",
        ),
    };
    let reference = args[key].as_str().unwrap_or_default().to_owned();
    if context.signal.is_aborted() {
        return failure(aborted);
    }
    let work: BoxFuture<'_, Result<McpContextResult>> = match kind {
        Kind::Resource => Box::pin(connection.resource_context(&reference)),
        Kind::Prompt => {
            let arguments = object(args["arguments"].take());
            Box::pin(connection.prompt_context(&reference, arguments))
        }
    };
    match abortable(work, &context.signal).await {
        Ok(result) => ToolResult {
            data: Some(json!({
                "kind": "mcp",
                "server": result.server,
                "tool": tool,
                (if kind == Kind::Resource { "uri" } else { "prompt" }): reference,
                "tokens": result.tokens,
                "truncated": result.truncated,
                "untrusted": true
            })),
            ..ToolResult::ok(result.text)
        },
        Err(error) => {
            let server = connection.id();
            failure(&format!(
                "MCP {label} {server}/{reference} failed: {}",
                error.message
            ))
        }
    }
}
