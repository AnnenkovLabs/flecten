//! Calls from the page of a module. They go through the same executor as the calls of the model,
//! with the same questions to the user.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result, codes};
use fl_events::module_surface::ModuleSurfaceInput;
use fl_events::{ToolCall, ToolResult};
use fl_ports::{Deadline, HookRunner, NestedTools, Tool, ToolContext};
use serde_json::{Value, json};

use crate::commands::{Answer, now};
use crate::hooks::SessionHooks;
use crate::media::{load_tool_media, save_tool_media};
use crate::parts::SurfaceCall;
use crate::runtime::{Runtime, with};

/// How long a request may go without progress, the time of approvals apart.
const TIME: Duration = Duration::from_secs(300);

/// Runs one request of a page and gives the result with its media. It belongs to the run that is
/// active now, and ends with it.
pub(crate) fn invoke_module_surface(runtime: &Arc<Runtime>, input: ModuleSurfaceInput) -> Answer {
    let options = runtime.options();
    let Some(modules) = options.modules.clone() else {
        return now(Err(Error::invalid("Module runtime is unavailable")));
    };
    let session_id = runtime.reserve_session_id();
    let run = runtime.state().active.clone();
    let parent = run.map_or_else(Abort::new, |run| run.controller.clone());
    let signal = parent.child();
    let deadline = Deadline::new(TIME);
    let asks = options
        .approval_timeout
        .is_none_or(|timeout| !timeout.is_zero());
    let context = ToolContext {
        from_module_surface: true,
        save_media: Some(save_tool_media(options.clone(), &session_id)),
        terminals: Some(runtime.terminals.clone()),
        permissions: options.permissions.clone(),
        boundary: options.boundary.clone(),
        secrets: Arc::new(
            options
                .secrets
                .as_ref()
                .map(|read| read())
                .unwrap_or_default(),
        ),
        approvals: asks.then(|| runtime.approvals.gate(&session_id)),
        checkpoints: options.checkpoints.clone(),
        shell_checkpoints: options.shell_checkpoints.clone(),
        tools: Some(Arc::new(SurfaceTools {
            hooks: SessionHooks::new(
                &runtime.parts.hooks,
                &options.hooks,
                Some(modules.clone()),
                &session_id,
                &options.cwd,
                with(&runtime.me, |runtime, event| runtime.emit(event)),
            ),
            call_id: format!("module-ui-{}", input.request.id),
            runtime: runtime.clone(),
        })),
        ..ToolContext::new(
            &session_id,
            &options.cwd,
            &(options.log_dir)(&session_id),
            options.limits,
            (runtime.parts.reads)(),
            signal.clone(),
        )
    };
    let context = deadline.scope(context, signal.clone());
    let call = Call {
        parent,
        signal,
        deadline,
        running: modules.invoke_surface(input, context),
    };
    Box::pin(async move {
        let result = call.finish().await?;
        let references = result.attachments.clone().unwrap_or_default();
        let mut reply = serde_json::to_value(&result)?;
        // The bytes go only into this answer, never into logs or the conversation.
        if !references.is_empty() {
            let media = load_tool_media(options, &session_id)(references).await?;
            reply["media"] = serde_json::to_value(media)?;
        }
        Ok(reply)
    })
}

struct Call {
    parent: Abort,
    signal: Abort,
    deadline: Arc<Deadline>,
    running: BoxFuture<'static, Result<ToolResult>>,
}

impl Call {
    async fn finish(self) -> Result<ToolResult> {
        let stopped = |kind: &str, error: &str| ToolResult {
            ok: false,
            error: Some(error.to_owned()),
            data: Some(json!({ "errorKind": kind })),
            ..ToolResult::default()
        };
        tokio::select! {
            biased;
            _ = self.parent.cancelled() => Ok(stopped("aborted", "Module request aborted")),
            () = self.deadline.expired() => {
                self.signal
                    .abort(Error::new(codes::TIMEOUT, "Module execution timed out"));
                Ok(stopped("timeout", "Module execution timed out"))
            }
            result = self.running => result,
        }
    }
}

struct SurfaceTools {
    runtime: Arc<Runtime>,
    hooks: SessionHooks,
    call_id: String,
}

impl NestedTools for SurfaceTools {
    /// A page reaches only the tool its module hands over.
    fn resolve(&self, _name: &str) -> Option<Arc<dyn Tool>> {
        None
    }

    fn names(&self) -> Vec<String> {
        Vec::new()
    }

    fn invoke(
        &self,
        tool: Arc<dyn Tool>,
        args: Value,
        context: ToolContext,
    ) -> BoxFuture<'static, ToolResult> {
        let hooks: Option<Arc<dyn HookRunner>> = self.hooks.runner.clone();
        // Only the hooks are told: a result without a call of the model would break the replay.
        let running = (self.runtime.parts.run_surface_call)(SurfaceCall {
            call: ToolCall {
                id: self.call_id.clone(),
                name: tool.spec().name.clone(),
                args,
                extra_content: None,
            },
            tool,
            context,
            calls: self.runtime.calls.clone(),
            hooks,
            on_hook: self.hooks.report(),
        });
        Box::pin(async move {
            let error = match running.await {
                Ok(Some(result)) => return result,
                Ok(None) => "Module tool did not return".to_owned(),
                Err(error) => error.message,
            };
            ToolResult {
                ok: false,
                error: Some(error),
                ..ToolResult::default()
            }
        })
    }
}
