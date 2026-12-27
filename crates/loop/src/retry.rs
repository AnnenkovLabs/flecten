//! Asks again when an answer fails.
//!
//! Waiting for a provider and correcting an answer have limits of their own within one turn.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_agent_context::{
    CompactionCause, CompactionOptions, CompactionRequest, CompactionResult, LoopOptions,
    compact_context_if_needed,
};
use fl_base::error::LimitKind;
use fl_base::{Abort, Error, Result, time};
use fl_events::EventKind;
use fl_events::event::{MessageFinished, RetryFailureKind};
use fl_prompt::goal::{
    CompactStage, FailureFacts, RetryDecision, RetryFailure, RetryPolicy, classify_facts,
};
use fl_provider_wire::{Origin, OutputIssue, ProviderError, TransportReason, output_issue};
use fl_tool_exec::ToolExecution;

use crate::goal::RunGoal;
use crate::notices::{deliver_mail, deliver_modules};
use crate::parts::{OpenModelStream, lock};
use crate::recovery::OutputRecovery;
use crate::stream::{Answer, AnswerProgress, AnswerRequest, stream_answer};

/// Corrections of one answer.
const MAX_REPAIRS: usize = 2;
const GOAL_BUDGET: &str = "goal budget is exhausted";

/// What one turn asks with.
pub(crate) struct Asking<'a> {
    pub options: &'a LoopOptions,
    pub execution: &'a ToolExecution,
    pub open: &'a OpenModelStream,
    pub goal: &'a RunGoal,
    pub policy: Option<&'a Mutex<RetryPolicy>>,
    pub recovery: &'a mut OutputRecovery,
    pub progress: &'a mut AnswerProgress,
}

pub(crate) enum Asked {
    Answer(Box<Answer>),
    /// The budget ran out before a request; the text says which.
    Budget(String),
}

/// Compacts the history for a reason of the loop, or as it needs it.
pub(crate) async fn compact(
    options: &LoopOptions,
    cause: Option<CompactionCause>,
) -> Result<CompactionResult> {
    let Some(cause) = cause else {
        return compact_context_if_needed(&options.history, &options.base).await;
    };
    let asked = move || {
        Some(CompactionRequest {
            cause: Some(cause),
            ..CompactionRequest::default()
        })
    };
    let options_now = CompactionOptions {
        take_request: Some(Arc::new(asked)),
        ..options.base.clone()
    };
    compact_context_if_needed(&options.history, &options_now).await
}

/// What kind of failure ended a request, with what the provider layer knows about it.
fn failure_of(error: &Error) -> RetryFailure {
    let mut facts = FailureFacts::from(error);
    if let Some(detail) = ProviderError::of(error) {
        facts.limit = detail.limit_kind;
        facts.reset_at = detail.reset_at;
        facts.provider_code.clone_from(&detail.provider_code);
        match detail.origin {
            Origin::Transport(reason) => {
                facts.network |=
                    matches!(reason, TransportReason::Timeout | TransportReason::Network);
            }
            Origin::Stream(kind) | Origin::Response(kind) | Origin::Failover(kind) => {
                facts.kind = Some(kind.as_str().to_owned());
            }
            Origin::Output(_) => {}
        }
    }
    classify_facts(&facts)
}

/// A limit that ends the run carries its kind and its reset time to the interface.
fn final_error(error: Error, decision: &RetryDecision, kind: RetryFailureKind) -> Error {
    let limit = match kind {
        RetryFailureKind::RateLimit => LimitKind::Rate,
        RetryFailureKind::Quota5h => LimitKind::FiveHour,
        RetryFailureKind::QuotaWeekly => LimitKind::Weekly,
        RetryFailureKind::ModelQuota => LimitKind::ModelQuota,
        RetryFailureKind::Billing => LimitKind::Billing,
        _ => return error,
    };
    let has_reset = decision.delay_ms > 0 && limit != LimitKind::Billing;
    let reset_at = has_reset.then(|| time::now_ms() + decision.delay_ms as i64);
    Error::limit(error.message.clone(), limit, reset_at).with_source(error)
}

/// The counters of one turn.
#[derive(Default)]
struct Attempts {
    all: u64,
    repairs: usize,
    transport: u32,
    issue: Option<OutputIssue>,
}

