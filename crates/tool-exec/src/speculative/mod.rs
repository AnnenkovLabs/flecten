//! Starts reads while the model still writes its answer.

mod reads;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{Abort, task};
use fl_events::approval::PermissionPolicy;
use fl_events::hooks::HookName;
use fl_events::{ToolCall, ToolResult};
use fl_ports::{ToolContext, ToolRegistry, ToolSource};
use tokio::sync::oneshot;

use crate::execute::{ToolExecution, call_context, changes_files, restore_secrets};
use crate::external::external_directories;
use crate::recheck::recheck;
use crate::request::permission_request;
use reads::TentativeReads;

/// A read that ran, and the permission rules it ran under.
struct Outcome {
    result: ToolResult,
    revision: Option<String>,
}

/// A read that was started. Dropping it stops the read and takes its marks back.
struct Entry {
    signal: Abort,
    reads: Arc<TentativeReads>,
    outcome: oneshot::Receiver<Option<Outcome>>,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.signal.cancel();
        self.reads.discard();
    }
}

/// The reads of one answer that started before it ended. Only calls that need no question run
/// early; everything else about them happens when their turn comes.
pub struct SpeculativeReadDispatcher {
    execution: ToolExecution,
    /// `None` after everything was cancelled.
    entries: Mutex<Option<HashMap<String, Entry>>>,
    /// A call of this answer changes files: what comes after it is read in its turn.
    has_changes: AtomicBool,
}

impl SpeculativeReadDispatcher {
    /// `None` where calls run one by one, a hook may change them, or the run stops.
    pub fn create(execution: &ToolExecution) -> Option<Arc<Self>> {
        let hooks = execution.hooks.as_ref();
        if !execution.parallel_tools
            || hooks.is_some_and(|hooks| hooks.has(HookName::PreToolUse))
            || execution.is_stopped()
        {
            return None;
        }
        Some(Arc::new(Self {
            execution: execution.clone(),
            entries: Mutex::new(Some(HashMap::new())),
            has_changes: AtomicBool::new(false),
        }))
    }

    /// Starts a call that just arrived if it is a plain read.
    pub fn dispatch(&self, call: &ToolCall) {
        let execution = &self.execution;
        let tool = execution.tools.canonical_name(&call.name);
        let inbox = execution.context.child_inbox.as_ref();
        if execution
            .tools
            .prepare(call)
            .is_ok_and(|ready| changes_files(&ready))
        {
            self.has_changes.store(true, Ordering::Relaxed);
        }
        if self.has_changes.load(Ordering::Relaxed)
            || !matches!(tool.as_str(), "read" | "media_read" | "grep" | "glob")
            || execution.tools.source(&tool) != ToolSource::Builtin
            || inbox.is_some_and(|inbox| inbox.paused())
            || execution.is_stopped()
        {
            return;
        }
        let mut entries = self.entries();
        let Some(entries) = entries.as_mut().filter(|open| !open.contains_key(&call.id)) else {
            return;
        };
        let signals: Vec<Abort> = std::iter::once(&execution.context.signal)
            .chain(&execution.stop_signal)
            .cloned()
            .collect();
        let signal = Abort::any(&signals);
        let reads = Arc::new(TentativeReads::new(execution.context.reads.clone()));
        let mut context = call_context(execution);
        context.signal = signal.clone();
        context.reads = reads.clone();
        let (tools, call) = (execution.tools.clone(), call.clone());
        let id = call.id.clone();
        let (send, outcome) = oneshot::channel();
        task::spawn(
            "speculative read",
            Box::pin(async move {
                let _ = send.send(run(&*tools, call, context).await);
            }),
        );
        let entry = Entry {
            signal,
            reads,
            outcome,
        };
        entries.insert(id, entry);
    }

    /// The result of a call that ran early under the same rules; `None` when it has to run now.
    pub(crate) async fn consume(
        &self,
        call_id: &str,
        revision: Option<&str>,
        signal: &Abort,
    ) -> Option<ToolResult> {
        let mut entry = self.entries().as_mut()?.remove(call_id)?;
        let outcome = tokio::select! {
            biased;
            outcome = &mut entry.outcome => outcome.ok().flatten()?,
            _ = signal.cancelled() => return None,
        };
        if outcome.revision.as_deref() != revision {
            return None;
        }
        entry.reads.keep();
        Some(outcome.result)
    }

    /// Stops one call, as when its arguments were cut off.
    pub fn cancel(&self, call_id: &str) {
        let entry = self
            .entries()
            .as_mut()
            .and_then(|entries| entries.remove(call_id));
        drop(entry);
    }

    /// Stops every call that was not used. No other one starts after this.
    pub fn cancel_all(&self) {
        let entries = self.entries().take();
        drop(entries);
    }

    fn entries(&self) -> MutexGuard<'_, Option<HashMap<String, Entry>>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Runs a call that is allowed without a question; `None` for any other.
async fn run(tools: &dyn ToolRegistry, call: ToolCall, context: ToolContext) -> Option<Outcome> {
    let call = restore_secrets(tools, call, &context).ok()?;
    let prepared = tools.prepare(&call).ok()?;
    let pages = context.context_pages.as_ref();
    let waits = pages.and_then(|pages| pages.guard(std::slice::from_ref(&prepared.call)));
    if waits.is_some() {
        return None;
    }
    if !is_free(&prepared.call, &prepared.tool, &context).await {
        return None;
    }
    let revision = context.permissions.as_ref().map(|engine| engine.revision());
    context.signal.check().ok()?;
    let result = tools.run(prepared, context).await;
    Some(Outcome { result, revision })
}

/// Whether the rules let a call run now without asking anybody.
pub(crate) async fn is_free(
    call: &ToolCall,
    tool: &Arc<dyn fl_ports::Tool>,
    context: &ToolContext,
) -> bool {
    let request = match permission_request(call, &**tool, context).await {
        Ok(Some(request)) => request,
        Ok(None) => return true,
        Err(_) => return false,
    };
    let is_local = external_directories(&request, context).is_ok_and(|open| open.is_empty());
    if !is_local || request.human_only || recheck(Some(&request), context).await.is_some() {
        return false;
    }
    context.permissions.as_ref().is_none_or(|engine| {
        let decision = engine.check(&request);
        match decision.policy {
            PermissionPolicy::Allow => true,
            PermissionPolicy::Auto => !decision.review,
            _ => false,
        }
    })
}
