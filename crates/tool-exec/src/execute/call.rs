//! A call that was allowed: its lock, the last checks, the run and the hooks after it.

use std::sync::Arc;

use fl_base::paths::is_inside;
use fl_events::ToolResult;
use fl_events::approval::{PermissionPolicy, PermissionRequest};
use fl_events::hooks::{HookInput, HookName, SubagentHookPayload, SubagentPhase};
use fl_policy::permission_request_key;
use fl_ports::{PermissionEngine, ToolContext};
use serde_json::Value;

use super::prepare::ReadyCall;
use super::{Executor, QueuedCall, nested};
use crate::external::{external_directories, external_request, refreshed, with_open_folders};
use crate::path_locks::lock_files;
use crate::recheck::recheck;
use crate::request::permission_request;
use crate::results::{add_hook_context, add_notice, denied, failed, stopped};
use crate::review::{PermissionReview, Verdict};

impl Executor {
    /// Prepares and runs a call. The flag tells whether its input was refused.
    pub(super) async fn settle(
        &self,
        queued: QueuedCall,
        context: ToolContext,
    ) -> (ToolResult, Option<PermissionReview>, bool) {
        let signal = context.signal.clone();
        let is_stopped = || self.execution.wants_stop() || signal.is_aborted();
        match self.prepare(queued, context).await {
            Err(refused) if is_stopped() => (stopped(), refused.review, false),
            Err(refused) => (refused.result, refused.review, refused.rejected_input),
            Ok(ready) if is_stopped() => (stopped(), ready.review, false),
            Ok(ready) => (self.execute(&ready).await, ready.review, false),
        }
    }

    async fn execute(&self, ready: &ReadyCall) -> ToolResult {
        let call = &ready.prepared.call;
        let signal = &ready.context.signal;
        let hooks = &self.gate.hooks;
        if let Some(refusal) = self.refuse_done(&call.name) {
            return refusal;
        }
        let subagent = started_subagent(&call.name, &call.args);
        if let Some(subagent) = &subagent {
            let input = HookInput {
                subagent: Some(subagent.clone()),
                ..ready.hook_input.clone()
            };
            let outcome = hooks.run(HookName::Subagent, input, signal).await;
            if outcome.blocked {
                let reason = outcome.reason;
                return denied(reason.unwrap_or_else(|| "Subagent denied by hook".into()));
            }
        }

        let lock = if ready.prepared.tool.spec().mutating {
            let cwd = &self.context.cwd;
            let lock = self.locks.acquire(&call.name, &call.args, cwd, signal);
            match lock.await {
                Ok(lock) => Some(lock),
                Err(_) => return stopped(),
            }
        } else {
            None
        };
        if self.execution.wants_stop() {
            return stopped();
        }
        let mut result = self.run_checked(ready).await;
        drop(lock);

        if let Some(subagent) = subagent {
            let input = HookInput {
                subagent: Some(SubagentHookPayload {
                    phase: SubagentPhase::Stop,
                    task: None,
                    output: Some(result.output.clone()),
                    ok: Some(result.ok),
                    ..subagent
                }),
                ..ready.hook_input.clone()
            };
            hooks.run(HookName::Subagent, input, signal).await;
        }
        let input = HookInput {
            tool_ok: Some(result.ok),
            tool_output: Some(result.output.clone()),
            tool_error: result.error.clone().filter(|error| !error.is_empty()),
            ..ready.hook_input.clone()
        };
        let after = hooks
            .run(HookName::PostToolUse, input.clone(), signal)
            .await;
        if let Some(output) = &after.updated_output {
            result.output.clone_from(output);
        }
        if !result.ok {
            let failure = hooks.run(HookName::PostToolUseFailure, input, signal).await;
            add_hook_context(&mut result, &failure);
        }
        add_hook_context(&mut result, &ready.before);
        add_hook_context(&mut result, &after);
        if let Some(feedback) = &ready.feedback {
            add_notice(&mut result, &format!("User feedback:\n{feedback}"));
        }
        result
    }

    /// Why the work cannot end now, for a call of `done`.
    fn refuse_done(&self, tool: &str) -> Option<ToolResult> {
        if tool != "done" {
            return None;
        }
        if !self.done_is_alone {
            return Some(failed(
                "Call done alone, after all other tool results have been inspected.",
            ));
        }
        let criteria = self.execution.remaining_criteria.as_ref()?();
        if criteria.is_empty() {
            return None;
        }
        let list: Vec<String> = criteria.iter().map(|one| format!("- {one}")).collect();
        Some(failed(format!(
            "Cannot finish while work remains:\n{}",
            list.join("\n")
        )))
    }

