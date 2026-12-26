//! The properties of the start and the end of a run.

use fl_config::HarnessConfig;
use fl_events::event::SessionStarted;
use fl_events::run_result::{AccountingStatus, RunResult};
use serde_json::{Value, json};

use crate::tracker::{ActiveRun, Origin};
use crate::value::{merge, rounded, whole_ms};

pub(crate) fn run_started(run: &ActiveRun, event: &SessionStarted) -> Value {
    let system = event.system.as_ref();
    let cut = system.map_or(0, |system| {
        system
            .parts
            .iter()
            .filter(|part| part.trimmed || part.omitted)
            .count()
    });
    json!({
        "run_session_id": run.run_session_id,
        "role": run.role,
        "provider": run.provider,
        "protocol": run.protocol,
        "model": run.model,
        "reasoning": run.reasoning,
        "has_variant": event.variant.as_deref().is_some_and(|variant| !variant.is_empty()),
        "prompt_version": system.map_or(json!("unknown"), |system| json!(system.version)),
        "prompt_tokens": system.map_or(json!(0), |system| json!(system.tokens)),
        "prompt_truncated_count": cut,
        "attachment_count": event.attachments.as_ref().map_or(0, Vec::len),
        "context_ref_count": event.contexts.as_ref().map_or(0, Vec::len),
        "is_resumed": event.resumed == Some(true),
        "is_continuation": event.continuation == Some(true),
        "is_internal": event.internal == Some(true),
        "actor": event.actor.map_or(json!("user"), |actor| json!(actor)),
    })
}

pub(crate) fn run_finished(
    result: &RunResult,
    run: Option<&ActiveRun>,
    origin: &Origin,
    now: f64,
    config: &HarnessConfig,
) -> Value {
    let usage = &result.usage;
    let empty = ActiveRun::default();
    let counters = run.unwrap_or(&empty);
    let cache_hit_ratio = if usage.input > 0 {
        rounded(usage.cached.min(usage.input) as f64 / usage.input as f64, 4)
    } else {
        json!(0)
    };
    let budget = result.budget.as_ref();
    let reasoning = match run {
        Some(run) => json!(run.reasoning),
        None => config
            .reasoning
            .map_or(json!("auto"), |effort| json!(effort)),
    };
    let mut properties = json!({
        "run_session_id": origin.run_session_id,
        "role": origin.role,
        "provider": origin.provider,
        "protocol": origin.protocol,
        "model": origin.model,
        "reasoning": reasoning,
        "stop_reason": result.stop_reason,
        "pass": result.pass,
        "turns": result.turns,
        "duration_ms": run.map_or(json!(0), |run| whole_ms(now - run.started_at)),
        "input_tokens": usage.input,
        "output_tokens": usage.output,
        "cached_tokens": usage.cached,
        "cache_write_tokens": usage.cache_write.unwrap_or(0),
        "reasoning_tokens": usage.reasoning.unwrap_or(0),
        "total_tokens": usage.input.saturating_add(usage.output),
        "cache_hit_ratio": cache_hit_ratio,
        "usage_incomplete": budget
            .and_then(|budget| budget.accounting)
            .is_some_and(|accounting| accounting.status == AccountingStatus::Unavailable),
        "tool_calls_total": counters.tool_calls,
        "tool_calls_failed": counters.tool_failures,
        "tool_calls_repaired": counters.tool_calls_repaired,
        "tool_calls_retried": counters.tool_calls_retried,
        "compactions_count": counters.compactions,
        "compaction_failures_count": counters.compaction_failures,
        "retries_count": counters.retries,
        "fallbacks_count": counters.fallbacks,
        "provider_turns_total": counters.provider_turns,
        "provider_turns_failed": counters.provider_turns_failed,
        "provider_invalid_frames": counters.provider_invalid_frames,
        "provider_empty_responses": counters.provider_empty_responses,
        "message_resets_count": counters.message_resets,
        "hooks_executed": counters.hooks_executed,
        "hooks_failed": counters.hooks_failed,
        "hooks_blocked": counters.hooks_blocked,
        "translations_count": counters.translations,
        "translation_failures_count": counters.translation_failures,
        "approvals_requested": counters.approvals_requested,
        "approvals_denied": counters.approvals_denied,
        "subagents_spawned": counters.subagents,
        "has_html_summary": counters.has_html_summary,
        "was_graceful_stopped": counters.graceful_stopped,
        "was_force_stopped": counters.force_stopped,
    });
    let ttft = run.and_then(|run| Some(whole_ms(run.first_token_at? - run.started_at)));
    let cost = budget.and_then(|budget| budget.spent.cost_usd);
    merge(
        &mut properties,
        json!({ "ttft_ms": ttft, "cost_usd": cost.map(|cost| rounded(cost, 6)) }),
    );
    properties
}
