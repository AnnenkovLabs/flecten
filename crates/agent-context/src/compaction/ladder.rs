//! The steps of a compaction, the cheap ones first.

use std::sync::Mutex;

use fl_base::Result;
use fl_context::{CompactFailureCode, CompactResult};
use fl_proto::compaction::{CompactionReason, CompactionTrigger};

use super::commit::{Done, commit};
use super::cut::compactable;
use super::frame::Frame;
use super::life::CompactionLife;
use super::summarize::{PageSummarizer, Written};
use crate::history::ChatHistory;
use crate::microcompact::{
    MicrocompactOptions, PRUNE_MINIMUM_TOKENS, PRUNE_PROTECT_TOKENS, apply, has_too_many_pictures,
    plan,
};
use crate::options::{CompactionCause, CompactionOptions, CompactionRequest, CompactionResult};
use crate::sizes::deep_keep_tokens;
use crate::tool_budget::budget_tool_outputs;

/// A compaction with its request, if somebody made one.
pub(super) struct Pass<'a> {
    pub frame: &'a Frame<'a>,
    pub request: Option<CompactionRequest>,
    /// Size of the request at the start by its characters, and by the provider where it counted.
    pub by_characters: u64,
    pub estimate: u64,
    /// The cheap step changed the history.
    pub trimmed: bool,
}

pub(super) async fn run(
    history: &ChatHistory,
    options: &CompactionOptions,
    life: &CompactionLife,
) -> Result<CompactionResult> {
    let frame = Frame::new(history, options, life)?;
    let reserve = options.limits.reserve;
    let context = &options.tool_context;
    budget_tool_outputs(
        history,
        frame.by_characters(),
        frame.limit,
        reserve,
        context,
    )
    .await?;

    let by_characters = frame.by_characters();
    let mut pass = Pass {
        frame: &frame,
        request: options.take_request.as_ref().and_then(|take| take()),
        by_characters,
        estimate: history.calibrated_estimate(by_characters),
        trimmed: false,
    };
    life.adopt(pass.request.as_ref(), pass.trigger());
    if pass.request.is_none() || pass.overflow() {
        pass.trim().await?;
    }
    let single = history.len() <= 1 && pass.estimate <= frame.api_limit;
    if pass.request.is_none() && (pass.estimate <= frame.limit || single) {
        return Ok(frame.unchanged(pass.estimate, None));
    }
    pass.compact().await
}

