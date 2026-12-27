//! A run from its first request to its last event.

use std::sync::Arc;

use fl_base::{Abort, Error, Result};
use fl_events::hooks::{HookInput, HookName};
use fl_events::run_result::BudgetKind;
use fl_events::{Event, EventKind, RunResult, RunStopReason};
use fl_ports::{LoopResult, LoopStop, RunBudget, SessionLanguage, codes};
use fl_prompt::goal::GoalStatus;

use crate::compact_command::compact_after_run;
use crate::failure::failure_event;
use crate::follow_up::settle_queue;
use crate::hooks::SessionHooks;
use crate::run_options::{RunLinks, loop_options};
use crate::run_pass::run_agent_until_agreed;
use crate::run_start::{Run, give_up};
use crate::runtime::{Runtime, lock, with};
use crate::side_models::run_language;

/// Runs the loop, tells the end and starts what follows. The result says what went wrong; it is an
/// error only when the session itself is gone.
pub(crate) async fn run_to_end(runtime: &Arc<Runtime>, run: Run) -> Result<RunResult> {
    let emit = with(&runtime.me, |runtime, event| runtime.emit(event));
    let (options, active) = (run.options.clone(), run.active.clone());
    let hooks = if run.is_summary_wake() {
        SessionHooks::none(&active.session_id, &options.cwd, emit.clone())
    } else {
        SessionHooks::new(
            &runtime.parts.hooks,
            &options.hooks,
            options.modules.clone(),
            &active.session_id,
            &options.cwd,
            emit.clone(),
        )
    };
    let links = RunLinks {
        language: run_language(&runtime.parts.language, &options, &active, &emit),
        emit,
        hooks,
    };
    let result = match pass(runtime, &run, &links).await {
        Ok(result) => result,
        Err(error) => failed(&run, &links, error),
    };
    // A new signal: `sessionEnd` runs after a stopped run too, until the user stops again.
    let closing = active.closing.get_or_init(Abort::new).clone();
    if matches!(result.stop_reason, RunStopReason::Done | RunStopReason::End) {
        links
            .end_hook(HookName::Stop, result.stop_reason, closing.clone())
            .await;
    }
    let summary_wake = run.is_summary_wake();
    drop(run.armed);
    links
        .end_hook(HookName::SessionEnd, result.stop_reason, closing)
        .await;
    let end = runtime.step(move |runtime| {
        finish(runtime, result.clone(), active.is_ending(), summary_wake);
        result
    });
    end.await
}

/// Ends a run whose task panicked, so that the chat can go on.
pub(crate) fn end_broken(runtime: &Arc<Runtime>, error: Error) -> Result<RunResult> {
    let active = runtime.state().active.clone();
    let Some(active) = active else {
        give_up(runtime);
        return Err(error);
    };
    runtime.deliver(failure_event(&active.session_id, &error));
    let result = RunResult {
        session_id: active.session_id.clone(),
        pass: false,
        stop_reason: RunStopReason::Error,
        summary: error.message,
        turns: active.turns(),
        usage: active.usage(),
        budget: Some(active.budget.view()),
    };
    finish(
        runtime,
        result.clone(),
        active.is_ending(),
        active.summary_wake,
    );
    Ok(result)
}

impl RunLinks {
    async fn end_hook(&self, name: HookName, reason: RunStopReason, signal: Abort) {
        let input = HookInput {
            stop_reason: Some(reason.as_str().to_owned()),
            ..HookInput::default()
        };
        self.hooks.run(name, input, signal).await;
    }
}

/// The text of the limit that ended the run, if one did.
fn limit_of(run: &Run) -> Option<String> {
    let budget = &run.active.budget;
    let reason = run.active.controller.reason()?;
    (reason.code == codes::BUDGET)
        .then(|| budget.reason(budget.exhausted().unwrap_or(BudgetKind::WallClock)))
}

fn result_of(run: &Run, stop_reason: RunStopReason, summary: String, turns: u64) -> RunResult {
    RunResult {
        session_id: run.active.session_id.clone(),
        pass: stop_reason == RunStopReason::Done,
        stop_reason,
        summary,
        turns,
        usage: run.active.usage(),
        budget: Some(run.active.budget.view()),
    }
}

async fn pass(runtime: &Arc<Runtime>, run: &Run, links: &RunLinks) -> Result<RunResult> {
    let agent = loop_options(runtime, run, links).await?;
    let LoopResult {
        stop_reason,
        summary,
        turns,
        ..
    } = run_agent_until_agreed(&runtime.parts.run_agent, agent).await?;
    let limit = (stop_reason == LoopStop::Stopped)
        .then(|| limit_of(run))
        .flatten();
    let (stop_reason, summary) = match limit {
        Some(limit) => (RunStopReason::Budget, limit),
        None => {
            let summary = match &links.language {
                Some(language) => shown(&**language, &summary).await?,
                None => summary,
            };
            (ended(stop_reason), summary)
        }
    };
    Ok(result_of(run, stop_reason, summary, turns.into()))
}

async fn shown(language: &dyn SessionLanguage, summary: &str) -> Result<String> {
    language.display(summary).await
}

fn ended(reason: LoopStop) -> RunStopReason {
    match reason {
        LoopStop::Done => RunStopReason::Done,
        LoopStop::End => RunStopReason::End,
        LoopStop::Stopped => RunStopReason::Stopped,
        LoopStop::MaxTurns => RunStopReason::MaxTurns,
        LoopStop::Budget => RunStopReason::Budget,
    }
}

fn failed(run: &Run, links: &RunLinks, error: Error) -> RunResult {
    let stopped = run.active.is_ending();
    if !stopped {
        let mut goal = lock(&run.goal);
        if goal.snapshot().status == GoalStatus::Active {
            goal.mark_blocked(Some(error.message.clone()));
        }
        drop(goal);
        (links.emit)(failure_event(&run.active.session_id, &error));
    }
    let limit = limit_of(run);
    let (stop_reason, summary) = match limit {
        Some(limit) => (RunStopReason::Budget, limit),
        None if stopped => (RunStopReason::Stopped, String::new()),
        None => (RunStopReason::Error, error.message),
    };
    result_of(run, stop_reason, summary, run.active.turns())
}

/// The step after which another run may start. The one that follows from the queue starts in it, so
/// the session never looks idle while messages wait.
fn finish(runtime: &Arc<Runtime>, result: RunResult, aborted: bool, summary_wake: bool) {
    let deferred = {
        let mut state = runtime.state();
        state.active = None;
        std::mem::take(&mut state.deferred)
    };
    runtime.apply(deferred);
    let session_id = result.session_id.clone();
    let told = Box::new(result.clone());
    runtime.deliver(Event::new(
        &session_id,
        EventKind::SessionFinished { result: told },
    ));
    compact_after_run(
        runtime,
        &session_id,
        aborted,
        Box::new(move |runtime| settle_queue(runtime, &result, summary_wake, aborted)),
    );
}
