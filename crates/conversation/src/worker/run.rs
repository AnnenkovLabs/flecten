//! The execution of the Worker: its state across restarts, and what its end says.

use std::sync::Arc;

use fl_agent_context::PacedClock;
use fl_base::{BoxFuture, utf16};
use fl_events::{Event, EventKind, RunResult, RunStopReason};
use fl_ports::{Pace, PaceMode, RunClock, SessionOptions};
use fl_proto::difficulty::Difficulty;
use fl_proto::reasoning_effort::ReasoningEffort;
use futures_util::future::Shared;

use super::progress::from_worker;

const SUMMARY_LIMIT: usize = 8000;

/// Ends when an execution is over, whoever ended it.
pub(crate) type Settled = Shared<BoxFuture<'static, ()>>;

#[derive(Default)]
pub(crate) struct RunState {
    pub executing: bool,
    /// Reasoning that the user chose for the next task.
    pub pending_reasoning: Option<ReasoningEffort>,
    /// Mode of the chat. Unlike reasoning it stays until the user changes it.
    pub difficulty: Difficulty,
    /// How the last turn of the Worker ended.
    pub last_turn: Option<String>,
    pub clock: Option<Arc<dyn RunClock>>,
    pub result: Option<RunResult>,
    pub settled: Option<Settled>,
    /// Reasoning of the task, kept through a restart.
    pub reasoning: Option<ReasoningEffort>,
    /// The task had its one restart.
    pub restarted: bool,
    /// Tells the execution in force from those that were stopped or replaced.
    epoch: u64,
}

impl RunState {
    /// The mode of the chat from its journal.
    pub fn restore(events: &[Event], result: Option<RunResult>) -> Self {
        let difficulty = events.iter().rev().find_map(|event| {
            let kind = match &event.kind {
                EventKind::WorkerEvent { event } => &event.kind,
                kind => kind,
            };
            match kind {
                EventKind::SessionStarted(started) => started.difficulty,
                _ => None,
            }
        });
        Self {
            difficulty: difficulty.unwrap_or_default(),
            result,
            ..Self::default()
        }
    }

    /// A new task gets a new clock and the reasoning the user chose.
    pub fn set_pace(&mut self, pace: Pace, options: &SessionOptions) {
        let clock = PacedClock::new(pace, options.budgets.max_wall_clock_ms);
        let chosen = self.pending_reasoning.take();
        self.reasoning = if clock.mode() == PaceMode::Sprint {
            let levels = options.reasoning_levels.as_ref();
            clock.effort(
                chosen.or(options.reasoning),
                levels.map(|levels| levels.as_slice()),
            )
        } else {
            chosen
        };
        self.clock = Some(Arc::new(clock));
        self.restarted = false;
    }

    /// Starts an execution and gives the number that names it.
    pub fn begin(&mut self) -> u64 {
        self.result = None;
        self.last_turn = None;
        self.executing = true;
        self.epoch += 1;
        self.epoch
    }

    /// The execution in force no longer counts.
    pub fn supersede(&mut self) -> u64 {
        self.epoch += 1;
        self.epoch
    }

    pub fn is_current(&self, epoch: u64) -> bool {
        self.epoch == epoch
    }
}

/// Whether a run that ended by itself did not reach its goal.
pub(crate) fn is_failure(last_turn: &str) -> bool {
    matches!(
        last_turn,
        "page_blocked"
            | "goal_blocked"
            | "goal_no_progress"
            | "repetition_loop"
            | "completion_deferred"
            | "completion_missing"
    )
}

/// The Worker came to an end of its own.
pub(crate) fn is_finished(result: &RunResult) -> bool {
    matches!(result.stop_reason, RunStopReason::Done | RunStopReason::End)
}

/// The result as the Talker reads it.
pub(crate) fn result_notice(
    result: &RunResult,
    acceptance: &str,
    partial: Option<&str>,
    worker_id: &str,
) -> String {
    let summary = utf16::head(&result.summary, SUMMARY_LIMIT);
    let parts = [partial.unwrap_or_default(), summary];
    let body = parts.map(str::to_owned).into_iter();
    let body: Vec<String> = body.filter(|part| !part.is_empty()).collect();
    format!(
        "Worker status: {}\n\n{acceptance}\n\n{}",
        result.stop_reason.as_str(),
        from_worker(&body.join("\n\n"), worker_id)
    )
}

/// What the chat shows when the work stopped and the Talker is not asked. The user knows of an error
/// already, so an error without a partial result needs no words.
pub(crate) fn halt_text(result: &RunResult, partial: Option<&str>) -> String {
    match partial {
        Some(partial) => format!(
            "{partial}\n\nPartial result. Execution stopped: {}.\n{}",
            result.stop_reason.as_str(),
            result.summary
        ),
        None if result.stop_reason == RunStopReason::Error => String::new(),
        None => result.summary.clone(),
    }
}

/// The last result of the Worker in a journal, and whether the program ended before he did.
pub(crate) fn restored_result(events: &[Event], accepted: bool) -> (Option<RunResult>, bool) {
    let mut result = None;
    let mut interrupted = false;
    for event in events {
        let EventKind::WorkerEvent { event } = &event.kind else {
            continue;
        };
        match &event.kind {
            EventKind::SessionFinished { result: last } => {
                result = Some((**last).clone());
                interrupted = false;
            }
            EventKind::SessionStarted(_) | EventKind::RunInterrupted { .. } => interrupted = true,
            _ => {}
        }
    }
    if let Some(result) = &mut result {
        result.pass &= accepted;
    }
    (result, interrupted)
}
