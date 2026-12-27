//! The end of a session.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Error, codes};

use crate::active_run::stopped;
use crate::kept_terminals;
use crate::runtime::Runtime;

/// How long a closing session waits for the run it stopped.
const CLOSE_TIME: Duration = Duration::from_secs(5);

/// Stops everything, frees what the session holds and writes down the rest. With `hands_over`, open
/// terminals wait for the next handle of the session; tells whether there are any.
pub(crate) async fn dispose(runtime: &Arc<Runtime>, hands_over: bool) -> bool {
    runtime.state().hold_queue = true;
    runtime.compaction.cancel();
    runtime.compaction.settled().await;
    let stop = runtime.step(move |runtime| {
        let (run, task) = {
            let mut state = runtime.state();
            let active = state.active.as_ref().map(|run| run.controller.clone());
            (state.preparing.clone().or(active), state.run_task.take())
        };
        if let Some(run) = run {
            run.abort(stopped());
        }
        // Now, so that the last state of the run lists no job as running. Nobody hears of their end.
        runtime.jobs.dispose();
        let kept = hands_over && !runtime.terminals.list().is_empty();
        (task, kept, (!kept).then(|| runtime.terminals.close_all()))
    });
    let (task, kept, terminals) = stop.await.unwrap_or_default();
    runtime
        .calls
        .abort_all(&Error::new(codes::CANCELLED, "Session closed"));
    runtime.approvals.dispose();
    runtime.questions.dispose();
    let run = async {
        if let Some(task) = task {
            let _ = tokio::time::timeout(CLOSE_TIME, task).await;
        }
    };
    let terminals = async {
        if let Some(closing) = terminals {
            closing.await;
        }
    };
    tokio::join!(terminals, run);
    let options = runtime.options();
    let session_id = runtime.state().session_id.clone();
    // What cannot be closed must not keep the rest open; the journal is told about its own errors.
    if let (Some(modules), Some(session_id)) = (&options.modules, &session_id) {
        let _ = modules.close(session_id).await;
    }
    let last_terminals = async {
        match &session_id {
            Some(id) if kept => kept_terminals::keep(id.clone(), runtime.terminals.clone()),
            // What the run still opened on its way out.
            _ => runtime.terminals.close_all().await,
        }
    };
    let own_diagnostics = async {
        if options.diagnostics.is_none() {
            runtime.diagnostics.dispose().await;
        }
    };
    tokio::join!(runtime.subagents.dispose(), last_terminals, own_diagnostics,);
    let _ = runtime.flush().await;
    kept && session_id.is_some()
}
