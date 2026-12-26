//! Persistent work: a run goes on while a fresh look at its result finds more to do.

use std::sync::{Arc, Mutex, PoisonError};

use fl_base::strings::fill;
use fl_base::{Abort, BoxFuture, Result, prompt};
use fl_events::EventKind;
use fl_ports::{
    EventSink, LoopResult, LoopStop, RuntimeText, ToolContext, codes, push_synthetic_notice,
};
use fl_proto::fresh_look::{Opinion, Verdict};

use super::review::{Exchange, review_material, take_fresh_look};
use super::trace::WorkTrace;

/// Runs the agent loop once. The sink replaces that of the run. Without a result it starts with the
/// prompt; with one it goes on from there, and the messages in it end with a new notice.
pub type RunPass = Arc<
    dyn Fn(EventSink, Option<LoopResult>) -> BoxFuture<'static, Result<LoopResult>> + Send + Sync,
>;

/// A run whose result somebody else looks at.
#[derive(Clone)]
pub struct FreshLookRun {
    pub run_pass: RunPass,
    /// Whether this chat wants the look at all; asked when a result is there.
    pub wants_look: Arc<dyn Fn() -> BoxFuture<'static, bool> + Send + Sync>,
    /// Why there is no budget for a look.
    pub budget_exhausted: Option<RuntimeText>,
    /// Opens the goal of the run again after an objection.
    pub reopen_goal: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The context of the tools of the run, with its subagents and their runner.
    pub tool_context: ToolContext,
    pub emit: EventSink,
    pub signal: Abort,
    pub stop_signal: Option<Abort>,
}

/// "Finished" is a claim, and someone without the history checks it. The run goes on while a
/// disagreement leads to new work. There is no limit of rounds: time and budget belong to the
/// user, and an author that only repeats itself ends the run with both positions reported.
pub fn run_until_agreed(run: FreshLookRun) -> BoxFuture<'static, Result<LoopResult>> {
    Box::pin(until_agreed(run))
}

async fn until_agreed(run: FreshLookRun) -> Result<LoopResult> {
    let trace = Arc::new(Mutex::new(WorkTrace::default()));
    let traced = || trace.lock().unwrap_or_else(PoisonError::into_inner);
    let watched: EventSink = {
        let (trace, emit) = (trace.clone(), run.emit.clone());
        Arc::new(move |event| {
            trace
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .observe(&event);
            emit(event);
        })
    };
    let mut signals = vec![run.signal.clone()];
    signals.extend(run.stop_signal.clone());
    let signal = Abort::any(&signals);
    let mut earlier: Vec<Exchange> = Vec::new();
    let mut result = (run.run_pass)(watched.clone(), None).await?;
    while matches!(result.stop_reason, LoopStop::Done | LoopStop::End) {
        if run.is_stopped() {
            return Ok(LoopResult {
                stop_reason: LoopStop::Stopped,
                ..result
            });
        }
        let report = if result.summary.is_empty() {
            &result.last_text
        } else {
            &result.summary
        };
        if let Some(last) = earlier.last_mut() {
            if !traced().worked() {
                let note = prompt!("fresh-look/open.md", trim);
                return Ok(with_note(result, &note, &last.objection));
            }
            last.answer.clone_from(report);
        }
        if !(run.wants_look)().await {
            return Ok(result);
        }
        let limit = run.budget_exhausted.as_ref().and_then(|limit| limit());
        let opinion = match limit {
            Some(limit) => Err(limit),
            None => {
                let material = review_material(&result.messages, report, &traced(), &earlier);
                take_fresh_look(material, &run.tool_context, &signal).await
            }
        };
        if run.is_stopped() {
            return Ok(LoopResult {
                stop_reason: LoopStop::Stopped,
                ..result
            });
        }
        let objection = match opinion {
            Err(reason) => {
                let note = prompt!("fresh-look/skipped.md", trim);
                return Ok(with_note(result, &note, &reason));
            }
            Ok(Opinion {
                verdict: Verdict::Agree,
                ..
            }) => return Ok(result),
            Ok(Opinion { reason, .. }) => reason,
        };
        traced().expect_answer();
        if let Some(reopen) = &run.reopen_goal {
            reopen();
        }
        (run.emit)(EventKind::TurnFinished {
            turn: result.turns.into(),
            reason: "critic_repair".to_owned(),
        });
        let notice = prompt!("fresh-look/disagrees.md", trim);
        let notice = fill(&notice, &[("reason", &objection)]);
        push_synthetic_notice(&mut result.messages, &notice, &run.emit);
        earlier.push(Exchange {
            objection,
            answer: String::new(),
        });
        result = (run.run_pass)(watched.clone(), Some(result)).await?;
    }
    Ok(result)
}

impl FreshLookRun {
    /// The person stopped the run. The end of its budget is not a stop: the result stays finished.
    fn is_stopped(&self) -> bool {
        self.stop_signal.as_ref().is_some_and(Abort::is_aborted)
            || self
                .signal
                .reason()
                .is_some_and(|reason| reason.code != codes::BUDGET)
    }
}

fn with_note(result: LoopResult, template: &str, reason: &str) -> LoopResult {
    let note = fill(template, &[("reason", reason)]);
    let summary = if result.summary.is_empty() {
        note.into_owned()
    } else {
        format!("{}\n\n{note}", result.summary)
    };
    LoopResult { summary, ..result }
}
