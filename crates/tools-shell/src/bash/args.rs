//! What the `bash` tool takes: more than it advertises, so that calls of older chats still work.

use std::time::Duration;

use fl_base::json::JsonObject;
use fl_ports::{ArgumentIssue, ToolSpec};
use serde::Deserialize;
use serde_json::{Value, json};

use super::outputs::ExpectedOutput;
use crate::jobs::{RemoteTarget, argv_schema, remote_target_schema};
use crate::support::{arguments, is_blank, issue, unless};

/// The longest a foreground command may take.
pub(crate) const MAX_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum BashOp {
    #[default]
    Run,
    List,
    Read,
    Write,
    Wait,
    Stop,
    Submit,
    Kill,
    Output,
    Status,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BashArgs {
    #[serde(default)]
    pub op: BashOp,
    pub command: Option<String>,
    pub cwd: Option<String>,
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub background: bool,
    #[serde(default)]
    pub interactive: bool,
    pub id: Option<String>,
    pub title: Option<String>,
    pub input: Option<String>,
    pub lines: Option<usize>,
    pub offset: Option<u64>,
    #[serde(default)]
    pub expected_outputs: Vec<ExpectedOutput>,
    pub remote: Option<RemoteTarget>,
    pub argv: Option<Vec<String>>,
}

/// The advertised schema with the operations and fields it does not show.
pub(super) fn accepted(spec: &ToolSpec) -> JsonObject {
    let mut schema = (*spec.parameters).clone();
    if let Some(Value::Object(properties)) = schema.get_mut("properties") {
        let operations = [
            "run", "list", "read", "write", "wait", "stop", "submit", "kill", "output", "status",
        ];
        properties.insert(
            "op".to_owned(),
            json!({ "type": "string", "enum": operations }),
        );
        properties.insert("remote".to_owned(), remote_target_schema());
        properties.insert("argv".to_owned(), argv_schema());
    }
    schema
}

pub(super) fn refine(value: Value) -> Result<Value, Vec<ArgumentIssue>> {
    let args: BashArgs =
        arguments(value.clone()).map_err(|error| vec![issue("", error.message)])?;
    let mut issues = Vec::new();
    let mut wrong = |key: &str, message: &str| issues.push(issue(key, message));
    match args.op {
        BashOp::Run => {
            if is_blank(args.command.as_deref()) {
                wrong("command", "command is required for op='run'");
            }
            if args.background && args.interactive {
                wrong(
                    "interactive",
                    "Choose either background=true or interactive=true, not both.",
                );
            }
            if (args.background || args.interactive) && !args.expected_outputs.is_empty() {
                wrong(
                    "expectedOutputs",
                    "Output verification requires a non-interactive foreground command.",
                );
            }
            if args
                .timeout_ms
                .is_some_and(|limit| u128::from(limit) > MAX_TIMEOUT.as_millis())
            {
                wrong("timeoutMs", "run timeoutMs cannot exceed 600000.");
            }
        }
        BashOp::Write if args.input.is_none() => wrong("input", "write needs input"),
        BashOp::Wait if args.id.is_none() => wrong("id", "wait needs id"),
        BashOp::Output if args.id.is_none() => wrong("id", "output needs id"),
        BashOp::Status if args.id.is_none() => wrong("id", "status needs id"),
        BashOp::Submit if args.remote.is_none() || args.argv.is_none() => {
            wrong("", "Remote submit requires remote and argv");
        }
        _ => {}
    }
    if args.op != BashOp::Submit && (args.remote.is_some() || args.argv.is_some()) {
        wrong("", "remote and argv are only valid for op='submit'");
    }
    unless(issues, value)
}
