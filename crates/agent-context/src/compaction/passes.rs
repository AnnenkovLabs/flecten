//! The summary itself, and what happens when it fails.

use std::sync::{Mutex, PoisonError};

use fl_base::error::codes;
use fl_base::{Error, Result};
use fl_context::{
    CompactFailureCode, CompactInput, CompactOutcome, CompactionState, compact_messages,
};
use fl_events::Message;
use fl_proto::compaction::CompactionReason;

use super::cut::{deep_cut_index, half_cut_index};
use super::ladder::Pass;
use super::summarize::PageSummarizer;
use crate::options::{CompactionCause, CompactionResult};
use crate::shrink::emergency_shrink;

/// Room for the last turn of the summary itself.
const SUMMARY_MARGIN: u64 = 8;
const MIN_ROOM: u64 = 512;

fn reason_of(code: CompactFailureCode) -> CompactionReason {
    match code {
        CompactFailureCode::CircuitOpen => CompactionReason::CircuitOpen,
        CompactFailureCode::SummarizeFailed => CompactionReason::SummarizeFailed,
        CompactFailureCode::NoReduction => CompactionReason::NoReduction,
        CompactFailureCode::Aborted => CompactionReason::Aborted,
        CompactFailureCode::InvalidBudget => CompactionReason::InvalidBudget,
    }
}

impl Pass<'_> {
    /// Makes the summary, and once more with a cut inside the page when the first cut gave too
    /// little.
    pub async fn summarize(
        &self,
        messages: &[Message],
        keep: u64,
        summarizer: &PageSummarizer<'_>,
    ) -> Result<CompactOutcome> {
        let frame = self.frame;
        let options = frame.options;
        let (half, deep) = (
            self.is(CompactionCause::OverflowHalf),
            self.is(CompactionCause::OverflowDeep),
        );
        let target = if half || deep {
            let share = if deep { 45 } else { 70 };
            let target = (self.estimate * share / 100).max(frame.fixed + MIN_ROOM);
            target.min(frame.limit)
        } else {
            frame.limit
        };
        let budget =
            (target + options.limits.reserve).saturating_sub(frame.tool_tokens + SUMMARY_MARGIN);
        let input = |page_start: Option<usize>, force: bool| CompactInput {
            page_start,
            force,
            signal: options.signal.clone(),
            ..CompactInput::new(
                &options.system,
                messages,
                budget,
                options.limits.reserve,
                summarizer,
            )
        };
        let page_start = if self.checkpoint() {
            Some(messages.len())
        } else if half {
            Some(half_cut_index(messages)).filter(|at| *at > 0)
        } else if deep {
            Some(deep_cut_index(messages, keep)).filter(|at| *at > 0)
        } else {
            None
        };
        // The provider counts more than the characters say, so the check by characters is off.
        let force = self.checkpoint() || half || deep || self.estimate > self.by_characters;

        // A request has a breaker of its own: a tiny history that cannot shrink is no failure, and
        // an open breaker of the automatic compaction must not stop the user.
        let shared = self.request.is_none().then_some(&options.breaker);
        let load = |breaker: &Mutex<CompactionState>| {
            *breaker.lock().unwrap_or_else(PoisonError::into_inner)
        };
        let mut state = shared.map(|breaker| load(breaker)).unwrap_or_default();
        let mut outcome = compact_messages(input(page_start, force), &mut state).await;
        let size = outcome
            .as_ref()
            .ok()
            .map(|outcome| frame.size_with(outcome));
        let too_big = size.is_some_and(|size| size > frame.limit);
        let stopped = options.signal.is_aborted();
        if self.checkpoint() {
            if too_big && !stopped {
                return Err(Error::new(
                    codes::CONTEXT_OVERFLOW,
                    "Logical page summary cannot fit the context window",
                ));
            }
        } else {
            let untouched = outcome.as_ref().is_ok_and(|outcome| !outcome.compacted);
            if !stopped && (untouched || (too_big && !half)) {
                let cut = deep_cut_index(messages, keep);
                outcome = compact_messages(input(Some(cut), true), &mut state).await;
            }
        }
        if let Some(breaker) = shared {
            *breaker.lock().unwrap_or_else(PoisonError::into_inner) = state;
        }
        Ok(outcome)
    }

    /// Ends a compaction whose summary failed or gained nothing.
    pub async fn without_summary(&self, outcome: CompactOutcome) -> Result<CompactionResult> {
        let frame = self.frame;
        if self.overflow() {
            let room = self.estimate.saturating_sub(frame.fixed).max(MIN_ROOM);
            let target = (room.min(frame.limit - frame.fixed) / 2).max(MIN_ROOM);
            let context = &frame.options.tool_context;
            let shrunk = emergency_shrink(frame.history, target, context).await?;
            if shrunk || self.trimmed {
                context.reads.clear_shown();
                return Ok(frame.compacted(frame.measure_again()?));
            }
        }
        let Err(failure) = outcome else {
            return Ok(self.unchanged(CompactionReason::NothingToCompact));
        };
        let reason = reason_of(failure.code);
        if self.request.is_some() && self.estimate <= frame.limit {
            return Ok(self.unchanged(reason));
        }
        frame.life.end(reason, None);
        Err(Error::new(
            codes::CONTEXT_OVERFLOW,
            format!(
                "Context is full and compaction failed ({}): {}",
                failure.code.as_str(),
                failure.message
            ),
        ))
    }
}