    /// Checks once more what may have changed since the permission, then runs the call.
    async fn run_checked(&self, ready: &ReadyCall) -> ToolResult {
        let signal = &ready.context.signal;
        if signal.is_aborted() {
            return stopped();
        }
        if let Some(inbox) = &ready.context.child_inbox
            && let Err(error) = inbox.checkpoint(signal.clone()).await
        {
            if signal.is_aborted() {
                return stopped();
            }
            return failed(error.message);
        }
        let prepared = &ready.prepared;
        let (name, args) = (&prepared.call.name, &prepared.call.args);
        // Other chats and subagents change files of the same folder.
        let Ok(_files) = lock_files(name, args, &ready.context.cwd, signal).await else {
            return stopped();
        };
        let context = with_open_folders(&refreshed(&ready.context));
        // Paths are resolved again: a link may have changed while the question was open.
        match permission_request(&prepared.call, &*prepared.tool, &context).await {
            Ok(request) => {
                if let Some(refusal) = refuse_changed(ready, request.as_ref(), &context).await {
                    return refusal;
                }
            }
            Err(error) => return denied(error.message),
        }
        if prepared.call.name == "bash"
            && let Some(verifier) = &self.execution.shadow_verifier
            && let Some(result) = verifier.try_consume(&prepared.call.args, signal).await
        {
            return result;
        }
        if let Some(speculative) = &self.execution.speculative {
            let engine = context.permissions.as_ref();
            let revision = engine.map(|engine| engine.revision());
            let ran = speculative.consume(&prepared.call.id, revision.as_deref(), signal);
            if let Some(result) = ran.await {
                return result;
            }
        }
        // Waiting for work that was started ahead ends without a result when the call is stopped.
        if signal.is_aborted() {
            return stopped();
        }
        nested::run(&self.execution, prepared.clone(), context).await
    }
}

/// Why the permission of a call does not cover what it would do now.
async fn refuse_changed(
    ready: &ReadyCall,
    request: Option<&PermissionRequest>,
    context: &ToolContext,
) -> Option<ToolResult> {
    let engine = context.permissions.as_ref();
    let has_new_rules = ready.revision != engine.map(|engine| engine.revision());
    if let Some(request) = request {
        let folders = match external_directories(request, context) {
            Ok(folders) => folders,
            Err(error) => return Some(denied(error.message)),
        };
        for folder in &folders {
            let decision = engine.map(|engine| engine.check(&external_request(request, folder)));
            if let Some(decision) = decision
                && (decision.policy == PermissionPolicy::Deny
                    || decision.policy == PermissionPolicy::Ask && has_new_rules)
            {
                return Some(denied(decision.reason));
            }
            if !is_inside(&context.cwd, folder, &context.authorized_external_paths) {
                return Some(denied(
                    "Directory access changed before execution. Request access again.",
                ));
            }
        }
    }
    let blocked = recheck(request, context).await;
    if let (Some(now), Some(then)) = (request, &ready.request)
        && permission_request_key(now) != permission_request_key(then)
    {
        return Some(denied(
            "The operation's resources or risks changed while it was waiting. Request permission again for the current operation.",
        ));
    }
    let asks_now = |engine: &Arc<dyn PermissionEngine>| {
        request.is_some_and(|request| engine.check(request).policy == PermissionPolicy::Ask)
    };
    if has_new_rules && engine.is_some_and(asks_now) {
        return Some(denied(
            "Permission settings changed before execution. Request permission again under the current rules.",
        ));
    }
    let was_reviewed = ready
        .review
        .as_ref()
        .is_some_and(|review| review.verdict == Verdict::Allow);
    let intent = context.permission_intent.as_ref().and_then(|read| read());
    if was_reviewed && (ready.intent.is_none() || intent != ready.intent) {
        return Some(denied(
            "Human authorization changed before execution. Request permission again.",
        ));
    }
    blocked
}

/// The subagent a call starts, for the hooks around it.
fn started_subagent(tool: &str, args: &Value) -> Option<SubagentHookPayload> {
    let starts = tool == "task"
        && match args.get("operation") {
            None => true,
            Some(operation) => operation == "run",
        };
    let text = |name: &str| args.get(name).and_then(Value::as_str).map(str::to_owned);
    starts.then(|| SubagentHookPayload {
        agent: text("agent").unwrap_or_else(|| "unknown".into()),
        phase: SubagentPhase::Start,
        task: text("prompt"),
        output: None,
        ok: None,
    })
}
