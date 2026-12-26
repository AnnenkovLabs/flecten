//! What events prove about a task, read from their types and typed data, never from text.

use fl_events::EventKind;
use fl_events::tool::{ToolCall, ToolResult, mutated_paths};
use fl_proto::task_progress::{TaskAttentionKind, TaskUnit};
use serde_json::Value;

use super::observation::ProgressObservation;

const EDIT_TOOLS: [&str; 5] = [
    "edit",
    "write",
    "apply_patch",
    "notebook_edit",
    "batch_exec",
];
const SHELL_TOOLS: [&str; 2] = ["bash", "terminal"];
/// Coordination and bookkeeping calls: they say nothing about how far the work is.
const SILENT_TOOLS: [&str; 10] = [
    "ask",
    "ask_talker",
    "context",
    "criterion",
    "jobs",
    "memory",
    "skill",
    "task",
    "tool_search",
    "worker",
];
/// The loop stopped a repetition or gave up on a goal that stopped moving.
const LOOP_REASONS: [&str; 3] = ["repetition_loop", "goal_no_progress", "tool_error_loop"];
/// A completion attempt was sent back: by the critic or by open acceptance criteria.
const REPAIR_REASONS: [&str; 2] = ["critic_repair", "completion_deferred"];

/// What a finished tool call proves; nothing for bookkeeping.
pub fn tool_evidence(call: &ToolCall, result: &ToolResult) -> Option<ProgressObservation> {
    let name = call.name.as_str();
    let data = result.data.as_ref().unwrap_or(&Value::Null);
    if name == "todo" && result.ok {
        return planned(data);
    }
    if name == "done" || SILENT_TOOLS.contains(&name) {
        return None;
    }
    if !result.ok && data["aborted"] == true {
        return None;
    }
    if SHELL_TOOLS.contains(&name) {
        let foreground = verification(&call.args);
        if let (Some(verifies), Some(shell)) = (foreground, ShellData::read(data)) {
            // Only the harness supplies an exit code. Neither a plan nor a command name proves a
            // check.
            if verifies || shell.checked {
                let passed = result.ok && shell.exit_code == Some(0);
                return Some(ProgressObservation::Checked { passed });
            }
            if result.ok && shell.exit_code.is_none() {
                return None;
            }
        }
        if changed_files(&data["checkpoint"]) {
            return Some(ProgressObservation::Edited { paths: Vec::new() });
        }
        foreground?;
    }
    if !result.ok {
        return Some(ProgressObservation::ToolFailed);
    }
    if EDIT_TOOLS.contains(&name) {
        let paths = mutated_paths(call, result);
        return (!paths.is_empty()).then_some(ProgressObservation::Edited { paths });
    }
    Some(ProgressObservation::Activity)
}

/// What one event of the working session, or of its subagents, says about the task.
pub fn session_evidence(event: &EventKind) -> Option<ProgressObservation> {
    use ProgressObservation as Seen;
    let attention = |kind| Some(Seen::Attention { kind, until: None });
    match event {
        EventKind::JobFinished { checkpoint, .. } => checkpoint
            .as_ref()
            .is_some_and(changed_files)
            .then(|| Seen::Edited { paths: Vec::new() }),
        EventKind::GuardStuck => attention(TaskAttentionKind::Looping),
        EventKind::VerificationFinished { exit_code } => Some(Seen::Checked {
            passed: *exit_code == Some(0),
        }),
        EventKind::ToolFinished { call, result } => tool_evidence(call, result),
        // An edit of a subagent is an edit of this task; its own bookkeeping stays with it.
        EventKind::SubagentEvent { event, .. } => match &event.kind {
            EventKind::ToolFinished { call, result } => {
                tool_evidence(call, result).filter(|seen| matches!(seen, Seen::Edited { .. }))
            }
            _ => None,
        },
        EventKind::SubagentFinished {
            cancelled: true, ..
        } => None,
        EventKind::SubagentFinished { result, .. } => Some(if result.ok {
            Seen::Activity
        } else {
            Seen::ToolFailed
        }),
        EventKind::ContextCompacted(compacted) => compacted.page.as_ref().map(|_| Seen::Activity),
        EventKind::ProviderRetry { until, .. } => Some(Seen::Attention {
            kind: TaskAttentionKind::Retrying,
            until: Some(*until),
        }),
        EventKind::TurnStarted { .. } => Some(Seen::Recovered {
            kind: TaskAttentionKind::Retrying,
        }),
        EventKind::TurnFinished { reason, .. } => match reason.as_str() {
            "tool_use" => Some(Seen::Round),
            reason if LOOP_REASONS.contains(&reason) => attention(TaskAttentionKind::Looping),
            reason if REPAIR_REASONS.contains(&reason) => Some(Seen::Reopened {
                reason: TaskAttentionKind::Repairing,
            }),
            _ => None,
        },
        _ => None,
    }
}

fn planned(data: &Value) -> Option<ProgressObservation> {
    if data["kind"] != "todo" {
        return None;
    }
    let mut completed = 0;
    let mut remaining = 0;
    let mut first = None;
    let mut current = None;
    for item in data["items"].as_array()? {
        let content = item["content"].as_str()?;
        match item["status"].as_str()? {
            "completed" => completed += 1,
            "cancelled" => {}
            status @ ("pending" | "in_progress") => {
                remaining += 1;
                first = first.or(Some(content));
                current = current.or((status == "in_progress").then_some(content));
            }
            _ => return None,
        }
    }
    let step = current.or(first).map(str::to_owned);
    Some(ProgressObservation::Planned {
        completed,
        remaining,
        step,
        unit: TaskUnit::Steps,
    })
}

/// Whether a foreground command was meant as a check. `None` when it is not a foreground command.
fn verification(args: &Value) -> Option<bool> {
    let args = args.as_object()?;
    let foreground = args.get("op").is_none_or(|op| op == "run")
        && args
            .get("background")
            .is_none_or(|background| background == false);
    let verifies = args.get("verification").map_or(Some(false), Value::as_bool);
    verifies.filter(|_| foreground)
}

struct ShellData {
    exit_code: Option<i64>,
    /// The harness checked something itself.
    checked: bool,
}

impl ShellData {
    fn read(data: &Value) -> Option<Self> {
        let exit = data.get("exitCode")?;
        if !exit.is_null() && exit.as_i64().is_none() {
            return None;
        }
        let outputs = data["verifiedOutputs"]
            .as_array()
            .is_some_and(|outputs| !outputs.is_empty());
        let checked =
            outputs || data["outputVerification"] == "failed" || data["shadowSpeculative"] == true;
        Some(Self {
            exit_code: exit.as_i64(),
            checked,
        })
    }
}

fn changed_files(checkpoint: &Value) -> bool {
    checkpoint["files"].as_u64().is_some_and(|files| files > 0)
}
