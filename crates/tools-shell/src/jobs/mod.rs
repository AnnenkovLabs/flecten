//! The `jobs` tool: background commands of the session and commands on other machines.

mod local;
mod record;
mod remote;
mod ssh;
#[cfg(all(test, unix))]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::tool::Provenance;
use fl_ports::{ArgumentIssue, InputSchema, Tool, ToolContext, ToolSpec};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::support::{arguments, failed, issue, job_wait, shell_provenance, spec, text, unless};
pub(crate) use local::NO_JOBS;
pub(crate) use record::{RemoteTarget, argv_schema, remote_target_schema};
use ssh::SshHost;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum JobsOp {
    #[default]
    List,
    Submit,
    Status,
    Output,
    Wait,
    Stop,
}

impl JobsOp {
    fn as_str(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Submit => "submit",
            Self::Status => "status",
            Self::Output => "output",
            Self::Wait => "wait",
            Self::Stop => "stop",
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct JobsArgs {
    pub op: JobsOp,
    pub remote: Option<RemoteTarget>,
    /// Program and arguments of a job on another machine; no shell reads them.
    pub argv: Option<Vec<String>>,
    pub id: Option<String>,
    pub lines: Option<usize>,
    pub offset: Option<u64>,
    pub timeout_ms: Option<u64>,
}

/// Shows and stops background jobs, and runs jobs on other machines.
pub fn jobs_tool() -> Arc<dyn Tool> {
    let spec = spec(&fl_base::schema!("tools/jobs.json"));
    let accepted = accepted(&spec);
    Arc::new(Jobs { spec, accepted })
}

struct Jobs {
    spec: ToolSpec,
    accepted: JsonObject,
}

/// The advertised schema with the limits it does not show.
fn accepted(spec: &ToolSpec) -> JsonObject {
    let mut schema = (*spec.parameters).clone();
    if let Some(Value::Object(properties)) = schema.get_mut("properties") {
        for (name, schema) in [
            ("remote", remote_target_schema()),
            ("argv", argv_schema()),
            ("id", json!({ "type": "string", "minLength": 1 })),
            (
                "lines",
                json!({ "type": "integer", "exclusiveMinimum": 0, "maximum": 2000 }),
            ),
            ("offset", json!({ "type": "integer", "minimum": 0 })),
        ] {
            properties.insert(name.to_owned(), schema);
        }
    }
    schema
}

impl Tool for Jobs {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn input_schema(&self) -> InputSchema<'_> {
        InputSchema::Own(&self.accepted)
    }

    fn refine(&self, value: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        let args: JobsArgs =
            arguments(value.clone()).map_err(|error| vec![issue("", error.message)])?;
        let mut issues = Vec::new();
        match args.op {
            JobsOp::List => {}
            JobsOp::Submit if args.remote.is_some() && args.argv.is_some() => {}
            JobsOp::Submit => issues.push(issue("", "Remote submit requires remote and argv")),
            op if args.id.is_none() => {
                issues.push(issue("id", format!("{} needs id", op.as_str())));
            }
            _ => {}
        }
        if args.op != JobsOp::Submit && (args.remote.is_some() || args.argv.is_some()) {
            issues.push(issue(
                "",
                "remote and argv are only valid for submit; other operations use the saved id",
            ));
        }
        unless(issues, value)
    }

    fn timeout(&self, args: &Value, context: &ToolContext) -> Option<Duration> {
        Some(job_wait(args, context))
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        let id = text(args, "id")
            .or_else(|| text(args, "op"))
            .unwrap_or_default();
        Some(shell_provenance(format!("job {id}")))
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move { run_jobs(arguments(args)?, &context).await })
    }
}

/// Runs an operation on a job of the session or of another machine.
pub(crate) async fn run_jobs(args: JobsArgs, context: &ToolContext) -> Result<ToolResult> {
    if args.remote.is_some()
        || args
            .id
            .as_deref()
            .is_some_and(|id| id.starts_with("remote-"))
    {
        return remote::run(&args, context, &SshHost::of_user()).await;
    }
    let Some(terminals) = &context.terminals else {
        return Ok(failed("Background jobs are not available in this session"));
    };
    local::run(&args, context, terminals.as_ref()).await
}
