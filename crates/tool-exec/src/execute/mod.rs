//! Runs the calls of one answer with permissions, hooks and locks.

mod call;
mod nested;
mod options;
mod perform;
mod prepare;

use std::mem;
use std::sync::Arc;

use fl_base::BoxFuture;
use fl_events::hooks::{BatchedTool, HookInput, HookName, ToolBatchHookPayload};
use fl_events::{EventKind, ToolCall, ToolResult};
use fl_ports::{EventSink, PreparedCall, ToolContext, ToolSource};
use futures_util::future::join_all;
use serde_json::Value;

use crate::authorize::Gate;
use crate::hooks::Hooks;
use crate::path_locks::PathMutexPool;
use crate::paths::text;
use crate::results::{denied, failed, stopped};
use crate::review::Reviewer;

pub use options::{FinishedCall, PersistToolStart, RemainingCriteria, ToolBatch, ToolExecution};
pub(crate) use options::{call_context, restore_secrets};

/// Runs the calls of one answer. Reads and changes of different files run at the same time; a call
/// that can change anything runs alone, and a read waits for the changes sent before it. Every call
/// that starts ends with a result.
pub fn execute_calls(
    calls: Vec<ToolCall>,
    execution: ToolExecution,
) -> BoxFuture<'static, ToolBatch> {
    Box::pin(async move {
        let speculative = execution.speculative.clone();
        let inputs: Vec<_> = calls
            .iter()
            .map(|call| execution.tools.prepare(call))
            .collect();
        let tools = execution.tools.clone();
        let batch = run_batch(calls, &inputs, execution).await;
        if let Some(speculative) = speculative {
            speculative.cancel_all();
        }
        // After the batch: a tool that a refused call loads must not change the calls beside it.
        for refused in inputs.iter().filter_map(|input| input.as_ref().err()) {
            tools.load_refused(refused);
        }
        batch
    })
}

type Input = std::result::Result<PreparedCall, Box<ToolResult>>;

/// Whether a call may change what a call sent after it reads. `context` changes no files.
pub(crate) fn changes_files(prepared: &PreparedCall) -> bool {
    prepared.call.name != "context" && prepared.tool.spec().mutating
}

async fn run_batch(calls: Vec<ToolCall>, inputs: &[Input], execution: ToolExecution) -> ToolBatch {
    let named = |call: &ToolCall| ToolCall {
        name: execution.tools.canonical_name(&call.name),
        ..call.clone()
    };
    // What the user sees: the repaired arguments, still without secrets.
    let shown: Vec<ToolCall> = calls
        .iter()
        .zip(inputs)
        .map(|(call, input)| named(input.as_ref().map_or(call, |ready| &ready.call)))
        .collect();
    let pages = execution.context.context_pages.as_ref();
    if let Some(reason) = pages.and_then(|pages| pages.guard(&shown)) {
        let is_rejected = shown
            .iter()
            .zip(inputs)
            .any(|(call, input)| input.is_err() && call.name == "context");
        return refuse_all(&shown, &failed(reason), is_rejected, &execution.emit);
    }
    let executor = Executor::new(execution, &shown);
    if let Some(refusal) = executor.ask_batch_hooks(&shown, inputs).await {
        return refuse_all(&shown, &refusal, false, &executor.execution.emit);
    }
    let repaired = &executor.execution.repaired;
    let calls = calls
        .into_iter()
        .zip(inputs)
        .zip(shown)
        .map(|((call, input), shown)| match input {
            Ok(ready) => QueuedCall {
                call: ready.call.clone(),
                repaired: ready.repaired || repaired.contains(&call.id),
                shown,
                changes: changes_files(ready),
            },
            Err(_) => QueuedCall {
                call,
                repaired: false,
                shown,
                changes: false,
            },
        })
        .collect();
    executor.run(calls).await
}

/// Ends every call with the same result, without running any.
fn refuse_all(
    shown: &[ToolCall],
    refusal: &ToolResult,
    rejected_input: bool,
    emit: &EventSink,
) -> ToolBatch {
    let results = shown.iter().map(|call| {
        emit(EventKind::ToolStarted { call: call.clone() });
        emit(EventKind::ToolFinished {
            call: call.clone(),
            result: Box::new(refusal.clone()),
        });
        FinishedCall {
            result: refusal.clone(),
            rejected_input,
        }
    });
    ToolBatch {
        results: results.collect(),
        failure: None,
    }
}

/// A call whose turn has not come.
struct QueuedCall {
    call: ToolCall,
    repaired: bool,
    shown: ToolCall,
    changes: bool,
}

/// The parts all calls of a batch share.
struct Executor {
    execution: ToolExecution,
    context: ToolContext,
    gate: Gate,
    locks: Arc<PathMutexPool>,
    /// Nothing but tools that finish the work stands beside `done`.
    done_is_alone: bool,
}

