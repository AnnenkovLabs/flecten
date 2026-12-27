//! A tool of a server as the model calls it.

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::{JsonObject, stringify};
use fl_base::{BoxFuture, Error, Result, utf16};
use fl_events::ToolResult;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{InputSchema, Tool, ToolContext, ToolSource, ToolSpec};
use serde_json::{Value, json};

use crate::app_meta::mcp_app_meta;
use crate::caller::CallOptions;
use crate::client::OnProgress;
use crate::connection::McpConnection;
use crate::definition::McpToolDefinition;
use crate::elicitation::ELICITATION_WAIT;
use crate::media::mcp_media;
use crate::result::{ResultInfo, failure, mcp_result};
use crate::schema;

const MAX_DESCRIPTION: usize = 2000;
/// Schemas load one by one on demand, so only a broken one is this large.
const MAX_SCHEMA: usize = 100_000;
const MAX_TOTAL: Duration = Duration::from_secs(600);

/// The arguments when they fit the schema of the tool, else what is wrong with them.
pub(crate) fn checked_input(tool: &McpToolDefinition, args: Value) -> Result<JsonObject> {
    let name = &tool.name;
    if !args.is_object() {
        return Err(Error::invalid(format!(
            "MCP tool {name} arguments must be a JSON object"
        )));
    }
    let schema = schema::compile(&Value::Object(tool.input_schema.clone())).map_err(|error| {
        let text = error.message;
        Error::invalid(format!(
            "MCP tool {name} inputSchema could not validate arguments: {text}"
        ))
    })?;
    match (schema::mismatch(&schema, &args), args) {
        (None, Value::Object(args)) => Ok(args),
        (wrong, _) => Err(Error::invalid(wrong.unwrap_or_default())),
    }
}

fn parameters(tool: &McpToolDefinition) -> Option<JsonObject> {
    let mut schema = tool.input_schema.clone();
    // Arguments are always an object, so `{}` or a lone `$ref` may leave the type out.
    let shaped = ["type", "anyOf", "oneOf", "allOf"];
    if !shaped.iter().any(|key| schema.contains_key(*key)) {
        schema.insert("type".to_owned(), "object".into());
    }
    if schema.get("type")? != "object" {
        return None;
    }
    if utf16::len(&stringify(&Value::Object(schema.clone()))) > MAX_SCHEMA {
        return None;
    }
    schema.shift_remove("$schema");
    schema.shift_remove("$id");
    Some(schema)
}

fn description(server: &str, tool: &McpToolDefinition) -> String {
    let text = tool.model_description(server);
    if utf16::len(&text) <= MAX_DESCRIPTION {
        return text;
    }
    format!("{}...", utf16::head(&text, MAX_DESCRIPTION - 3))
}

struct McpTool {
    spec: ToolSpec,
    call: Arc<Call>,
}

struct Call {
    connection: McpConnection,
    tool: Arc<McpToolDefinition>,
    read_only: bool,
    /// Longest time without progress.
    idle: Duration,
    /// Progress lets a call run past one idle window, up to this.
    total: Duration,
    server_name: Option<String>,
}

/// The tool under the name `name`, or nothing when its input schema cannot be used.
pub(crate) fn mcp_tool(
    connection: &McpConnection,
    tool: &Arc<McpToolDefinition>,
    name: &str,
) -> Option<Arc<dyn Tool>> {
    let config = connection.config();
    let shared = config.shared();
    let server = connection.id();
    let idle = Duration::from_millis(shared.timeout_ms);
    let spec = ToolSpec {
        source: ToolSource::Mcp,
        group: Some(server.to_owned()),
        mutating: true,
        read_only_hint: tool.annotations.read_only_hint == Some(true),
        ..ToolSpec::new(name, &description(server, tool), parameters(tool)?)
    };
    let call = Call {
        connection: connection.clone(),
        tool: tool.clone(),
        read_only: shared.read_only,
        idle,
        total: idle.max(MAX_TOTAL.min(idle * 5)),
        server_name: connection.name(),
    };
    Some(Arc::new(McpTool {
        spec,
        call: Arc::new(call),
    }))
}

