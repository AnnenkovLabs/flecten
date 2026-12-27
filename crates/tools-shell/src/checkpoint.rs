//! Snapshots of the workspace around a shell step, so that `/undo` also covers bash, terminal input
//! and background jobs.

use std::path::Path;

use fl_base::{Result, utf16};
use fl_events::ToolResult;
use fl_policy::{DestructiveReach, Operands, TargetVerdict, classify_targets, find_destructive};
use fl_ports::{ShellCheckpointRequest, ShellCheckpointStep, ShellCheckpointSummary, ToolContext};
use serde_json::Value;

use crate::support::with_data;

const LABEL_CHARS: usize = 80;

/// A shell step about to run.
pub(crate) struct ShellStep<'a> {
    pub tool: &'a str,
    pub command: &'a str,
    pub cwd: &'a Path,
}

/// Workspace paths a command deletes by name; their ignored files join the snapshot before it.
fn deleted_paths(command: &str, cwd: &Path, root: &Path) -> Vec<String> {
    let mut paths = Vec::new();
    for found in find_destructive(command) {
        let rule = found.rule;
        if rule.reach != DestructiveReach::Workspace || rule.operands == Operands::Tree {
            continue;
        }
        for verdict in classify_targets(&found, cwd, root) {
            if let TargetVerdict::Inside { path, .. } = verdict
                && !paths.contains(&path)
            {
                paths.push(path);
            }
        }
    }
    paths
}

fn label(tool: &str, command: &str) -> String {
    let line = command.split('\n').next().unwrap_or_default();
    if utf16::len(line) <= LABEL_CHARS {
        return format!("{tool}: {line}");
    }
    format!("{tool}: {}...", utf16::head(line, LABEL_CHARS - 3))
}

/// Looks at the workspace before the step; nothing where the session takes no snapshots.
pub(crate) async fn begin(
    context: &ToolContext,
    step: &ShellStep<'_>,
) -> Result<Option<Box<dyn ShellCheckpointStep>>> {
    let Some(checkpoints) = &context.shell_checkpoints else {
        return Ok(None);
    };
    let command = match &context.provider_protection {
        Some(protection) => protection.vault().protect_text(step.command),
        None => step.command.to_owned(),
    };
    let request = ShellCheckpointRequest {
        tool: step.tool.to_owned(),
        label: label(step.tool, &command),
        command,
        session_id: context.session_id.to_string(),
        include: deleted_paths(step.command, step.cwd, &context.cwd),
    };
    checkpoints.begin(request).await.map(Some)
}

/// The summary as it goes into the data of a result or event.
pub(crate) fn summary_value(summary: &ShellCheckpointSummary) -> Value {
    // A plain structure of numbers and texts always becomes JSON.
    serde_json::to_value(summary).unwrap_or_default()
}

/// Runs a shell step between two snapshots and puts what changed into its data.
pub(crate) async fn with_checkpoint(
    context: &ToolContext,
    step: ShellStep<'_>,
    run: impl Future<Output = Result<ToolResult>>,
) -> Result<ToolResult> {
    let Some(before) = begin(context, &step).await? else {
        return run.await;
    };
    let result = run.await;
    let summary = before.finish().await;
    let mut result = with_data(result?, "checkpoint", summary_value(&summary));
    if let Some(reason) = &summary.unavailable
        && !find_destructive(step.command).is_empty()
    {
        let warning =
            format!("No snapshot covers this command, so /undo cannot take it back: {reason}");
        add_notice(&mut result, warning);
    }
    // A command typed into a terminal can outlive the call, and its snapshot with it.
    let is_on = |key: &str| {
        let data = result.data.as_ref().and_then(|data| data.get(key));
        data.and_then(Value::as_bool) == Some(true)
    };
    if step.tool == "terminal" && (is_on("timedOut") || is_on("waitingForInput")) {
        let warning = "The command is still running: no snapshot covers what it changes from now on, so /undo cannot take that back.";
        add_notice(&mut result, warning.to_owned());
    }
    Ok(result)
}

fn add_notice(result: &mut ToolResult, warning: String) {
    let notices = result.notice.take().into_iter().chain([warning]);
    result.notice = Some(notices.collect::<Vec<_>>().join("\n"));
}
