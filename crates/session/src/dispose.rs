//! The end of a session.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Error, codes};

use crate::active_run::stopped;
use crate::runtime::Runtime;

/// How long a closing session waits for the run it stopped.
const CLOSE_TIME: Duration = Duration::from_secs(5);

/// Stops everything, frees what the session holds and writes down the rest.
pub(crate) async fn dispose(runtime: &Arc<Runtime>) {
    runtime.state().hold_queue = true;
    runtime.compaction.cancel();
    runtime.compaction.settled().await;
    let stop = runtime.step(|runtime| {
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
        (task, runtime.terminals.close_all())
    });
    let (task, terminals) = stop.await.ok().unzip();
    runtime
        .calls
        .abort_all(&Error::new(codes::CANCELLED, "Session closed"));
    runtime.approvals.dispose();
    runtime.questions.dispose();
    let run = async {
        if let Some(task) = task.flatten() {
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
    let own_diagnostics = async {
        if options.diagnostics.is_none() {
            runtime.diagnostics.dispose().await;
        }
    };
    tokio::join!(
        runtime.subagents.dispose(),
        // What the run still opened on its way out.
        runtime.terminals.close_all(),
        own_diagnostics,
    );
    let _ = runtime.flush().await;
}
