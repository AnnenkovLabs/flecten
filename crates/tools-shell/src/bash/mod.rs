//! The `bash` tool: foreground commands, background jobs, jobs on other machines and terminals.

mod args;
mod background;
mod dispatch;
mod foreground;
mod outputs;

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::tool::Provenance;
use fl_ports::{ArgumentIssue, InputSchema, Shell, ShellRun, Tool, ToolContext, ToolSpec};
use fl_tool_util::resolve_tool_path;
use serde_json::Value;

use crate::support::{
    ANSWER_GRACE, arguments, job_wait, milliseconds, shell_provenance, spec, text,
};
use args::{BashArgs, MAX_TIMEOUT};
use background::Watch;

/// Runs commands in the shell of the session.
pub fn bash_tool() -> Arc<dyn Tool> {
    let spec = spec(&fl_base::schema!("tools/bash.json"));
    let accepted = args::accepted(&spec);
    Arc::new(Bash { spec, accepted })
}

/// `bash` for features of the app that run a command themselves.
pub fn bash_shell() -> Arc<dyn Shell> {
    Arc::new(BashShell)
}

struct Bash {
    spec: ToolSpec,
    accepted: JsonObject,
}

impl Tool for Bash {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn input_schema(&self) -> InputSchema<'_> {
        InputSchema::Own(&self.accepted)
    }

    fn refine(&self, args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        args::refine(args)
    }

    fn timeout(&self, args: &Value, context: &ToolContext) -> Option<Duration> {
        Some(if text(args, "op") == Some("wait") {
            job_wait(args, context)
        } else {
            let longest = || MAX_TIMEOUT.max(context.limits.bash_timeout);
            milliseconds(args, "timeoutMs").unwrap_or_else(longest) + ANSWER_GRACE
        })
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        let operation = || {
            let op = text(args, "op").unwrap_or("run");
            format!("{op} {}", text(args, "id").unwrap_or("default"))
        };
        let command = text(args, "command").map(str::to_owned);
        Some(shell_provenance(command.unwrap_or_else(operation)))
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move { dispatch::run(arguments(args)?, &context).await })
    }
}

struct BashShell;

impl Shell for BashShell {
    fn run(&self, run: ShellRun, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move {
            let args = BashArgs {
                cwd: run.cwd,
                timeout_ms: run
                    .timeout
                    .map(|limit| u64::try_from(limit.as_millis()).unwrap_or(u64::MAX)),
                ..BashArgs::default()
            };
            if !run.background {
                return dispatch::foreground(&args, &run.command, &context).await;
            }
            let cwd = resolve_tool_path(&context.cwd, args.cwd.as_deref().unwrap_or("."));
            let watch = Watch {
                persistent: run.persistent,
                on_output: run.on_output,
            };
            background::start(&args, &run.command, &context, &cwd, watch).await
        })
    }
}
