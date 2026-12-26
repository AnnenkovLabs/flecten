//! What each event of one run means for telemetry.

use fl_config::HarnessConfig;
use fl_events::approval::ApprovalChoice;
use fl_events::event::{Event, EventKind, RunRole};
use serde_json::json;

use crate::TelemetryEmit;
use crate::context_events::or_unknown;
use crate::payloads::{run_finished, run_started};
use crate::recorder::{hook_finished, run_error, subagent_failure_kind, tool_finished};
use crate::sanitize::{normalize_model, normalize_provider, normalize_tool_name};
use crate::tracker::{ActiveRun, ActiveTool, Source, TelemetryTracker, protocol_of};
use crate::value::{merge, number, whole_ms};

impl TelemetryTracker {
    pub(crate) fn handle_leaf(
        &mut self,
        event: &Event,
        source: Source<'_>,
        emit: &mut TelemetryEmit<'_>,
        config: &HarnessConfig,
    ) {
        if matches!(
            event.kind,
            EventKind::SubagentEvent { .. }
                | EventKind::ToolCallProgress { .. }
                | EventKind::ToolOutput { .. }
        ) {
            return;
        }
        let now = self.now();
        let session = event.session_id.as_str();
        let key = self.run_key(session, source);
        let key = key.as_deref();

        match &event.kind {
            EventKind::MessageStarted
            | EventKind::MessageDelta { .. }
            | EventKind::ReasoningDelta { .. } => {
                if let Some(run) = key.and_then(|key| self.active_runs.get_mut(key)) {
                    run.first_token_at.get_or_insert(now);
                    run.phase = "streaming";
                }
            }
            EventKind::SessionStarted(started) => {
                let role = source.forced_role.unwrap_or(match started.role {
                    Some(RunRole::Talker) => "talker",
                    Some(RunRole::Worker) => "worker",
                    None => "single",
                });
                let id = source.subagent_id.unwrap_or(session);
                let run = ActiveRun {
                    session_id: session.to_owned(),
                    parent_session_id: source.parent.map(str::to_owned),
                    run_session_id: self.alias_of(source.parent.unwrap_or(session)),
                    role,
                    started_at: now,
                    provider: normalize_provider(&started.provider).to_owned(),
                    protocol: protocol_of(config, &started.provider),
                    model: normalize_model(&started.provider, &started.model),
                    reasoning: started
                        .reasoning
                        .map_or_else(|| "auto".to_owned(), |effort| effort.as_str().to_owned()),
                    phase: "thinking",
                    ..ActiveRun::default()
                };
                self.totals.runs_started += 1;
                emit("run.started", run_started(&run, started));
                self.active_runs.insert(format!("{id}:{role}"), run);
            }
            EventKind::TurnStarted { turn } => {
                if let Some(run) = key.and_then(|key| self.active_runs.get_mut(key)) {
                    run.turns = run.turns.max(*turn);
                    run.phase = "thinking";
                }
            }
            EventKind::MessageFinished(message) => {
                if let Some(run) = key.and_then(|key| self.active_runs.get_mut(key))
                    && message.summary.as_deref().is_some_and(|s| !s.is_empty())
                {
                    run.has_html_summary = true;
                }
            }
            EventKind::ToolStarted { call } => {
                if let Some(run) = key.and_then(|key| self.active_runs.get_mut(key)) {
                    let tool = normalize_tool_name(&call.name).to_owned();
                    run.active_tools.insert(
                        call.id.clone(),
                        ActiveTool {
                            tool,
                            started_at: now,
                        },
                    );
                    run.phase = "tool";
                }
            }
            EventKind::ToolFinished { call, result } => {
                self.totals.tool_calls += 1;
                let origin = self.origin(session, key, source, config);
                let mut run = key.and_then(|key| self.active_runs.get_mut(key));
                let started = run
                    .as_mut()
                    .and_then(|run| run.active_tools.shift_remove(&call.id));
                let duration = result.duration_ms.unwrap_or_else(|| {
                    started.map_or(0.0, |tool| (now - tool.started_at).round().max(0.0))
                });
                if let Some(run) = run.as_mut() {
                    run.tool_calls += 1;
                    run.tool_failures += u64::from(!result.ok);
                }
                tool_finished(call, result, run, &origin, duration, emit);
            }
            EventKind::HookFinished { hook } => {
                let origin = self.origin(session, key, source, config);
                let run = key.and_then(|key| self.active_runs.get_mut(key));
                hook_finished(hook, run, &origin, emit);
            }
            EventKind::WorkerAcceptance { acceptance } => {
                let origin = self.origin(session, key, source, config);
                self.recorder.worker_acceptance(acceptance, &origin, emit);
            }
            EventKind::JobFinished { job, .. } => {
                let origin = self.origin(session, key, source, config);
                let mut properties = json!({
                    "run_session_id": origin.run_session_id,
                    "status": job.status,
                    "ok": job.exit_code == Some(0.0),
                    "duration_ms": whole_ms(job.duration_ms),
                });
                merge(
                    &mut properties,
                    json!({ "exit_code": job.exit_code.map(number) }),
                );
                emit("background_job.finished", properties);
            }
            EventKind::UsageUnavailable {
                purpose,
                provider,
                model,
            } => {
                let run = key.and_then(|key| self.active_runs.get(key)).cloned();
                let origin = self.origin(session, key, source, config);
                let provider = provider.as_deref().filter(|p| !p.is_empty());
                let model = model.as_deref().filter(|m| !m.is_empty());
                let raw_provider = provider.unwrap_or(&config.provider);
                let unknown = || "unknown".to_owned();
                emit(
                    "usage.unavailable",
                    json!({
                        "run_session_id": origin.run_session_id,
                        "role": origin.role,
                        "provider": provider.map_or_else(
                            || run.as_ref().map_or_else(unknown, |run| run.provider.clone()),
                            |provider| normalize_provider(provider).to_owned(),
                        ),
                        "model": model.map_or_else(
                            || run.as_ref().map_or_else(unknown, |run| run.model.clone()),
                            |model| normalize_model(raw_provider, model),
                        ),
                        "purpose": purpose.map_or(json!("primary"), |purpose| json!(purpose)),
                    }),
                );
            }
            EventKind::ApprovalRequested { approval } => {
                let tool = normalize_tool_name(&approval.tool).to_owned();
                self.approvals
                    .insert(approval.id.clone(), (now, approval.action.clone(), tool));
                if let Some(run) = key.and_then(|key| self.active_runs.get_mut(key)) {
                    run.approvals_requested += 1;
                    run.phase = "approval";
                }
            }
            EventKind::ApprovalResolved { id, choice, by, .. } => {
                let pending = self.approvals.shift_remove(id);
                let origin = self.origin(session, key, source, config);
                if *choice == ApprovalChoice::Deny
                    && let Some(run) = key.and_then(|key| self.active_runs.get_mut(key))
                {
                    run.approvals_denied += 1;
                }
                let (waited, action, tool) = match pending {
                    Some((at, action, tool)) => (whole_ms(now - at), action, tool),
                    None => (json!(0), "unknown".to_owned(), "unknown".to_owned()),
                };
                emit(
                    "feature.approval",
                    json!({
                        "run_session_id": origin.run_session_id,
                        "action_kind": action,
                        "tool": tool,
                        "choice": choice,
                        "by": by,
                        "wait_ms": waited,
                    }),
                );
            }
            EventKind::TwinActivity { activity } => {
                if activity.state.as_str() == "running" {
                    return;
                }
                emit(
                    "feature.twin",
                    json!({
                        "action": "barge_in",
                        "phase": activity.phase,
                        "state": activity.state,
                        "emotion": activity.emotion,
                        "corrections": activity.corrections,
                        "provider": normalize_provider(&activity.provider),
                        "model": normalize_model(&activity.provider, &activity.model),
                    }),
                );
            }
            EventKind::SubagentStarted { subagent } => {
                self.subagents.insert(subagent.id.clone(), now);
                if let Some(run) = key.and_then(|key| self.active_runs.get_mut(key)) {
                    run.subagents += 1;
                }
            }
            EventKind::SubagentFinished {
                id,
                result,
                cancelled,
            } => {
                let started = self.subagents.shift_remove(id);
                self.active_runs.shift_remove(&format!("{id}:subagent"));
                let usage = &result.usage;
                let mut properties = json!({
                    "action": "finished",
                    "ok": result.ok,
                    "cancelled": cancelled,
                    "duration_ms": started.map_or(json!(0), |at| whole_ms(now - at)),
                    "total_tokens": number(usage.input + usage.output),
                    "cached_tokens": number(usage.cached),
                });
                let kind = subagent_failure_kind(result.ok, result.data.as_ref(), *cancelled);
                merge(&mut properties, json!({ "error_kind": kind }));
                emit("feature.subagent", properties);
            }
            EventKind::RunInterrupted { reason, .. } => {
                let origin = self.origin(session, key, source, config);
                emit(
                    "run.interrupted",
                    json!({
                        "run_session_id": origin.run_session_id,
                        "role": origin.role,
                        "reason": or_unknown(reason),
                    }),
                );
            }
            EventKind::Error(error) => {
                self.totals.errors += 1;
                let origin = self.origin(session, key, source, config);
                let run = key.and_then(|key| self.active_runs.get(key));
                run_error(error, !session.is_empty(), run, &origin, emit);
            }
            EventKind::SessionFinished { result } => {
                self.totals.runs_completed += 1;
                let origin = self.origin(session, key, source, config);
                let run = key.and_then(|key| self.active_runs.get(key));
                emit(
                    "run.finished",
                    run_finished(result, run, &origin, now, config),
                );
                if let Some(key) = key {
                    self.active_runs.shift_remove(key);
                }
            }
            _ => self.handle_context_event(event, source, key, emit, config),
        }
    }
}
