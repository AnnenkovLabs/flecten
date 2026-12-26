//! What the calls of a run work with and what they give back.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::{ToolCall, ToolResult};
use fl_ports::{
    EventSink, HookRunner, ModelProvider, RegistryMaker, ToolCalls, ToolContext, ToolRegistry,
    ToolSource,
};

use crate::path_locks::PathMutexPool;
use crate::shadow::ShadowVerifier;
use crate::speculative::SpeculativeReadDispatcher;

/// Ends when the started tool calls are written to the journal.
pub type PersistToolStart = Arc<dyn Fn() -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// The acceptance criteria that `done` still has to wait for.
pub type RemainingCriteria = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// What the calls of a run work with. Cloning is cheap.
#[derive(Clone)]
pub struct ToolExecution {
    pub tools: Arc<dyn ToolRegistry>,
    /// The context of every call; its signal stops the run.
    pub context: ToolContext,
    pub emit: EventSink,
    /// Makes the registry for the one tool of a call inside a call.
    pub nested: RegistryMaker,
    /// Lets the work in progress end and starts nothing new.
    pub stop_signal: Option<Abort>,
    pub hooks: Option<Arc<dyn HookRunner>>,
    /// The running calls, so that the user can cancel one.
    pub calls: Option<ToolCalls>,
    /// Awaited before each call runs, so that the journal knows of every effect.
    pub persist_tool_start: Option<PersistToolStart>,
    pub parallel_tools: bool,
    pub remaining_criteria: Option<RemainingCriteria>,
    /// The provider of the chat: its protection covers the calls, and it reviews permissions.
    pub provider: Option<Arc<dyn ModelProvider>>,
    /// The words of the user this run follows; `None` once something else has authority.
    pub user_source: Option<String>,
    /// 12 seconds when absent.
    pub permission_review_timeout: Option<Duration>,
    pub speculative: Option<Arc<SpeculativeReadDispatcher>>,
    /// The ids of the calls that were repaired before they came here.
    pub repaired: Vec<String>,
    pub shadow_verifier: Option<Arc<ShadowVerifier>>,
    /// Shared by the calls inside one call.
    pub(super) locks: Option<Arc<PathMutexPool>>,
}

impl ToolExecution {
    /// Calls that run one by one, without hooks or a review.
    pub fn new(
        tools: Arc<dyn ToolRegistry>,
        context: ToolContext,
        nested: RegistryMaker,
        emit: EventSink,
    ) -> Self {
        Self {
            tools,
            context,
            emit,
            nested,
            stop_signal: None,
            hooks: None,
            calls: None,
            persist_tool_start: None,
            parallel_tools: false,
            remaining_criteria: None,
            provider: None,
            user_source: None,
            permission_review_timeout: None,
            speculative: None,
            repaired: Vec::new(),
            shadow_verifier: None,
            locks: None,
        }
    }

    /// Whether the run was cancelled or asked to stop.
    pub(crate) fn is_stopped(&self) -> bool {
        self.context.signal.is_aborted() || self.wants_stop()
    }

    pub(super) fn wants_stop(&self) -> bool {
        self.stop_signal.as_ref().is_some_and(Abort::is_aborted)
    }
}

/// What came of one call.
#[derive(Debug, Clone, PartialEq)]
pub struct FinishedCall {
    pub result: ToolResult,
    /// The arguments were refused before anything ran, so the call may be asked for again.
    pub rejected_input: bool,
}

/// The results in the order of the calls.
#[derive(Default)]
pub struct ToolBatch {
    /// Shorter than the calls only when `failure` is set.
    pub results: Vec<FinishedCall>,
    /// The journal could not be written. The run has to end; no other call was started.
    pub failure: Option<Error>,
}

/// The context of the calls of a run, with the protection of its provider and the boundary in
/// force now.
pub(crate) fn call_context(execution: &ToolExecution) -> ToolContext {
    let mut context = execution.context.clone();
    context.boundary = context.current_boundary();
    if context.permission_intent.is_none() {
        let source = execution.user_source.clone();
        context.permission_intent = Some(Arc::new(move || source.clone()));
    }
    let protection = execution.provider.as_ref().and_then(|one| one.protection());
    if let Some(protection) = protection {
        context.provider_protection = Some(protection.clone());
    }
    if let Some(protection) = &context.provider_protection {
        Arc::make_mut(&mut context.secrets).extend(protection.vault().values());
    }
    context
}

/// Puts secrets back in place of their tags. Fails for a tag that is not ours, and for a secret
/// that is not safe in the arguments of this tool.
pub(crate) fn restore_secrets(
    tools: &dyn ToolRegistry,
    mut call: ToolCall,
    context: &ToolContext,
) -> Result<ToolCall> {
    if let Some(protection) = &context.provider_protection {
        let name = tools.canonical_name(&call.name);
        let is_native = tools.source(&name) == ToolSource::Builtin;
        let kind = if is_native { &name } else { "external" };
        call.args = protection.try_restore_arguments(kind, call.args)?;
    }
    Ok(call)
}