impl Pass<'_> {
    pub fn is(&self, cause: CompactionCause) -> bool {
        let request = self.request.as_ref();
        request.is_some_and(|request| request.cause == Some(cause))
    }

    pub fn checkpoint(&self) -> bool {
        self.is(CompactionCause::PageCheckpoint)
    }

    /// The provider refused the request, so it is too long whatever the estimate says.
    pub fn overflow(&self) -> bool {
        self.is(CompactionCause::OverflowHalf) || self.is(CompactionCause::OverflowDeep)
    }

    fn trigger(&self) -> CompactionTrigger {
        if self.checkpoint() {
            CompactionTrigger::Agent
        } else if self.request.is_some() && !self.overflow() {
            CompactionTrigger::Manual
        } else {
            CompactionTrigger::Automatic
        }
    }

    pub fn unchanged(&self, reason: CompactionReason) -> CompactionResult {
        self.frame.unchanged(self.estimate, Some(reason))
    }

    /// Turns older tool results into previews when that is worth it, and drops pictures beyond what
    /// a request can hold.
    async fn trim(&mut self) -> Result<()> {
        let frame = self.frame;
        let limit = frame.limit;
        let overflow = self.overflow();
        let crowded = has_too_many_pictures(&frame.history.messages());
        if !overflow && !crowded && self.estimate * 10 <= limit * 8 {
            return Ok(());
        }
        let over = overflow || self.estimate > limit;
        let mut options = MicrocompactOptions::proactive();
        if over {
            options = MicrocompactOptions::emergency();
            options.protect_tokens = PRUNE_PROTECT_TOKENS.min(limit / 4);
            if !overflow {
                options.minimum_tokens = PRUNE_MINIMUM_TOKENS.min(limit * 15 / 100);
            }
            if self.is(CompactionCause::OverflowDeep) {
                options.keep_tools = 2;
            }
        }
        let plan = plan(&frame.history.messages(), &options);
        // Where a summary follows anyway, the cached history stays as the model saw it.
        let freed = plan.reclaimable_tokens;
        let enough =
            freed >= options.minimum_tokens.max(1) && self.estimate.saturating_sub(freed) <= limit;
        if over && !overflow && !enough {
            return Ok(());
        }
        let context = &frame.options.tool_context;
        let done = apply(frame.history, &plan, &context.log_dir, &context.secrets).await?;
        if done.tools == 0 && done.images == 0 {
            return Ok(());
        }
        if done.tools > 0 {
            context.reads.clear_shown();
        }
        self.trimmed = true;
        self.estimate = frame.measure_again()?;
        Ok(())
    }

    async fn compact(&self) -> Result<CompactionResult> {
        let frame = self.frame;
        let options = frame.options;
        let messages = frame.history.messages();
        let request = self.request.as_ref();
        let keep = deep_keep_tokens(frame.limit, self.estimate);
        // The history still fits the model, so a compaction that gains nothing is left out.
        let optional = !self.overflow() && !self.checkpoint() && self.estimate <= frame.api_limit;
        if optional && !compactable(&messages, keep) {
            return Ok(self.unchanged(CompactionReason::NothingToCompact));
        }
        let precomputed = request.and_then(|request| request.precomputed_summary.clone());
        // Only a writer that asks a model needs the focus.
        let focus = request
            .and_then(|request| request.focus.clone())
            .filter(|_| options.page_writer.is_some() && precomputed.is_none());
        let focus = match (focus, &options.language) {
            (Some(focus), Some(language)) => Some(language.input(&focus).await?),
            (focus, _) => focus,
        };
        let summarizer = PageSummarizer {
            frame,
            before: self.estimate,
            focus,
            warm: options.page_writer.is_some()
                && precomputed.is_none()
                && !self.is(CompactionCause::OverflowDeep)
                && !self.checkpoint()
                && self.estimate < frame.api_limit,
            precomputed,
            written: Mutex::new(Written::default()),
        };
        let outcome = self.summarize(&messages, keep, &summarizer).await?;
        if options.signal.is_aborted() {
            return Ok(self.unchanged(CompactionReason::Aborted));
        }
        let size = outcome
            .as_ref()
            .ok()
            .map(|outcome| frame.size_with(outcome));
        let grew = match &outcome {
            Ok(outcome) if outcome.compacted => size >= Some(self.by_characters),
            Ok(_) => false,
            Err(failure) => failure.code == CompactFailureCode::NoReduction,
        };
        if optional && grew {
            return Ok(self.unchanged(CompactionReason::NoReduction));
        }
        let useless = self.overflow() && size >= Some(self.estimate);
        match outcome {
            Ok(CompactResult {
                compacted: true,
                summary: Some(summary),
                messages: kept,
                pruned,
                ..
            }) if !useless => {
                let headroom = frame.limit.min(frame.api_limit);
                let headroom = headroom.saturating_sub(size.unwrap_or(headroom));
                let recovery = match self.checkpoint() {
                    // A page checkpoint restores nothing but the approved plan.
                    true => 0,
                    false => headroom.min(frame.limit * 15 / 100),
                };
                let done = Done {
                    before: self.estimate,
                    messages: &messages,
                    summary,
                    kept,
                    pruned,
                    recovery,
                    request,
                    written: summarizer.written(),
                };
                commit(frame, done).await
            }
            outcome => self.without_summary(outcome).await,
        }
    }
}
