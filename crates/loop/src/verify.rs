//! Checks the work before it counts as done: first the check of the project, then a critic of the
//! changes. Each run is sent back to work once at most.

use std::time::Duration;

use fl_agent_context::LoopOptions;
use fl_base::{Abort, utf16};
use fl_events::tool::mutated_paths;
use fl_events::{EventKind, ToolCall, ToolResult};
use fl_tool_exec::{ToolExecution, run_check};
use serde_json::Value;

use crate::changes::workspace_diff;
use crate::critic::{CriticTask, review};

const CHECK_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_CHECK_OUTPUT: usize = 4000;
const MAX_SEEN_OUTPUT: usize = 1200;

#[derive(Default)]
pub(crate) struct CompletionVerifier {
    /// Files the tools changed.
    changed: Vec<String>,
    /// Something changed after the last check.
    is_unchecked: bool,
    /// Whether the last check passed, and what it said.
    check: Option<(bool, String)>,
    has_sent_back: bool,
}

impl CompletionVerifier {
    /// Takes a finished call. Whether it changed a file.
    pub fn observe(&mut self, call: &ToolCall, result: &ToolResult) -> bool {
        if matches!(call.name.as_str(), "bash" | "terminal") {
            let state = if result.ok { "ok" } else { "failed" };
            let output = utf16::tail(&result.output, MAX_SEEN_OUTPUT);
            self.check = Some((result.ok, format!("{} ({state}): {output}", call.name)));
            self.is_unchecked = false;
            return false;
        }
        let is_mutation = matches!(
            call.name.as_str(),
            "edit" | "write" | "apply_patch" | "notebook_edit" | "batch_exec"
        );
        if !result.ok || !is_mutation {
            return false;
        }
        let paths = mutated_paths(call, result);
        let has_changed = !paths.is_empty();
        self.is_unchecked |= has_changed;
        for path in paths {
            if !self.changed.contains(&path) {
                self.changed.push(path);
            }
        }
        has_changed
    }

    /// What the model still has to repair, or nothing.
    pub async fn verify(
        &mut self,
        prompt: &str,
        options: &LoopOptions,
        execution: &ToolExecution,
    ) -> Option<String> {
        let base = &options.base;
        let is_stopped =
            base.signal.is_aborted() || base.stop_signal.as_ref().is_some_and(Abort::is_aborted);
        if !options.critic || self.changed.is_empty() || self.has_sent_back || is_stopped {
            return None;
        }
        let feedback = match self.run_check(options, execution).await {
            Some(failure) => Some(failure),
            None => {
                let cwd = &base.tool_context.cwd;
                let diff = workspace_diff(cwd, &self.changed, &base.signal).await;
                let check = self.check.as_ref();
                let task = CriticTask {
                    task: options.original_prompt.as_deref().unwrap_or(prompt),
                    diff: &diff,
                    // A check says nothing of what changed after it.
                    check: check.map(|(passed, text)| (*passed && !self.is_unchecked, &**text)),
                };
                review(task, options).await
            }
        };
        self.has_sent_back = feedback.is_some();
        feedback
    }

    /// Runs the check of the project over changes nobody checked; the text of a failure.
    async fn run_check(
        &mut self,
        options: &LoopOptions,
        execution: &ToolExecution,
    ) -> Option<String> {
        let command = options
            .shadow_check_command
            .as_ref()
            .filter(|_| self.is_unchecked)?;
        let result = run_check(execution, command, CHECK_TIMEOUT).await?;
        let exit_code = result
            .data
            .as_ref()?
            .get("exitCode")
            .and_then(Value::as_i64)?;
        self.is_unchecked = false;
        (options.base.emit)(EventKind::VerificationFinished {
            exit_code: Some(exit_code),
        });
        let output = utf16::tail(&result.output, MAX_CHECK_OUTPUT);
        let report = format!("Stage 0 auto-check ({command}) exited {exit_code}:\n{output}");
        self.check = Some((exit_code == 0, report));
        (exit_code != 0).then(|| format!(
            "<system-reminder>\nAutomatic verification ({command}) failed with exit code {exit_code}:\n{output}\nFix the failures and re-verify.\n</system-reminder>"
        ))
    }
}
