//! Replaces the pages before the current one with a summary.

use fl_base::{BoxFuture, strings};
use fl_events::Message;

use crate::prune::{fit_tail_to_budget, prune_old_tool_outputs};
use crate::tokenizer::{estimate_messages, estimate_tokens};
use crate::types::*;

const SUMMARY_OVERHEAD: u64 = 4;
const MIN_SUMMARY_TARGET_TOKENS: u64 = 400;

/// Where the current page starts: the last message of the human, else the beginning.
pub fn page_start_index(messages: &[Message]) -> usize {
    messages
        .iter()
        .rposition(|m| m.as_user().is_some_and(|user| !user.synthetic))
        .unwrap_or(0)
}

fn total_estimate(
    system: &str,
    messages: &[Message],
    profile: TokenProfile,
    summary: Option<&str>,
) -> TokenEstimate {
    let system = estimate_tokens(system, profile);
    let body = estimate_messages(messages, profile);
    let mut tokens = system.tokens + body.tokens;
    let mut weighted =
        system.tokens as f64 * system.confidence + body.tokens as f64 * body.confidence;
    if let Some(summary) = summary {
        let summary = estimate_tokens(summary, profile);
        tokens += summary.tokens + SUMMARY_OVERHEAD;
        weighted += summary.tokens as f64 * summary.confidence;
    }
    TokenEstimate {
        tokens,
        confidence: match tokens {
            0 => 1.0,
            _ => (weighted / tokens as f64 * 100.0).round() / 100.0,
        },
    }
}

fn failed(
    state: &mut CompactionState,
    code: CompactFailureCode,
    message: impl Into<String>,
) -> CompactOutcome {
    if matches!(
        code,
        CompactFailureCode::SummarizeFailed | CompactFailureCode::NoReduction
    ) {
        state.failures += 1;
        state.open |= state.failures >= MAX_CONSECUTIVE_FAILURES;
    }
    Err(CompactFailure {
        code,
        message: message.into(),
        attempts: state.failures,
    })
}

/// Summarizes what stands before the current page; `state` stops it after repeated failures.
pub fn compact_messages<'a>(
    input: CompactInput<'a>,
    state: &'a mut CompactionState,
) -> BoxFuture<'a, CompactOutcome> {
    Box::pin(compact(input, state))
}

async fn compact(input: CompactInput<'_>, state: &mut CompactionState) -> CompactOutcome {
    use CompactFailureCode as Code;
    let profile = input.profile;
    let limit = input.budget.saturating_sub(input.reserve);
    if limit == 0 {
        return failed(
            state,
            Code::InvalidBudget,
            "budget must be greater than reserve",
        );
    }
    if state.open {
        let message =
            format!("compaction stopped after {MAX_CONSECUTIVE_FAILURES} failed attempts");
        return failed(state, Code::CircuitOpen, message);
    }
    if input.signal.is_aborted() {
        return failed(state, Code::Aborted, "compaction aborted before it started");
    }

    let start = input
        .page_start
        .unwrap_or_else(|| page_start_index(input.messages))
        .min(input.messages.len());
    let (old, current) = input.messages.split_at(start);
    let before = total_estimate(input.system, input.messages, profile, None);
    if old.is_empty() {
        return Ok(CompactResult {
            messages: input.messages.to_vec(),
            summary: None,
            pruned: 0,
            compacted: false,
            estimated: before,
        });
    }

    let mut pruned_old = old.to_vec();
    let pruned = prune_old_tool_outputs(
        &mut pruned_old,
        input.keep_recent_tool_results,
        input.old_tool_output_tokens,
        profile,
    );

    let system = estimate_tokens(input.system, profile).tokens;
    let available = limit.saturating_sub(system);
    let reserved = MIN_SUMMARY_TARGET_TOKENS.min((available as f64 * 0.4).floor() as u64);
    let mut tail = current.to_vec();
    fit_tail_to_budget(&mut tail, available.saturating_sub(reserved), profile);
    let tail_tokens = estimate_messages(&tail, profile).tokens;

    let context = SummarizeContext {
        profile,
        target_tokens: reserved.max(limit.saturating_sub(system + tail_tokens)),
        signal: input.signal.clone(),
        archive_messages: old,
        loaded_tools: None,
        active_page: None,
    };
    let summary = input.summarize.summarize(&pruned_old, context).await;
    // A stopped run is not a failing summarizer and must not open the breaker.
    if input.signal.is_aborted() {
        let message = match summary {
            Ok(_) => "compaction aborted after summarization",
            Err(_) => "compaction aborted while summarizing",
        };
        return failed(state, Code::Aborted, message);
    }
    let Ok(summary) = summary else {
        return failed(
            state,
            Code::SummarizeFailed,
            "summarizer threw during compaction",
        );
    };
    let summary = strings::trim(&summary);
    if summary.is_empty() {
        return failed(
            state,
            Code::SummarizeFailed,
            "summarizer returned an empty summary",
        );
    }

    let estimated = total_estimate(input.system, &tail, profile, Some(summary));
    if !input.force && estimated.tokens >= before.tokens {
        return failed(
            state,
            Code::NoReduction,
            "compaction did not reduce the context",
        );
    }
    *state = CompactionState::default();
    Ok(CompactResult {
        messages: tail,
        summary: Some(summary.to_owned()),
        pruned,
        compacted: true,
        estimated,
    })
}
