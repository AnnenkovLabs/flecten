//! The `terminal` tool: shells that stay open between calls.

mod command;
mod run;
mod stream;
mod wait;

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::tool::Provenance;
use fl_ports::{ArgumentIssue, InputSchema, Tool, ToolContext, ToolSpec};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::support::{
    ANSWER_GRACE, arguments, is_blank, issue, milliseconds, shell_provenance, spec, text, unless,
};
pub(crate) use run::run_terminal;

/// The longest a command is waited for. It runs on after that.
const MAX_WAIT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TerminalOp {
    Run,
    Write,
    Read,
    Resize,
    Kill,
    #[default]
    List,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TerminalArgs {
    pub op: TerminalOp,
    pub id: Option<String>,
    pub title: Option<String>,
    pub command: Option<String>,
    pub input: Option<String>,
    pub cwd: Option<String>,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
    pub timeout_ms: Option<u64>,
}

/// Runs commands in terminals that the user sees too.
pub fn terminal_tool() -> Arc<dyn Tool> {
    let spec = spec(&fl_base::schema!("tools/terminal.json"));
    let accepted = accepted(&spec);
    Arc::new(Terminal { spec, accepted })
}

struct Terminal {
    spec: ToolSpec,
    accepted: JsonObject,
}

/// The advertised schema with the operation it does not show.
fn accepted(spec: &ToolSpec) -> JsonObject {
    let mut schema = (*spec.parameters).clone();
    if let Some(Value::Object(properties)) = schema.get_mut("properties") {
        let operations = ["run", "write", "read", "resize", "kill", "list"];
        let size =
            |maximum: u16| json!({ "type": "integer", "exclusiveMinimum": 0, "maximum": maximum });
        properties.insert(
            "op".to_owned(),
            json!({ "type": "string", "enum": operations }),
        );
        properties.insert("cols".to_owned(), size(500));
        properties.insert("rows".to_owned(), size(300));
    }
    schema
}

impl Tool for Terminal {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn input_schema(&self) -> InputSchema<'_> {
        InputSchema::Own(&self.accepted)
    }

    fn refine(&self, value: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        let args: TerminalArgs =
            arguments(value.clone()).map_err(|error| vec![issue("", error.message)])?;
        let mut issues = Vec::new();
        match args.op {
            TerminalOp::Run if is_blank(args.command.as_deref()) => {
                issues.push(issue("command", "run needs command"));
            }
            TerminalOp::Write if args.input.is_none() => {
                issues.push(issue("input", "write needs input"));
            }
            TerminalOp::Resize if args.cols.is_none() && args.rows.is_none() => {
                issues.push(issue("cols", "resize needs cols or rows"));
            }
            _ => {}
        }
        unless(issues, value)
    }

    fn timeout(&self, args: &Value, _context: &ToolContext) -> Option<Duration> {
        Some(if text(args, "op") == Some("run") {
            milliseconds(args, "timeoutMs").unwrap_or(MAX_WAIT) + ANSWER_GRACE
        } else {
            Duration::from_secs(30)
        })
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        let command = text(args, "command").filter(|command| !command.is_empty());
        let terminal = || format!("terminal {}", text(args, "id").unwrap_or("default"));
        Some(shell_provenance(
            command.map_or_else(terminal, str::to_owned),
        ))
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move { run_terminal(arguments(args)?, &context).await })
    }
}
