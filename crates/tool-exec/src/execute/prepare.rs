//! What happens to a call before it may run.

use fl_base::json::JsonObject;
use fl_events::approval::PermissionRequest;
use fl_events::hooks::{HookInput, HookName, HookOutcome};
use fl_events::{ToolCall, ToolResult};
use fl_ports::{PreparedCall, ToolContext};
use serde_json::{Value, json};

use super::{Executor, QueuedCall, restore_secrets};
use crate::authorize::authorize_call;
use crate::results::{add_hook_context, denied, failed_with, stopped};
use crate::review::PermissionReview;

/// A call that may run, with what allowed it.
pub(super) struct ReadyCall {
    pub prepared: PreparedCall,
    pub context: ToolContext,
    /// What every hook of this call is told: its arguments before a hook changed them.
    pub hook_input: HookInput,
    /// The answer of the hooks before the call.
    pub before: HookOutcome,
    pub request: Option<PermissionRequest>,
    /// The state of the rules when they allowed it.
    pub revision: Option<String>,
    pub feedback: Option<String>,
    pub review: Option<PermissionReview>,
    /// The words of the user a review relied on.
    pub intent: Option<String>,
}

/// A call that may not run.
pub(super) struct RefusedCall {
    pub result: ToolResult,
    pub review: Option<PermissionReview>,
    pub rejected_input: bool,
}

impl From<ToolResult> for Box<RefusedCall> {
    fn from(result: ToolResult) -> Self {
        Box::new(RefusedCall {
            result,
            review: None,
            rejected_input: false,
        })
    }
}

impl Executor {
    /// Restores secrets, asks the hooks and gets every permission.
    pub(super) async fn prepare(
        &self,
        queued: QueuedCall,
        mut context: ToolContext,
    ) -> Result<Box<ReadyCall>, Box<RefusedCall>> {
        let tools = &self.execution.tools;
        let name = &queued.shown.name;
        let call = restore_secrets(&**tools, queued.call, &context)
            .map_err(|error| denied(error.message))?;
        // Again, because an earlier call of the batch may have loaded the tool.
        let input = tools.prepare(&call);
        if self.execution.wants_stop() || context.signal.is_aborted() {
            return Err(stopped().into());
        }
        let mut prepared = input.map_err(|result| {
            Box::new(RefusedCall {
                result: *result,
                review: None,
                // A tool that waits is loaded by the refusal; the call was not wrong.
                rejected_input: !tools.unloaded(name),
            })
        })?;
        prepared.repaired |= queued.repaired;

        let hook_input = HookInput {
            tool_name: Some(prepared.call.name.clone()),
            tool_args: Some(prepared.call.args.clone()),
            ..self.hook_input()
        };
        let hooks = &self.gate.hooks;
        let before = hooks
            .run(HookName::PreToolUse, hook_input.clone(), &context.signal)
            .await;
        let refuse = |mut result: ToolResult| {
            add_hook_context(&mut result, &before);
            result
        };
        if before.blocked {
            let reason = before.reason.as_deref();
            let blocked = failed_with(
                format!(
                    "Blocked by hook: {}",
                    reason.unwrap_or("preToolUse denied the call")
                ),
                json!({ "kind": "hook", "event": "preToolUse" }),
            );
            return Err(refuse(blocked).into());
        }
        if let Some(args) = &before.updated_input {
            prepared = self.updated(&prepared, args, &context)?;
        }

        let intent = context.permission_intent.as_ref().and_then(|read| read());
        let tool = prepared.tool.clone();
        let permission = authorize_call(&prepared.call, &tool, &self.gate, &mut context).await;
        if let Some(refusal) = permission.refusal {
            return Err(Box::new(RefusedCall {
                result: refuse(refusal),
                review: permission.review,
                rejected_input: false,
            }));
        }
        let engine = context.permissions.as_ref();
        Ok(Box::new(ReadyCall {
            revision: engine.map(|engine| engine.revision()),
            prepared,
            context,
            hook_input,
            before,
            request: permission.request,
            feedback: permission.feedback,
            review: permission.review,
            intent,
        }))
    }

    /// The call with the arguments a hook gave it. The hook saw tags in place of secrets.
    fn updated(
        &self,
        prepared: &PreparedCall,
        args: &JsonObject,
        context: &ToolContext,
    ) -> Result<PreparedCall, Box<RefusedCall>> {
        let tools = &self.execution.tools;
        let call = ToolCall {
            args: Value::Object(args.clone()),
            ..prepared.call.clone()
        };
        let call =
            restore_secrets(&**tools, call, context).map_err(|error| denied(error.message))?;
        let mut updated = tools.prepare(&call).map_err(|result| *result)?;
        updated.repaired |= prepared.repaired;
        Ok(updated)
    }
}
