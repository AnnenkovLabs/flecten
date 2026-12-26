//! What a finished command says about which features are used.

use fl_base::Error;
use fl_config::HarnessConfig;
use fl_ports::ProviderFailure;
use serde_json::{Value, json};

use crate::TelemetryEmit;
use crate::classify::classify_failure;
use crate::command_health::command_health;
use crate::command_surfaces::surface_feature;
use crate::sanitize::{normalize_model, normalize_provider};
use crate::tracker::TelemetryTracker;
use crate::value::{merge, whole_ms};

/// How a command ended.
pub struct CommandOutcome<'a> {
    pub ok: bool,
    pub duration_ms: f64,
    pub reply: Option<&'a Value>,
    pub error: Option<&'a Error>,
    /// What the provider layer knows about `error`.
    pub provider_failure: Option<ProviderFailure>,
}

pub(crate) fn field<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str)
}

fn filled<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    field(input, key).filter(|text| !text.is_empty())
}

fn count(value: Option<&Value>) -> usize {
    value.and_then(Value::as_array).map_or(0, Vec::len)
}

/// Reports the health and the feature a command stands for.
pub fn track_command_telemetry(
    tracker: &mut TelemetryTracker,
    input: &Value,
    outcome: &CommandOutcome<'_>,
    emit: &mut TelemetryEmit<'_>,
    config: &HarnessConfig,
) {
    let kind = field(input, "type").unwrap_or_default();
    let session = filled(input, "sessionId");
    let failure = outcome
        .error
        .filter(|_| !outcome.ok)
        .map(|error| classify_failure(error, outcome.provider_failure.clone()));
    let failure = failure.or_else(|| {
        (!outcome.ok).then(|| crate::classify::FailureClassification {
            error_kind: "runtime_error".to_owned(),
            error_name: Some("Error".to_owned()),
            ..Default::default()
        })
    });
    command_health(kind, input, outcome, failure.as_ref(), emit, config);
    let ok = outcome.ok;
    let feature = |emit: &mut TelemetryEmit<'_>, event: &str, mut properties: Value| {
        if let Some(failure) = &failure {
            merge(
                &mut properties,
                json!({
                    "error_kind": failure.error_kind,
                    "error_code": failure.error_code,
                    "http_status": failure.http_status,
                }),
            );
        }
        emit(event, properties);
    };
    match kind {
        "stop" => {
            let mode = if field(input, "mode") == Some("force") {
                "force"
            } else {
                "graceful"
            };
            let to_worker = field(input, "target") == Some("worker");
            let runs = tracker.find_runs(session, to_worker);
            let runs = || runs.iter().filter_map(|key| tracker.active_runs.get(key));
            let Some(primary) = runs()
                .find(|run| !run.active_tools.is_empty())
                .or_else(|| runs().next())
            else {
                return;
            };
            let tool = primary.active_tools.values().next();
            emit(
                "run.stopped",
                json!({
                    "run_session_id": primary.run_session_id,
                    "mode": mode,
                    "target": if to_worker { "worker" } else { "session" },
                    "elapsed_ms": whole_ms(tracker.now() - primary.started_at),
                    "turns_so_far": primary.turns,
                    "active_tool": tool.map_or("none", |tool| tool.tool.as_str()),
                    "phase": primary.phase,
                    "provider": primary.provider,
                    "model": primary.model,
                }),
            );
            for key in tracker.find_runs(session, to_worker) {
                if let Some(run) = tracker.active_runs.get_mut(&key) {
                    if mode == "force" {
                        run.force_stopped = true;
                    } else {
                        run.graceful_stopped = true;
                    }
                }
            }
        }
        "tool.cancel" => {
            let active = filled(input, "callId").and_then(|id| tracker.find_tool(id));
            emit(
                "tool.cancelled",
                json!({
                    "tool": active.map_or("unknown", |(_, tool)| tool.tool.as_str()),
                    "elapsed_ms": active.map_or(json!(0), |(_, tool)| {
                        whole_ms(tracker.now() - tool.started_at)
                    }),
                    "role": active.map_or("single", |(run, _)| run.role),
                    "ok": ok,
                }),
            );
        }
        "subagent.stop" => {
            feature(
                emit,
                "feature.subagent",
                json!({ "action": "manual_stop", "ok": ok }),
            );
        }
        // One dictation is one event, not one per live pass.
        "voice.transcribe" | "voice.prepare" | "voice.cancel"
            if input.get("live") != Some(&Value::Bool(true)) =>
        {
            let empty = json!({});
            let destination = input.get("destination").unwrap_or(&empty);
            let configured = config.voice.as_ref();
            // Only local speech has something to download; the setting may not be saved yet.
            let engine = field(destination, "engine")
                .map(|engine| json!(engine))
                .or_else(|| (kind == "voice.prepare").then(|| json!("local")))
                .or_else(|| {
                    configured
                        .and_then(|voice| voice.engine)
                        .map(|engine| json!(engine))
                })
                .unwrap_or_else(|| json!("api"));
            let language = field(destination, "language")
                .map(|language| json!(language))
                .or_else(|| configured.map(|voice| json!(voice.language)))
                .unwrap_or_else(|| json!("auto"));
            let audio = filled(input, "audio")
                .map(|audio| (fl_base::utf16::len(audio) as f64 * 0.75 / 1024.0).round() as u64);
            let mut properties = json!({
                "action": &kind["voice.".len()..],
                "engine": engine,
                "language": language,
                "duration_ms": whole_ms(outcome.duration_ms),
                "ok": ok,
            });
            merge(&mut properties, json!({ "audio_kb": audio }));
            feature(emit, "feature.voice", properties);
        }
        "sessions.edit" | "sessions.branch" | "sessions.fork" => {
            let action = &kind["sessions.".len()..];
            feature(
                emit,
                "feature.branch",
                json!({ "action": action, "ok": ok }),
            );
        }
        "twin.train" | "twin.teach" | "twin.configure" | "twin.review" => {
            let mut properties = json!({ "action": &kind["twin.".len()..], "ok": ok });
            let enabled = input.get("enabled").and_then(Value::as_bool);
            merge(
                &mut properties,
                json!({ "enabled": enabled.filter(|_| kind == "twin.configure") }),
            );
            feature(emit, "feature.twin", properties);
        }
        "checkpoint.restore" | "checkpoint.diff" => {
            let is_restore = kind == "checkpoint.restore";
            let mut properties = json!({
                "action": if is_restore { "restore" } else { "diff" },
                "target": field(input, "target").unwrap_or("before"),
                "ok": ok,
            });
            if is_restore {
                let restore = outcome.reply.and_then(|reply| reply.get("restore"));
                let part = |key: &str| count(restore.and_then(|restore| restore.get(key)));
                merge(
                    &mut properties,
                    json!({
                        "files_restored": part("restored") + part("removed"),
                        "had_conflicts": part("skipped") > 0,
                    }),
                );
            }
            feature(emit, "feature.checkpoint", properties);
        }
        "steer" | "queue.add" => {
            let has = |key: &str| count(input.get(key)) > 0;
            feature(
                emit,
                "feature.queue",
                json!({
                    "mode": if kind == "steer" { "steer" } else { "queue" },
                    "has_attachments": has("attachments"),
                    "has_contexts": has("contexts"),
                    "ok": ok,
                }),
            );
        }
        "context.compact" => {
            if let Some(session) = session {
                tracker.manual_compactions.insert(session.to_owned());
            }
            feature(
                emit,
                "feature.session",
                json!({ "action": "compact", "ok": ok }),
            );
        }
        "sessions.export" | "sessions.delete" => {
            let action = &kind["sessions.".len()..];
            feature(
                emit,
                "feature.session",
                json!({ "action": action, "ok": ok }),
            );
        }
        "access.set" => {
            let mode = field(input, "mode").unwrap_or("unknown");
            feature(
                emit,
                "feature.session",
                json!({ "action": "access_set", "access_mode": mode, "ok": ok }),
            );
        }
        "model.set" => {
            let provider = field(input, "provider").unwrap_or(&config.provider);
            let model = field(input, "model").unwrap_or(&config.model);
            let mut properties = json!({
                "action": "model_set",
                "scope": if session.is_some() { "session" } else { "global" },
                "provider": normalize_provider(provider),
                "model": normalize_model(provider, model),
                "ok": ok,
            });
            merge(
                &mut properties,
                json!({ "reasoning": filled(input, "reasoning") }),
            );
            feature(emit, "feature.session", properties);
        }
        "trust.accept" | "trust.reject" => {
            let action = if kind == "trust.accept" {
                "trust_accept"
            } else {
                "trust_reject"
            };
            feature(
                emit,
                "feature.session",
                json!({ "action": action, "ok": ok }),
            );
        }
        "settings.save" => {
            let properties = json!({ "action": "settings_save", "ok": ok });
            feature(emit, "feature.session", properties);
        }
        _ => {
            if let Some((event, properties)) = surface_feature(kind, input, ok) {
                feature(emit, event, properties);
            }
        }
    }
}
