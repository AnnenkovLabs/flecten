//! Compaction, retries and fallbacks: how the context and the model held up.

use fl_base::redact::redact;
use fl_base::utf16;
use fl_config::HarnessConfig;
use fl_events::event::{Event, EventKind};
use serde_json::json;

use crate::TelemetryEmit;
use crate::classify::safe_code_token;
use crate::recorder::provider_response;
use crate::sanitize::{normalize_model, normalize_provider};
use crate::tracker::{Source, TelemetryTracker, protocol_of};
use crate::value::{merge, rounded};

pub(crate) fn or_unknown(text: &str) -> String {
    let token = safe_code_token(text);
    if token.is_empty() {
        "unknown".to_owned()
    } else {
        token
    }
}

impl TelemetryTracker {
    pub(crate) fn handle_context_event(
        &mut self,
        event: &Event,
        source: Source<'_>,
        key: Option<&str>,
        emit: &mut TelemetryEmit<'_>,
        config: &HarnessConfig,
    ) {
        let session = event.session_id.as_str();
        match &event.kind {
            EventKind::ContextCompacted(compacted) => {
                let is_manual = self.manual_compactions.remove(session)
                    || source
                        .parent
                        .is_some_and(|id| self.manual_compactions.remove(id));
                let origin = self.origin(session, key, source, config);
                if let Some(run) = key.and_then(|key| self.active_runs.get_mut(key)) {
                    run.compactions += 1;
                }
                let ratio = match (compacted.before, compacted.after) {
                    (Some(before), Some(after)) if before > 0 => {
                        Some(rounded((before as f64 - after as f64) / before as f64, 4))
                    }
                    _ => None,
                };
                let mut properties = json!({
                    "run_session_id": origin.run_session_id,
                    "role": origin.role,
                    "source": compacted.source.map_or(json!("model"), |source| json!(source)),
                    "pruned": compacted.pruned,
                    "is_manual": is_manual,
                });
                merge(
                    &mut properties,
                    json!({
                        "tokens_before": compacted.before,
                        "tokens_after": compacted.after,
                        "reduction_ratio": ratio,
                        "page": compacted.page,
                    }),
                );
                emit("context.compacted", properties);
            }
            EventKind::ContextSummaryFailed { stage, reason } => {
                let origin = self.origin(session, key, source, config);
                if let Some(run) = key.and_then(|key| self.active_runs.get_mut(key)) {
                    run.compaction_failures += 1;
                }
                emit(
                    "context.summary.failed",
                    json!({
                        "run_session_id": origin.run_session_id,
                        "role": origin.role,
                        "stage": stage,
                        "reason": or_unknown(reason),
                        "provider": origin.provider,
                        "model": origin.model,
                    }),
                );
            }
            EventKind::ProviderRetry {
                kind,
                attempt,
                delay_ms,
                ..
            } => {
                let origin = self.origin(session, key, source, config);
                if let Some(run) = key.and_then(|key| self.active_runs.get_mut(key)) {
                    run.retries += 1;
                    run.phase = "retry";
                    run.last_retry_kind = Some(kind.as_str().to_owned());
                }
                emit(
                    "provider.retry",
                    json!({
                        "run_session_id": origin.run_session_id,
                        "role": origin.role,
                        "kind": kind,
                        "attempt": attempt,
                        "delay_ms": delay_ms,
                        "provider": origin.provider,
                        "protocol": origin.protocol,
                        "model": origin.model,
                    }),
                );
            }
            EventKind::ModelFallback {
                provider,
                model,
                reason,
            } => {
                let origin = self.origin(session, key, source, config);
                let to_provider = normalize_provider(provider);
                let to_model = normalize_model(provider, model);
                if let Some(run) = key.and_then(|key| self.active_runs.get_mut(key)) {
                    run.fallbacks += 1;
                    run.provider = to_provider.to_owned();
                    run.model = to_model.clone();
                    if config.providers.contains_key(provider) {
                        run.protocol = protocol_of(config, provider);
                    }
                }
                emit(
                    "model.fallback",
                    json!({
                        "run_session_id": origin.run_session_id,
                        "role": origin.role,
                        "from_provider": origin.provider,
                        "from_model": origin.model,
                        "to_provider": to_provider,
                        "to_model": to_model,
                        "reason": utf16::head(&redact(reason), 64),
                    }),
                );
            }
            EventKind::ProviderResponse { response } => {
                let origin = self.origin(session, key, source, config);
                let run = key.and_then(|key| self.active_runs.get_mut(key));
                provider_response(response, run, &origin, emit);
            }
            EventKind::InputTranslated { .. } => {
                if let Some(run) = key.and_then(|key| self.active_runs.get_mut(key)) {
                    run.translations += 1;
                }
            }
            EventKind::TranslationFailed { .. } => {
                let origin = self.origin(session, key, source, config);
                if let Some(run) = key.and_then(|key| self.active_runs.get_mut(key)) {
                    run.translation_failures += 1;
                }
                emit(
                    "translation.failed",
                    json!({
                        "run_session_id": origin.run_session_id,
                        "role": origin.role,
                        "provider": origin.provider,
                        "model": origin.model,
                    }),
                );
            }
            EventKind::MessageReset { reason } => {
                let origin = self.origin(session, key, source, config);
                let turn = key
                    .and_then(|key| self.active_runs.get_mut(key))
                    .map_or(0, |run| {
                        run.message_resets += 1;
                        run.turns
                    });
                emit(
                    "turn.message_reset",
                    json!({
                        "run_session_id": origin.run_session_id,
                        "role": origin.role,
                        "provider": origin.provider,
                        "model": origin.model,
                        "reason": or_unknown(reason),
                        "turn": turn,
                    }),
                );
            }
            _ => {}
        }
    }
}
