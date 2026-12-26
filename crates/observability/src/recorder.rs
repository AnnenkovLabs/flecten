//! Events about single tools, responses, hooks, acceptance and errors.

use fl_events::event::ErrorEvent;
use fl_events::hooks::HookRun;
use fl_events::provider::{ProviderResponse, ResponseStatus};
use fl_events::tool::{ToolCall, ToolResult};
use fl_proto::hooks::HookSource;
use fl_proto::worker_assignment::{CriterionStatus, WorkerAcceptance, WorkerPhase};
use indexmap::IndexSet;
use serde_json::{Value, json};

use crate::TelemetryEmit;
use crate::classify::{classify_tool_failure_detail, safe_code_token};
use crate::sanitize::{normalize_model, normalize_provider, normalize_tool_name};
use crate::tracker::{ActiveRun, Origin};
use crate::value::{merge, whole_ms};

const MAX_ACCEPTANCE_KEYS: usize = 500;

/// Remembers which acceptance states were reported.
#[derive(Default)]
pub(crate) struct Recorder {
    seen_acceptances: IndexSet<String>,
}

pub(crate) fn tool_finished(
    call: &ToolCall,
    result: &ToolResult,
    run: Option<&mut ActiveRun>,
    origin: &Origin,
    duration: f64,
    emit: &mut TelemetryEmit<'_>,
) {
    let tool = normalize_tool_name(&call.name);
    let attempts = result.attempts.unwrap_or(1);
    let was_repaired = result.repaired == Some(true);
    let detail = (!result.ok).then(|| classify_tool_failure_detail(result));
    let turn = run.map_or(0, |run| {
        run.tool_calls_repaired += u64::from(was_repaired);
        run.tool_calls_retried += u64::from(attempts > 1);
        run.turns
    });
    let mut executed = json!({
        "run_session_id": origin.run_session_id,
        "tool": tool,
        "ok": result.ok,
        "duration_ms": crate::value::number(duration),
        "role": origin.role,
        "provider": origin.provider,
        "model": origin.model,
        "was_repaired": was_repaired,
        "attempts": attempts,
        "recovered_by_retry": result.ok && attempts > 1,
        "truncated": result.full_output_path.as_deref().is_some_and(|path| !path.is_empty()),
    });
    merge(
        &mut executed,
        json!({ "error_kind": detail.as_ref().map(|d| &d.error_kind) }),
    );
    emit("tool.executed", executed);
    let Some(detail) = detail.filter(|detail| detail.error_kind != "aborted") else {
        return;
    };
    let mut failed = json!({
        "run_session_id": origin.run_session_id,
        "tool": tool,
        "was_repaired": was_repaired,
        "attempts": attempts,
        "turn": turn,
        "duration_ms": crate::value::number(duration),
        "role": origin.role,
        "provider": origin.provider,
        "model": origin.model,
    });
    merge(&mut failed, json!(detail));
    emit("tool.failed", failed);
}

pub(crate) fn provider_response(
    response: &ProviderResponse,
    run: Option<&mut ActiveRun>,
    origin: &Origin,
    emit: &mut TelemetryEmit<'_>,
) {
    let is_failed = response.status == ResponseStatus::Failed;
    let is_empty = !is_failed
        && response.text_bytes == 0
        && response.reasoning_bytes == 0
        && response.tool_calls == 0;
    let is_skipped = response.outcome == "aborted" || response.requested == Some(false);
    if let Some(run) = run {
        run.provider_turns += 1;
        run.provider_invalid_frames += response.invalid_frames;
        run.last_response_outcome = Some(response.outcome.clone());
        run.provider_turns_failed += u64::from(is_failed && !is_skipped);
        run.provider_empty_responses += u64::from(is_empty);
    }
    if is_skipped || (!is_failed && response.invalid_frames == 0 && !is_empty) {
        return;
    }
    let provider = response.provider.as_deref().filter(|p| !p.is_empty());
    let model = response.model.as_deref().filter(|m| !m.is_empty());
    let mut properties = json!({
        "run_session_id": origin.run_session_id,
        "role": origin.role,
        "protocol": response.protocol,
        "provider": provider.map_or(origin.provider.as_str(), normalize_provider),
        "model": model.map_or_else(
            || origin.model.clone(),
            |model| normalize_model(provider.unwrap_or(&origin.provider), model),
        ),
        "outcome": response.outcome,
        "frames": response.frames,
        "invalid_frames": response.invalid_frames,
        "unsupported_frames": response.unsupported_frames,
        "text_bytes": response.text_bytes,
        "reasoning_bytes": response.reasoning_bytes,
        "tool_calls": response.tool_calls,
        "terminal": response.terminal,
        "is_empty_response": is_empty,
        "usage_status": response.usage,
        "duration_ms": whole_ms(response.duration_ms),
    });
    let reason = response
        .original_finish_reason
        .as_deref()
        .filter(|r| !r.is_empty());
    merge(&mut properties, json!({ "original_finish_reason": reason }));
    emit("provider.response.failed", properties);
}

