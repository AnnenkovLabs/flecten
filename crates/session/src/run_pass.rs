//! The passes of the agent loop in one run: one, or as many as the fresh look asks for.

use std::sync::Arc;

use fl_agent_context::ResumedRun;
use fl_base::Result;
use fl_delegation::fresh_look::{FreshLookRun, RunPass, run_until_agreed};
use fl_ports::LoopResult;
use fl_proto::difficulty::Difficulty;

use crate::parts::{AgentRun, RunAgent};
use crate::runtime::lock;

/// Runs the loop. In Persistent somebody without the history checks a finished result, and the work
/// goes on while they find more to do.
pub(crate) async fn run_agent_until_agreed(
    run_agent: &RunAgent,
    agent: AgentRun,
) -> Result<LoopResult> {
    let look = agent
        .options
        .fresh_look
        .clone()
        .filter(|_| agent.options.difficulty == Some(Difficulty::Persistent));
    let run_agent = run_agent.clone();
    // A pass that panics is a failed run, not a chat that hangs.
    let run: Arc<dyn Fn(AgentRun) -> _ + Send + Sync> =
        Arc::new(move |agent| fl_base::task::detached("agent loop", run_agent(agent)));
    let Some(look) = look else {
        return run(agent).await;
    };
    let base = agent.options.base.clone();
    let budget_exhausted = agent.options.budget_exhausted.clone();
    let goal = agent.goal.clone();
    let run_pass: RunPass = Arc::new(move |emit, finished: Option<LoopResult>| {
        let mut next = agent.clone();
        next.options.base.emit = emit;
        if let Some(finished) = finished {
            next.options.resume = Some(ResumedRun {
                turns: finished.turns,
                usage: finished.usage,
            });
            let known = next.options.history.len();
            for message in finished.messages.into_iter().skip(known) {
                next.options.history.push(message);
            }
        }
        run(next)
    });
    run_until_agreed(FreshLookRun {
        run_pass,
        wants_look: Arc::new(move || {
            let look = look();
            Box::pin(async move { look.await.unwrap_or(false) })
        }),
        budget_exhausted,
        reopen_goal: Some(Arc::new(move || lock(&goal).reopen())),
        tool_context: base.tool_context,
        emit: base.emit,
        signal: base.signal,
        stop_signal: base.stop_signal,
    })
    .await
}
