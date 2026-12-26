//! Which part of the crate answers a `bash` call.

use fl_base::Result;
use fl_events::ToolResult;
use fl_ports::ToolContext;
use fl_tool_util::resolve_tool_path;
use serde_json::{Value, json};

use super::args::{BashArgs, BashOp};
use super::background::{self, Watch};
use super::foreground::run_foreground;
use super::outputs::verify_outputs;
use crate::checkpoint::{ShellStep, with_checkpoint};
use crate::jobs::{JobsArgs, JobsOp, NO_JOBS, run_jobs};
use crate::support::{failed, is_blank};
use crate::terminal::{TerminalArgs, TerminalOp, run_terminal};

/// Runs a call of any operation.
pub(super) async fn run(args: BashArgs, context: &ToolContext) -> Result<ToolResult> {
    match args.op {
        BashOp::Run => run_command(args, context).await,
        BashOp::List => list(context).await,
        BashOp::Submit => jobs(JobsOp::Submit, args, context).await,
        BashOp::Wait => jobs(JobsOp::Wait, args, context).await,
        BashOp::Status => jobs(JobsOp::Status, args, context).await,
        BashOp::Output => jobs(JobsOp::Output, args, context).await,
        BashOp::Read if is_job(&args, context) => jobs(JobsOp::Output, args, context).await,
        BashOp::Stop | BashOp::Kill if is_job(&args, context) => {
            jobs(JobsOp::Stop, args, context).await
        }
        BashOp::Read => terminal(TerminalOp::Read, args, context).await,
        BashOp::Write => terminal(TerminalOp::Write, args, context).await,
        BashOp::Stop | BashOp::Kill => terminal(TerminalOp::Kill, args, context).await,
    }
}

async fn run_command(args: BashArgs, context: &ToolContext) -> Result<ToolResult> {
    let Some(command) = args
        .command
        .clone()
        .filter(|command| !is_blank(Some(command)))
    else {
        return Ok(failed("command is required for op='run'"));
    };
    if args.interactive {
        return terminal(TerminalOp::Run, args, context).await;
    }
    if args.background {
        let cwd = resolve_tool_path(&context.cwd, args.cwd.as_deref().unwrap_or("."));
        return background::start(&args, &command, context, &cwd, Watch::default()).await;
    }
    foreground(&args, &command, context).await
}

/// Runs a command to its end between two snapshots and checks the files it was to make.
pub(super) async fn foreground(
    args: &BashArgs,
    command: &str,
    context: &ToolContext,
) -> Result<ToolResult> {
    let cwd = resolve_tool_path(&context.cwd, args.cwd.as_deref().unwrap_or("."));
    let step = ShellStep {
        tool: "bash",
        command,
        cwd: &cwd,
    };
    with_checkpoint(context, step, async {
        let result = run_foreground(args, command, &cwd, context).await?;
        Ok(verify_outputs(result, &args.expected_outputs, &cwd, context).await)
    })
    .await
}

/// An unknown id counts by its form, so that a job that is gone is not looked for among terminals.
fn is_job(args: &BashArgs, context: &ToolContext) -> bool {
    let Some(id) = &args.id else {
        return false;
    };
    let known = || {
        context
            .terminals
            .as_ref()
            .is_some_and(|all| all.get_job(id).is_some())
    };
    id.starts_with("job-") || id.starts_with("remote-") || known()
}

async fn jobs(op: JobsOp, args: BashArgs, context: &ToolContext) -> Result<ToolResult> {
    let args = JobsArgs {
        op,
        remote: args.remote,
        argv: args.argv,
        id: args.id,
        lines: args.lines,
        offset: args.offset,
        timeout_ms: args.timeout_ms,
    };
    run_jobs(args, context).await
}

async fn terminal(op: TerminalOp, args: BashArgs, context: &ToolContext) -> Result<ToolResult> {
    let args = TerminalArgs {
        op,
        id: args.id,
        title: args.title,
        command: args.command,
        input: args.input,
        cwd: args.cwd,
        timeout_ms: args.timeout_ms,
        ..TerminalArgs::default()
    };
    run_terminal(args, context).await
}

async fn list(context: &ToolContext) -> Result<ToolResult> {
    let (jobs, terminals) = tokio::try_join!(
        run_jobs(JobsArgs::default(), context),
        run_terminal(TerminalArgs::default(), context),
    )?;
    let mut sections = Vec::new();
    if jobs.ok && !jobs.output.is_empty() && jobs.output != NO_JOBS {
        sections.push(format!("Background jobs:\n{}", jobs.output));
    }
    if terminals.ok && !is_blank(Some(&terminals.output)) {
        sections.push(format!("Interactive terminals:\n{}", terminals.output));
    }
    let ok = jobs.ok || terminals.ok;
    let list = |result: &ToolResult, key: &str| -> Value {
        let found = result.data.as_ref().and_then(|data| data.get(key));
        found.cloned().unwrap_or_else(|| json!([]))
    };
    Ok(ToolResult {
        ok,
        output: if sections.is_empty() {
            "No active background jobs or terminals.".to_owned()
        } else {
            sections.join("\n\n")
        },
        data: Some(json!({
            "kind": "bash_sessions",
            "jobs": list(&jobs, "jobs"),
            "remoteJobs": list(&jobs, "remoteJobs"),
            "terminals": list(&terminals, "terminals"),
        })),
        error: if ok {
            None
        } else {
            jobs.error.or(terminals.error)
        },
        ..ToolResult::default()
    })
}