impl Executor {
    fn new(execution: ToolExecution, shown: &[ToolCall]) -> Self {
        let context = call_context(&execution);
        let protection = context.provider_protection.as_ref();
        let gate = Gate {
            hooks: Hooks {
                runner: execution.hooks.clone(),
                vault: protection.map(|protection| protection.vault().clone()),
                emit: execution.emit.clone(),
            },
            reviewer: Reviewer {
                provider: execution.provider.clone(),
                timeout: execution.permission_review_timeout,
                stop_signal: execution.stop_signal.clone(),
            },
            stop_signal: execution.stop_signal.clone(),
            emit: execution.emit.clone(),
        };
        Self {
            context,
            gate,
            locks: execution.locks.clone().unwrap_or_default(),
            done_is_alone: shown
                .iter()
                .all(|call| matches!(call.name.as_str(), "done" | "criterion" | "context")),
            execution,
        }
    }

    /// The result of every call when a hook or the user stopped the batch.
    async fn ask_batch_hooks(&self, shown: &[ToolCall], inputs: &[Input]) -> Option<ToolResult> {
        if self.execution.wants_stop() {
            return Some(stopped());
        }
        let ready = shown.iter().zip(inputs).filter(|(_, input)| input.is_ok());
        let input = HookInput {
            tool_batch: Some(ToolBatchHookPayload {
                tools: ready
                    .map(|(call, _)| BatchedTool {
                        name: call.name.clone(),
                        args: Some(call.args.clone()),
                    })
                    .collect(),
                parallel: self.execution.parallel_tools && shown.len() > 1,
            }),
            ..self.hook_input()
        };
        let signal = &self.context.signal;
        let hooks = &self.gate.hooks;
        let outcome = hooks.run(HookName::ToolBatch, input, signal).await;
        if self.execution.wants_stop() {
            return Some(stopped());
        }
        let reason = outcome.reason;
        outcome
            .blocked
            .then(|| denied(reason.unwrap_or_else(|| "Tool batch denied by hook".into())))
    }

    fn hook_input(&self) -> HookInput {
        HookInput {
            session_id: self.context.session_id.to_string(),
            cwd: text(&self.context.cwd),
            ..HookInput::default()
        }
    }

    /// Whether a call may run beside others. The rest changes what the next calls see.
    fn is_batchable(&self, queued: &QueuedCall) -> bool {
        let name = queued.shown.name.as_str();
        let source = self.execution.tools.source(name);
        !matches!(source, ToolSource::Skill | ToolSource::Module)
            && !matches!(name, "context" | "criterion" | "done")
    }

    async fn run(self, mut calls: Vec<QueuedCall>) -> ToolBatch {
        let mut batch = ToolBatch::default();
        if !self.execution.parallel_tools {
            self.one_by_one(calls, &mut batch).await;
        } else if calls.len() > 1 && calls.iter().all(|call| self.is_batchable(call)) {
            self.together(calls, &mut batch).await;
        } else if calls.len() > 2
            && begins_page(&calls[0])
            && calls[1..].iter().all(|call| self.is_batchable(call))
        {
            let rest = calls.split_off(1);
            self.one_by_one(calls, &mut batch).await;
            if batch.failure.is_some() {
                return batch;
            }
            if batch.results.iter().all(|first| first.result.ok) {
                self.together(rest, &mut batch).await;
            } else {
                let refusal = failed(
                    "Start one small logical page with context begin before using work tools.",
                );
                let rest: Vec<ToolCall> = rest.into_iter().map(|call| call.shown).collect();
                let refused = refuse_all(&rest, &refusal, false, &self.execution.emit);
                batch.results.extend(refused.results);
            }
        } else {
            self.one_by_one(calls, &mut batch).await;
        }
        batch
    }

    async fn one_by_one(&self, calls: Vec<QueuedCall>, batch: &mut ToolBatch) {
        for call in calls {
            let (finished, failure) = self.perform(call).await;
            batch.results.push(finished);
            if failure.is_some() {
                batch.failure = failure;
                return;
            }
        }
    }

    /// Side by side, but from the first change on a read and a change wait for each other, in the
    /// order the model sent them.
    async fn together(&self, calls: Vec<QueuedCall>, batch: &mut ToolBatch) {
        let mut group = Vec::new();
        let (mut has_changed, mut last) = (false, false);
        for call in calls {
            if has_changed && call.changes != last {
                self.at_once(mem::take(&mut group), batch).await;
                if batch.failure.is_some() {
                    return;
                }
            }
            last = call.changes;
            has_changed |= call.changes;
            group.push(call);
        }
        self.at_once(group, batch).await;
    }

    async fn at_once(&self, calls: Vec<QueuedCall>, batch: &mut ToolBatch) {
        for (finished, failure) in join_all(calls.into_iter().map(|call| self.perform(call))).await
        {
            batch.results.push(finished);
            batch.failure = batch.failure.take().or(failure);
        }
    }
}

fn begins_page(queued: &QueuedCall) -> bool {
    let op = queued.call.args.get("op").and_then(Value::as_str);
    queued.shown.name == "context" && op == Some("begin")
}