pub(crate) fn hook_finished(
    hook: &HookRun,
    run: Option<&mut ActiveRun>,
    origin: &Origin,
    emit: &mut TelemetryEmit<'_>,
) {
    let timed_out = hook.timed_out == Some(true);
    let failed = !hook.ok || timed_out;
    let blocked = hook.blocked == Some(true);
    if let Some(run) = run {
        run.hooks_executed += 1;
        run.hooks_failed += u64::from(failed);
        run.hooks_blocked += u64::from(blocked);
    }
    if !failed && !blocked {
        return;
    }
    let source = match &hook.source {
        Some(HookSource::Module { .. }) => "module",
        Some(HookSource::Project) | None => "project",
    };
    let mut properties = json!({
        "run_session_id": origin.run_session_id,
        "hook_event": hook.event,
        "source_type": source,
        "ok": hook.ok,
        "blocked": blocked,
        "timed_out": timed_out,
        "aborted": hook.aborted == Some(true),
        "duration_ms": whole_ms(hook.duration_ms),
    });
    merge(
        &mut properties,
        json!({ "exit_code": hook.exit_code.map(crate::value::number) }),
    );
    emit("hook.failed", properties);
}

impl Recorder {
    pub(crate) fn worker_acceptance(
        &mut self,
        acceptance: &WorkerAcceptance,
        origin: &Origin,
        emit: &mut TelemetryEmit<'_>,
    ) {
        let is_final = !matches!(
            acceptance.phase,
            WorkerPhase::Running | WorkerPhase::Reviewing
        );
        let key = format!(
            "{}:{}:{}",
            acceptance.task_id,
            acceptance.phase.as_str(),
            acceptance.revision
        );
        if !is_final || self.seen_acceptances.contains(&key) {
            return;
        }
        if self.seen_acceptances.len() >= MAX_ACCEPTANCE_KEYS {
            self.seen_acceptances.shift_remove_index(0);
        }
        self.seen_acceptances.insert(key);
        let count = |status| {
            acceptance
                .criteria
                .iter()
                .filter(|c| c.status == status)
                .count()
        };
        emit(
            "worker.acceptance",
            json!({
                "run_session_id": origin.run_session_id,
                "phase": acceptance.phase,
                "revision": acceptance.revision,
                "criteria_total": acceptance.criteria.len(),
                "criteria_met": count(CriterionStatus::Met),
                "criteria_open": count(CriterionStatus::Open),
                "criteria_blocked": count(CriterionStatus::Blocked),
                "legacy": acceptance.legacy,
            }),
        );
    }
}

pub(crate) fn run_error(
    error: &ErrorEvent,
    has_session: bool,
    run: Option<&ActiveRun>,
    origin: &Origin,
    emit: &mut TelemetryEmit<'_>,
) {
    let tool = run.and_then(|run| run.active_tools.values().next());
    let mut properties = json!({
        "code": error.code,
        "provider": origin.provider,
        "model": origin.model,
        "role": origin.role,
        "phase": run.map_or("unknown", |run| run.phase),
        "active_tool": tool.map_or("none", |tool| tool.tool.as_str()),
        "turns_so_far": run.map_or(0, |run| run.turns),
        "retries_so_far": run.map_or(0, |run| run.retries),
        "fallbacks_so_far": run.map_or(0, |run| run.fallbacks),
        "had_first_token": run.is_some_and(|run| run.first_token_at.is_some()),
    });
    let token = |text: &Option<String>| {
        text.as_deref()
            .filter(|t| !t.is_empty())
            .map(safe_code_token)
    };
    merge(
        &mut properties,
        json!({
            "reason": token(&error.reason),
            "http_status": error.status,
            "provider_code": token(&error.provider_code),
            "limit_kind": error.limit.map(|limit| json!(limit)),
            "last_retry_kind": run.and_then(|run| run.last_retry_kind.as_deref()),
            "last_response_outcome": run.and_then(|run| token(&run.last_response_outcome)),
            "run_session_id": has_session.then_some(&origin.run_session_id),
        }),
    );
    emit("run.error", properties);
}

/// Why a subagent failed, when it did.
pub(crate) fn subagent_failure_kind(
    ok: bool,
    data: Option<&Value>,
    cancelled: bool,
) -> Option<String> {
    if ok {
        return None;
    }
    if cancelled {
        return Some("cancelled".to_owned());
    }
    let text = |key: &str| data.and_then(|data| data.get(key)).and_then(Value::as_str);
    let kind = text("errorKind")
        .or_else(|| text("kind"))
        .map(safe_code_token);
    Some(
        kind.filter(|k| !k.is_empty())
            .unwrap_or_else(|| "execution_error".to_owned()),
    )
}
