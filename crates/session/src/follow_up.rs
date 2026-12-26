//! Which waiting message runs next, and when.

use std::sync::Arc;

use fl_events::RunResult;
use fl_events::RunStopReason;
use fl_events::event::RunRole;
use fl_events::queue::{QueueItemMode, QueueItemState};

use crate::extras::RunExtras;
use crate::failure::failure_event;
use crate::run_start::{RunRequest, start_run};
use crate::runtime::Runtime;
use crate::steering::cancel_sending;

/// Which messages may start a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Next {
    Any,
    Mode(QueueItemMode),
    Item(String),
}

/// What follows a run. Messages the user sent into the run that it never reached go out even when
/// their mode would let them wait.
fn follow_up(
    reason: RunStopReason,
    role: Option<RunRole>,
    summary_wake: bool,
    has_immediate: bool,
) -> Option<Next> {
    let talker = role == Some(RunRole::Talker);
    match reason {
        RunStopReason::MaxTurns if summary_wake => Some(Next::Any),
        RunStopReason::Done | RunStopReason::End => {
            Some(if talker || summary_wake || has_immediate {
                Next::Any
            } else {
                Next::Mode(QueueItemMode::Queue)
            })
        }
        RunStopReason::MaxTurns if talker || has_immediate => {
            Some(Next::Mode(QueueItemMode::Steer))
        }
        _ => None,
    }
}

/// Starts the next message after a run, or shows that the rest waits for the user.
pub(crate) fn settle_queue(
    runtime: &Arc<Runtime>,
    result: &RunResult,
    summary_wake: bool,
    aborted: bool,
) {
    let (immediate, held) = {
        let state = runtime.state();
        let immediate = state
            .queue
            .list()
            .iter()
            .any(|item| item.state == QueueItemState::Pending && item.dispatched_at.is_some());
        (immediate, state.hold_queue)
    };
    let next = follow_up(
        result.stop_reason,
        runtime.options().role,
        summary_wake,
        immediate,
    );
    if let Some(next) = next.filter(|_| !aborted && !held) {
        return start_queued(runtime, &result.session_id, next);
    }
    let cleared = runtime.state().queue.clear_dispatched();
    if cleared {
        drop(runtime.save_queue());
        runtime.publish();
    }
}

/// Runs a waiting message. The session never looks idle in between.
pub(crate) fn start_queued(runtime: &Arc<Runtime>, session_id: &str, next: Next) {
    if runtime.busy() {
        return;
    }
    let item = {
        let mut state = runtime.state();
        if state.hold_queue {
            return;
        }
        let item = match &next {
            Next::Any => state.queue.take_next(None),
            Next::Mode(mode) => state.queue.take_next(Some(*mode)),
            Next::Item(id) => state.queue.take_by_id(id).ok(),
        };
        let Some(item) = item else {
            return;
        };
        state.steering.push(&item);
        item
    };
    drop(runtime.save_queue());
    let request = RunRequest {
        prompt: item.text.clone(),
        reasoning: None,
        session_id: Some(session_id.to_owned()),
        attachments: item.attachments.clone().unwrap_or_default(),
        extras: RunExtras::of_item(&item),
    };
    let session_id = session_id.to_owned();
    start_run(
        runtime,
        request,
        Box::new(move |runtime, result| {
            if let Err(error) = result {
                if cancel_sending(runtime, vec![item.id]) {
                    drop(runtime.save_queue());
                }
                runtime.deliver(failure_event(&session_id, &error));
            }
        }),
    );
}
