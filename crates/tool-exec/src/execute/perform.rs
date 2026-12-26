//! One call from its start to its result.

use fl_base::Error;
use fl_events::EventKind;

use super::{Executor, FinishedCall, QueuedCall};
use crate::external::refreshed;
use crate::results::{cancelled, failed};
use crate::review::add_review;

impl Executor {
    /// Runs a call and tells how it went. The error is that of the journal: the call did not run.
    pub(super) async fn perform(&self, queued: QueuedCall) -> (FinishedCall, Option<Error>) {
        let execution = &self.execution;
        let calls = execution.calls.as_ref();
        let id = queued.call.id.clone();
        let scope = calls.map(|calls| calls.open(&id, &self.context.signal));
        let mut context = refreshed(&self.context);
        if let Some(scope) = &scope {
            context.signal = scope.signal().clone();
        }
        let shown = queued.shown.clone();
        (execution.emit)(EventKind::ToolStarted {
            call: shown.clone(),
        });
        let mut failure = None;
        if let Some(persist) = &execution.persist_tool_start {
            failure = persist().await.err();
        }
        let protection = context.provider_protection.clone();
        let (mut result, review, mut rejected_input) = match &failure {
            Some(error) => {
                let reason = format!("The call did not start: {}", error.message);
                (failed(reason), None, false)
            }
            None => self.settle(queued, context).await,
        };
        if scope.as_ref().is_some_and(|scope| scope.cancelled()) {
            result = cancelled(result);
            rejected_input = false;
        }
        if let Some(review) = &review {
            add_review(&mut result, review);
        }
        if let Some(protection) = protection {
            result = protection.vault().protect_result(result);
        }
        (execution.emit)(EventKind::ToolFinished {
            call: shown.clone(),
            result: Box::new(result.clone()),
        });
        execution.tools.load_opened(&shown.name, &result);
        if let Some(speculative) = &execution.speculative {
            speculative.cancel(&id);
        }
        let finished = FinishedCall {
            result,
            rejected_input,
        };
        (finished, failure)
    }
}
