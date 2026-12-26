//! Whether providers, the catalog and servers work, as commands find out.

use fl_config::HarnessConfig;
use serde_json::{Value, json};

use crate::TelemetryEmit;
use crate::classify::{FailureClassification, safe_code_token};
use crate::commands::{CommandOutcome, field};
use crate::sanitize::{normalize_model, normalize_provider};
use crate::tracker::protocol_of;
use crate::value::{merge, whole_ms};

fn subsystem(kind: &str) -> &str {
    let Some((prefix, _)) = kind
        .split_once('.')
        .filter(|(prefix, _)| !prefix.is_empty())
    else {
        return kind;
    };
    match prefix {
        "files" => "ide",
        "trust" => "security",
        "context" if kind == "context.pull-request" => "extension",
        other => other,
    }
}

/// Counts of server states, never their names.
pub(crate) fn summarize_mcp_health(servers: impl Iterator<Item = (String, bool, u64)>) -> Value {
    let (mut total, mut ready, mut failed, mut degraded, mut pending, mut tools) =
        (0, 0, 0, 0, 0, 0);
    for (state, needs_sign_in, tool_count) in servers {
        total += 1;
        match state.as_str() {
            "ready" => ready += 1,
            "failed" => failed += 1,
            "degraded" => degraded += 1,
            _ => {}
        }
        pending += i32::from(needs_sign_in);
        tools += tool_count;
    }
    json!({
        "servers_total": total,
        "mcp_ready_count": ready,
        "mcp_failed_count": failed,
        "mcp_degraded_count": degraded,
        "mcp_oauth_pending_count": pending,
        "mcp_tools_count": tools,
    })
}

pub(crate) fn command_health(
    kind: &str,
    input: &Value,
    outcome: &CommandOutcome<'_>,
    failure: Option<&FailureClassification>,
    emit: &mut TelemetryEmit<'_>,
    config: &HarnessConfig,
) {
    let duration = whole_ms(outcome.duration_ms);
    if let Some(failure) = failure {
        let mut properties = json!({
            "command": kind,
            "subsystem": subsystem(kind),
            "duration_ms": duration,
        });
        merge(&mut properties, json!(failure));
        emit("command.failed", properties);
    }
    let ok = outcome.ok;
    let result = outcome
        .reply
        .and_then(|reply| reply.get("result"))
        .filter(|r| r.is_object());
    let get = |key: &str| result.and_then(|result| result.get(key));
    let flag = |value: Option<&Value>| value == Some(&Value::Bool(true));
    let size = |key: &str| get(key).and_then(Value::as_array).map_or(0, Vec::len);
    let latency = get("latencyMs")
        .and_then(Value::as_f64)
        .map_or_else(|| duration.clone(), whole_ms);
    let error_kind = failure.map(|failure| failure.error_kind.clone());
    let model = || field(input, "model").unwrap_or(&config.model);
    let (event, mut properties, extra) = match kind {
        "provider.test" | "provider.reauthorize" => {
            let provider = field(input, "providerId")
                .or_else(|| field(input, "id"))
                .unwrap_or(&config.provider);
            let is_ok = ok && flag(get("ok"));
            let status = get("status")
                .filter(|status| status.is_number())
                .cloned()
                .or_else(|| failure.and_then(|f| f.http_status).map(Value::from));
            let probe_kind = get("errorKind")
                .and_then(Value::as_str)
                .map(safe_code_token);
            let kind_of_failure = probe_kind.or_else(|| {
                (!is_ok).then(|| {
                    error_kind
                        .clone()
                        .unwrap_or_else(|| "probe_failed".to_owned())
                })
            });
            (
                "provider.tested",
                json!({
                    "provider": normalize_provider(provider),
                    "protocol": protocol_of(config, provider),
                    "model": normalize_model(provider, model()),
                    "ok": is_ok,
                    "latency_ms": latency,
                    "is_draft": field(input, "draftToken").is_some_and(|t| !t.is_empty()),
                    "is_reauthorize": kind == "provider.reauthorize",
                }),
                json!({ "error_kind": kind_of_failure, "http_status": status }),
            )
        }
        "model.probe" => {
            let provider = field(input, "provider").unwrap_or(&config.provider);
            (
                "model.probed",
                json!({
                    "provider": normalize_provider(provider),
                    "protocol": protocol_of(config, provider),
                    "model": normalize_model(provider, model()),
                    "ok": ok,
                    "supports_text": flag(get("text")),
                    "supports_tools": flag(get("tools")),
                    "supports_reasoning": flag(get("reasoning")),
                    "latency_ms": latency,
                }),
                json!({ "error_kind": error_kind }),
            )
        }
        "provider.discover" => (
            "provider.discovered",
            json!({
                "protocol": field(input, "protocol").unwrap_or("unknown"),
                "ok": ok,
                "models_count": get("models").and_then(Value::as_object).map_or(0, |m| m.len()),
                "warnings_count": size("warnings"),
                "duration_ms": duration,
            }),
            json!({ "error_kind": error_kind, "http_status": failure.and_then(|f| f.http_status) }),
        ),
        "provider.actualize" => {
            let provider = field(input, "id").unwrap_or(&config.provider);
            let probe = |key: &str| flag(get("probe").and_then(|probe| probe.get(key)));
            (
                "provider.actualized",
                json!({
                    "provider": normalize_provider(provider),
                    "ok": ok,
                    "models_count": get("models").filter(|m| m.is_number()).cloned().unwrap_or(0.into()),
                    "added_count": size("added"),
                    "updated_count": size("updated"),
                    "removed_count": size("removed"),
                    "warnings_count": size("warnings"),
                    "probe_text": probe("text"),
                    "probe_tools": probe("tools"),
                    "duration_ms": duration,
                }),
                json!({ "error_kind": error_kind }),
            )
        }
        "catalog.sync" => (
            "catalog.synced",
            json!({ "ok": ok, "duration_ms": duration }),
            json!({ "error_kind": error_kind }),
        ),
        "mcp.reconnect" => {
            let servers = outcome
                .reply
                .and_then(|reply| reply.get("mcp"))
                .and_then(Value::as_array);
            let mut properties = json!({ "trigger": "reconnect", "ok": ok });
            let servers = servers.into_iter().flatten().map(|server| {
                (
                    field(server, "state").unwrap_or_default().to_owned(),
                    server.get("oauth").is_some_and(|oauth| !oauth.is_null()),
                    server.get("tools").and_then(Value::as_u64).unwrap_or(0),
                )
            });
            merge(&mut properties, summarize_mcp_health(servers));
            (
                "mcp.health",
                properties,
                json!({ "error_kind": error_kind }),
            )
        }
        _ => return,
    };
    merge(&mut properties, extra);
    emit(event, properties);
}
