//! `context.compact`: at once in an idle chat, before the next step of the model in a busy one, and
//! right after a run that had no next step.

use std::sync::Arc;

use fl_agent_context::{ChatHistory, CompactionRequest};
use fl_base::{BoxFuture, Result};
use fl_events::event::UsagePurpose;
use fl_events::{Event, EventKind, LoopEvent};
use fl_ports::EventSink;
use fl_proto::compaction::{CompactAction, CompactionReason};
use serde_json::{Map, Value, json};

use crate::active_run::price_of;
use crate::compaction::{IdleEnd, is_compactable};
use crate::idle_compaction::{After, Idle, compact_idle};
use crate::runtime::Runtime;

/// Tells the events of a compaction outside a run and charges the task for its requests.
fn sink(runtime: &Arc<Runtime>, session_id: &str) -> EventSink {
    let (runtime, session_id) = (Arc::downgrade(runtime), session_id.to_owned());
    Arc::new(move |event: LoopEvent| {
        let Some(runtime) = runtime.upgrade() else {
            return;
        };
        let options = runtime.options();
        let counted = options.task_budget.as_ref().filter(|budget| match &event {
            EventKind::Usage {
                usage,
                purpose,
                provider,
                model,
                ..
            } => {
                let translation = options
                    .language
                    .as_ref()
                    .filter(|_| *purpose == Some(UsagePurpose::Translation));
                let price = match translation {
                    Some(language) => language.price.clone(),
                    None => price_of(&options, provider, model),
                };
                budget.add(usage, Some(&price));
                true
            }
            EventKind::UsageUnavailable { .. } => {
                budget.unavailable();
                true
            }
            _ => false,
        });
        let budget = counted.map(|budget| Box::new(budget.view()));
        runtime.emit(Event::new(&session_id, event));
        if let Some(budget) = budget {
            runtime.emit(Event::new(&session_id, EventKind::TaskBudget { budget }));
        }
    })
}

/// Answers `context.compact`.
pub(crate) fn compact_command(
    runtime: &Arc<Runtime>,
    focus: Option<String>,
    action: Option<CompactAction>,
) -> BoxFuture<'static, Result<Value>> {
    let cancelled = (action == Some(CompactAction::Cancel)).then(|| runtime.compaction.cancel());
    let runtime = runtime.clone();
    Box::pin(async move {
        if let Some(cancelled) = cancelled {
            return Ok(json!({ "cancelled": cancelled }));
        }
        // A chat reopened from disk has no history in memory until something asks for it.
        let history = if runtime.busy() {
            runtime.state().history.clone()
        } else {
            runtime.load_history().await?
        };
        let check = action == Some(CompactAction::Check);
        let decide = runtime.step(move |runtime| decide(runtime, history, focus, check));
        match decide.await? {
            Decision::Reply(reply) => Ok(reply),
            Decision::Wait(end, history) => {
                let outcome = end.await;
                let mut reply = Map::new();
                reply.insert("compacted".to_owned(), outcome.compacted.into());
                if let Some(reason) = outcome.reason {
                    reply.insert("reason".to_owned(), reason.as_str().into());
                }
                put_context(&mut reply, &runtime, &history);
                Ok(reply.into())
            }
        }
    })
}

enum Decision {
    Reply(Value),
    Wait(IdleEnd, ChatHistory),
}

fn put_context(reply: &mut Map<String, Value>, runtime: &Runtime, history: &ChatHistory) {
    let session_id = runtime.state().session_id.clone();
    let reading = runtime
        .compaction
        .reading(&runtime.options(), session_id.as_deref(), history);
    if let Some(reading) = reading {
        reply.insert("context".to_owned(), json!(reading));
    }
}

fn decide(
    runtime: &Arc<Runtime>,
    history: ChatHistory,
    focus: Option<String>,
    check: bool,
) -> Decision {
    if !check && runtime.compaction.running() {
        return Decision::Reply(json!({ "compacted": false, "running": true }));
    }
    let (session_id, active) = {
        let state = runtime.state();
        (state.session_id.clone(), state.active.is_some())
    };
    let short = !active && !is_compactable(&runtime.options(), &history);
    if check {
        let mut reply = Map::new();
        reply.insert("compactable".to_owned(), (!short).into());
        put_context(&mut reply, runtime, &history);
        return Decision::Reply(reply.into());
    }
    let busy = runtime.busy();
    let session_id = match session_id {
        Some(session_id) if busy || !history.is_empty() => session_id,
        _ => return Decision::Reply(json!({ "compacted": false })),
    };
    if short && !busy {
        let reason = CompactionReason::NothingToCompact.as_str();
        return Decision::Reply(json!({ "compacted": false, "reason": reason }));
    }
    if busy {
        runtime
            .compaction
            .schedule(focus, sink(runtime, &session_id));
        return Decision::Reply(json!({ "scheduled": true }));
    }
    let request = CompactionRequest {
        focus,
        ..CompactionRequest::default()
    };
    let idle = Idle {
        tell: sink(runtime, &session_id),
        session_id,
        history: history.clone(),
        request,
    };
    let end = compact_idle(runtime, idle, Box::new(|_| {}));
    Decision::Wait(end, history)
}

/// Carries out a request that found no next step of the model in the run that just ended, and then
/// calls `after`. A stopped run drops the request instead.
pub(crate) fn compact_after_run(
    runtime: &Arc<Runtime>,
    session_id: &str,
    stopped: bool,
    after: After,
) {
    if stopped {
        runtime.compaction.cancel();
    }
    let Some(request) = runtime.compaction.take() else {
        return after(runtime);
    };
    let idle = Idle {
        tell: sink(runtime, session_id),
        session_id: session_id.to_owned(),
        history: runtime.state().history.clone(),
        request,
    };
    drop(compact_idle(runtime, idle, after));
}