impl Tool for McpTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn input_schema(&self) -> InputSchema<'_> {
        InputSchema::Unchecked
    }

    /// The call ends itself after a silent `idle`; this limit also covers a person who answers.
    fn timeout(&self, _args: &Value, _context: &ToolContext) -> Option<Duration> {
        Some(self.call.total + ELICITATION_WAIT)
    }

    fn provenance(&self, _args: &Value) -> Option<Provenance> {
        let reference = format!("{}/{}", self.call.connection.id(), self.call.tool.name);
        Some(Provenance {
            source: UntrustedSource::Mcp,
            reference: Some(reference),
        })
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let call = self.call.clone();
        Box::pin(async move { Ok(call.run(args, context).await) })
    }
}

impl Call {
    async fn run(&self, args: Value, context: ToolContext) -> ToolResult {
        let (server, tool) = (self.connection.id(), &self.tool);
        if self.read_only {
            return failure(&format!(
                "MCP server {server} is read-only; tool {} was blocked before execution",
                tool.name
            ));
        }
        if context.signal.is_aborted() {
            return failure("MCP tool aborted");
        }
        let args = match checked_input(tool, args) {
            Ok(args) => args,
            Err(error) => return failure(&error.message),
        };
        let result = match self
            .connection
            .call_tool(tool, &args, &self.options(&context))
            .await
        {
            Ok(result) => result,
            Err(error) => {
                return failure(&format!(
                    "MCP tool {server}/{} failed: {}",
                    tool.name, error.message
                ));
            }
        };
        let app = mcp_app_meta(tool.meta.as_ref()).uri;
        let info = ResultInfo {
            server,
            server_name: self.server_name.as_deref(),
            tool: &tool.name,
            title: Some(tool.display_title()),
            app: app.as_deref(),
        };
        let mut output = mcp_result(&result, &info);
        // The call is done, and a second one could repeat its effect, so it stays a success.
        if let Err(error) = attach_media(&result, &context, &mut output).await {
            output.notice = Some(format!(
                "The media of this result could not be kept: {}",
                error.message
            ));
        }
        output
    }

    fn options(&self, context: &ToolContext) -> CallOptions {
        let on_progress = context
            .progress
            .clone()
            .map(|progress| -> OnProgress { Arc::new(move || progress.alive()) });
        let origin = context.from_module_surface.then(|| json!("module-surface"));
        CallOptions {
            signal: context.signal.clone(),
            idle: self.idle,
            total: self.total,
            on_progress,
            meta: origin.map(|origin| {
                JsonObject::from_iter([("flecten.dev/invocation-origin".to_owned(), origin)])
            }),
        }
    }
}

async fn attach_media(
    result: &JsonObject,
    context: &ToolContext,
    output: &mut ToolResult,
) -> Result<()> {
    let content = result
        .get("content")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let media = mcp_media(content)?;
    if media.is_empty() {
        return Ok(());
    }
    let save = context
        .save_media
        .as_ref()
        .ok_or_else(|| Error::invalid("MCP media requires session attachment storage"))?;
    output.attachments = Some(save(media).await?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(input_schema: Value) -> Option<Value> {
        let tool = json!({"name": "t", "inputSchema": input_schema});
        let tool = serde_json::from_value(tool).unwrap();
        parameters(&tool).map(Value::Object)
    }

    #[test]
    fn a_schema_without_a_type_is_an_object() {
        assert_eq!(listed(json!({})), Some(json!({"type": "object"})));
        let defs = json!({"$ref": "#/$defs/a", "$defs": {"a": {}}});
        assert_eq!(listed(defs).unwrap()["type"], "object");
        assert_eq!(listed(json!({"type": "string"})), None);
        assert_eq!(listed(json!({"anyOf": []})), None);
    }
}
