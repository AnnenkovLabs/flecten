//! Runs the check of the project after an edit, before the model asks for it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, hash, task};
use fl_events::hooks::HookName;
use fl_events::{ToolCall, ToolResult};
use fl_ports::{ToolContext, ToolRegistry};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::execute::{ToolExecution, call_context};
use crate::external::with_open_folders;
use crate::results::data_fields;
use crate::speculative::is_free;

/// How long a check may run while nobody asked for it.
const LIMIT: Duration = Duration::from_secs(30);

fn normalize(command: &str) -> String {
    let words = command.split(' ').map(str::trim);
    words
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a hook has to see every command, so none may run on its own.
fn is_watched(execution: &ToolExecution) -> bool {
    let hooks = execution.hooks.as_ref();
    hooks.is_some_and(|hooks| hooks.has(HookName::PreToolUse) || hooks.has(HookName::Permission))
}

fn check_call(command: &str) -> ToolCall {
    ToolCall {
        id: hash::new_id("shadow"),
        name: "bash".into(),
        args: json!({ "command": command }),
        extra_content: None,
    }
}

/// Runs `command` through the `bash` tool of the session, to its end. `None` when it took longer
/// than `limit`, was stopped, or could not run without a question or a hook.
pub fn run_check(
    execution: &ToolExecution,
    command: &str,
    limit: Duration,
) -> BoxFuture<'static, Option<ToolResult>> {
    let is_allowed = !is_watched(execution) && !execution.is_stopped();
    let mut context = call_context(execution);
    context.signal = context.signal.child();
    let (tools, call) = (execution.tools.clone(), check_call(command));
    Box::pin(async move {
        let signal = context.signal.clone();
        if !is_allowed {
            return None;
        }
        let result = tokio::time::timeout(limit, run(&*tools, call, context)).await;
        signal.cancel();
        result.ok().flatten()
    })
}

/// A check that runs. Dropping it stops the command.
struct Check {
    signal: Abort,
    /// Set when a call waits for the check, which then has the time of an ordinary command.
    is_wanted: Arc<AtomicBool>,
    outcome: oneshot::Receiver<Option<ToolResult>>,
}

impl Drop for Check {
    fn drop(&mut self) {
        self.signal.cancel();
    }
}

/// Starts the detected test or check command after each change of a file. The next equal `bash`
/// call takes the result; a newer change makes it worthless.
///
/// The command runs through the `bash` tool of the session, in its sandbox, and only where the same
/// call would need no question and no hook.
pub struct ShadowVerifier {
    execution: ToolExecution,
    command: String,
    check: Mutex<Option<Check>>,
}

impl ShadowVerifier {
    /// `command` is the fast check of the project. Call `dispose` at the end of the run.
    pub fn new(execution: &ToolExecution, command: &str) -> Arc<Self> {
        let mut execution = execution.clone();
        execution.shadow_verifier = None;
        execution.speculative = None;
        Arc::new(Self {
            execution,
            command: command.to_owned(),
            check: Mutex::default(),
        })
    }

    /// Stops the check of the state before and starts one of the files as they are now.
    pub fn on_mutation(&self) {
        let execution = &self.execution;
        let next = (!is_watched(execution) && !execution.is_stopped()).then(|| self.start());
        // Outside of the lock: the check before stops when it is dropped.
        let before = std::mem::replace(&mut *self.active(), next);
        drop(before);
    }

    fn start(&self) -> Check {
        let signal = self.execution.context.signal.child();
        let mut context = call_context(&self.execution);
        context.signal = signal.clone();
        // The call that takes the result has its own place in the history of changes.
        context.shell_checkpoints = None;
        let call = check_call(&self.command);
        let is_wanted = Arc::new(AtomicBool::new(false));
        let (send, outcome) = oneshot::channel();
        let (tools, wanted) = (self.execution.tools.clone(), is_wanted.clone());
        task::spawn(
            "shadow check",
            Box::pin(async move {
                let limit = async {
                    tokio::time::sleep(LIMIT).await;
                    if wanted.load(Ordering::Relaxed) {
                        std::future::pending::<()>().await;
                    }
                };
                let result = tokio::select! {
                    result = run(&*tools, call, context) => result,
                    () = limit => None,
                };
                let _ = send.send(result);
            }),
        );
        Check {
            signal,
            is_wanted,
            outcome,
        }
    }

    /// The result for a `bash` call that runs the same command and nothing else; `None` when the
    /// call has to run itself.
    pub(crate) async fn try_consume(&self, args: &Value, signal: &Abort) -> Option<ToolResult> {
        let command = args.get("command")?.as_str()?;
        let changes_nothing = |(name, value): (&String, &Value)| match name.as_str() {
            "command" | "why" | "verification" | "timeoutMs" => true,
            "op" => value == "run",
            _ => matches!(value, Value::Null | Value::Bool(false)),
        };
        if normalize(command) != normalize(&self.command)
            || !args.as_object()?.iter().all(changes_nothing)
        {
            return None;
        }
        let mut check = self.active().take()?;
        check.is_wanted.store(true, Ordering::Relaxed);
        tokio::select! {
            biased;
            result = &mut check.outcome => result.ok().flatten(),
            _ = signal.cancelled() => None,
        }
    }

    /// Stops the check that runs.
    pub fn dispose(&self) {
        let check = self.active().take();
        drop(check);
    }

    fn active(&self) -> MutexGuard<'_, Option<Check>> {
        self.check.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for ShadowVerifier {
    fn drop(&mut self) {
        self.dispose();
    }
}

async fn run(tools: &dyn ToolRegistry, call: ToolCall, context: ToolContext) -> Option<ToolResult> {
    let context = with_open_folders(&context);
    let prepared = tools.prepare(&call).ok()?;
    if !is_free(&prepared.call, &prepared.tool, &context).await {
        return None;
    }
    let mut result = tools.run(prepared, context).await;
    // Only a command that ran to its end says something about the files.
    let mut data = data_fields(result.data.take());
    let has_ended = data.get("exitCode").is_some_and(Value::is_number)
        && ["timedOut", "aborted"]
            .iter()
            .all(|name| data.get(*name) != Some(&Value::Bool(true)));
    if !has_ended {
        return None;
    }
    data.insert("shadowSpeculative".into(), true.into());
    result.data = Some(data.into());
    Some(result)
}