impl Asking<'_> {
    fn emit(&self, event: EventKind) {
        (self.options.base.emit)(event);
    }

    fn exhausted(&self) -> Option<String> {
        self.options.budget_exhausted.as_ref()?()
    }

    /// The next answer of the model, after as many attempts as the rules allow.
    pub async fn answer(mut self) -> Result<Asked> {
        let asked = self.attempts().await;
        if !matches!(asked, Ok(Asked::Answer(_))) {
            self.keep_partial();
        }
        asked
    }

    /// An answer that ends here stays on screen, so it stays in the chat as well.
    fn keep_partial(&mut self) {
        let Some(partial) = self.progress.partial.take() else {
            return;
        };
        self.options.history.push(partial.message.clone().into());
        self.emit(EventKind::MessageFinished(Box::new(MessageFinished {
            text: partial.message.content,
            reasoning: partial.message.reasoning,
            display: partial.display,
            ..MessageFinished::default()
        })));
    }

    async fn attempts(&mut self) -> Result<Asked> {
        let options = self.options;
        let base = &options.base;
        let signal = match &base.stop_signal {
            Some(stop) => Abort::any(&[base.signal.clone(), stop.clone()]),
            None => base.signal.clone(),
        };
        let mut attempts = Attempts::default();
        loop {
            if let Some(mailbox) = &base.tool_context.child_inbox {
                mailbox.checkpoint(base.signal.clone()).await?;
                deliver_mail(&**mailbox, self.options);
            }
            signal.check()?;
            if let Some(budget) = self.exhausted() {
                return Ok(Asked::Budget(budget));
            }
            let repair = self.recovery.request(
                &self.options.history.messages(),
                || base.tools.specs(),
                attempts.issue,
                attempts.repairs,
            )?;
            let request = AnswerRequest {
                options: self.options,
                open: self.open,
                execution: Some(self.execution),
                repair,
            };
            let error = match stream_answer(request, self.progress).await {
                Ok(answer) => {
                    if let Some(policy) = self.policy {
                        lock(policy).record_success();
                    }
                    return Ok(Asked::Answer(Box::new(answer)));
                }
                Err(error) => error,
            };
            if signal.is_aborted() {
                return Err(error);
            }
            attempts.all += 1;
            let issue = output_issue(&error);
            if let Some(issue) = issue {
                self.reset(issue.as_str());
            }
            if let Some(budget) = self.exhausted() {
                return Ok(Asked::Budget(budget));
            }
            if self.goal.with(|goal| goal.is_budget_exhausted()) == Some(true) {
                self.goal
                    .with(|goal| goal.mark_blocked(Some(GOAL_BUDGET.to_owned())));
                return Err(error);
            }
            match issue {
                Some(issue) => self.repair(issue, error, &mut attempts)?,
                None => self.wait(error, &mut attempts, &signal).await?,
            }
        }
    }

    /// Clears a part of an answer that is on screen already.
    fn reset(&mut self, reason: &str) {
        self.progress.partial = None;
        if self.progress.has_shown {
            self.emit(EventKind::MessageReset {
                reason: reason.to_owned(),
            });
        }
    }

    fn announce(&self, kind: RetryFailureKind, attempts: &Attempts, delay_ms: u64, reason: &str) {
        self.emit(EventKind::ProviderRetry {
            kind,
            attempt: attempts.all,
            delay_ms,
            until: time::now_ms() + delay_ms as i64,
            reason: reason.to_owned(),
        });
    }

    fn repair(&self, issue: OutputIssue, error: Error, attempts: &mut Attempts) -> Result<()> {
        let (limit, is_open) = self.policy.map_or((MAX_REPAIRS, false), |policy| {
            let mut policy = lock(policy);
            (
                MAX_REPAIRS.min(policy.max_attempts() as usize),
                policy.is_open(),
            )
        });
        if attempts.repairs >= limit || is_open {
            return Err(error);
        }
        attempts.issue = Some(issue);
        attempts.repairs += 1;
        self.announce(RetryFailureKind::ModelOutput, attempts, 0, issue.as_str());
        Ok(())
    }

    async fn wait(&mut self, error: Error, attempts: &mut Attempts, signal: &Abort) -> Result<()> {
        let Some(policy) = self.policy else {
            return Err(error);
        };
        let failure = failure_of(&error);
        let decision = lock(policy).decide(&failure, Some(attempts.transport));
        let stopped = if decision.retry {
            let has_time = self.goal.with(|goal| {
                let limit = goal.budget.max_duration_ms;
                limit.is_none_or(|limit| goal.elapsed_ms() + decision.delay_ms <= limit)
            });
            (has_time == Some(false)).then(|| GOAL_BUDGET.to_owned())
        } else {
            Some(format!("provider retry stopped: {}", decision.reason))
        };
        if let Some(reason) = stopped {
            self.goal.block(&reason);
            return Err(final_error(error, &decision, failure.kind));
        }
        if matches!(
            failure.kind,
            RetryFailureKind::Network | RetryFailureKind::Server
        ) {
            attempts.transport += 1;
        }
        self.reset(&decision.reason);
        self.announce(decision.kind, attempts, decision.delay_ms, &decision.reason);
        if let Some(stage) = decision.compact {
            let cause = match stage {
                CompactStage::Half => CompactionCause::OverflowHalf,
                CompactStage::Deep => CompactionCause::OverflowDeep,
            };
            compact(self.options, Some(cause)).await?;
            deliver_modules(self.options).await?;
        }
        signal.sleep(Duration::from_millis(decision.delay_ms)).await
    }
}
