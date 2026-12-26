use fl_base::Error;
use fl_base::error::{LimitKind, codes};
use fl_base::testing::temp_dir;
use fl_config::HarnessConfig;
use fl_observability::{
    CommandOutcome, MigrationResult, StartupMetrics, TelemetryOptions, TelemetryRuntime,
    TelemetryTracker, track_command_telemetry,
};
use fl_ports::ProviderFailure;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

use crate::support::{Source, env, event, server};

/// Every expected field is in what was sent under that name.
fn has(sent: &[(String, Value)], name: &str, expected: Value) {
    let found = sent.iter().find(|(n, _)| n == name);
    let (_, properties) = found.unwrap_or_else(|| panic!("no {name} in {sent:?}"));
    for (key, value) in expected.as_object().unwrap() {
        assert_eq!(&properties[key], value, "{name}.{key} in {properties}");
    }
}

#[test]
fn reports_what_went_wrong_inside_a_run() {
    let mut tracker = TelemetryTracker::new(Box::new(|| 1000.0));
    let config = HarnessConfig::default();
    let mut sent: Vec<(String, Value)> = Vec::new();
    let acceptance = json!({
        "taskId": "t1", "revision": 1, "legacy": false, "phase": "unconfirmed", "directions": ["fix it"],
        "assignment": {
            "objective": "secret objective", "userConstraints": [], "expectedOutputs": ["patch"],
            "acceptanceCriteria": [
                { "id": "c1", "description": "passes", "evidenceRequirement": "tool_result" },
                { "id": "c2", "description": "clean", "evidenceRequirement": "model_assertion" },
            ],
        },
        "criteria": [
            { "id": "c1", "status": "met", "evidence": {
                "kind": "tool_result", "callId": "x", "tool": "terminal", "output": "ok", "statement": "ok" } },
            { "id": "c2", "status": "blocked", "reason": "missing secret" },
        ],
    });
    for mut next in [
        json!({ "type": "session.started", "provider": "openai", "model": "gpt-5.1", "role": "worker", "prompt": "SECRET_PROMPT" }),
        json!({ "type": "turn.started", "turn": 2 }),
        json!({ "type": "message.delta", "text": "hi" }),
        json!({ "type": "provider.response", "response": {
            "protocol": "openai-responses", "status": "complete", "outcome": "complete", "frames": 4,
            "invalidFrames": 0, "unsupportedFrames": 0, "textBytes": 0, "reasoningBytes": 0, "toolCalls": 0,
            "usage": "reported", "terminal": true, "durationMs": 310 } }),
        json!({ "type": "provider.retry", "kind": "rate_limit", "attempt": 1, "delayMs": 1000, "until": 2000, "reason": "429" }),
        json!({ "type": "message.reset", "reason": "stream_retry" }),
        json!({ "type": "translation.failed", "message": "bad" }),
        json!({ "type": "hook.finished", "hook": {
            "event": "preToolUse", "index": 0, "source": { "type": "project" }, "ok": false, "blocked": true,
            "durationMs": 12, "exitCode": 2, "timedOut": false } }),
        json!({ "type": "worker.acceptance", "acceptance": acceptance }),
        json!({ "type": "worker.acceptance", "acceptance": acceptance }),
        json!({ "type": "job.finished", "notify": true, "job": {
            "id": "j1", "command": "bun test /secret", "cwd": "/secret", "status": "exited", "pid": 123,
            "startedAt": 1000, "finishedAt": 1045, "durationMs": 45, "exitCode": 1, "signal": null,
            "timedOut": false, "logBytes": 128, "error": null } }),
        json!({ "type": "tool.finished", "call": { "id": "c", "name": "read", "args": {} },
            "result": { "ok": true, "output": "ok", "attempts": 2, "repaired": true, "durationMs": 25 } }),
        json!({ "type": "error", "code": "provider_failed", "message": "raw https://api.secret.test token sk-secret999",
            "reason": "transport_http", "status": 502, "providerCode": "bad_gateway" }),
        json!({ "type": "session.finished", "result": {
            "sessionId": "s", "pass": false, "stopReason": "error", "summary": "failed", "turns": 2,
            "usage": { "input": 100, "output": 10, "cached": 50 } } }),
    ] {
        next["sessionId"] = "s".into();
        tracker.handle_event(
            &event(next),
            &mut |name, p| sent.push((name.into(), p)),
            &config,
        );
    }
    let text = format!("{sent:?}");
    assert!(!text.contains("sk-secret999") && !text.contains("secret objective"));
    has(
        &sent,
        "provider.response.failed",
        json!({ "is_empty_response": true }),
    );
    has(
        &sent,
        "turn.message_reset",
        json!({ "reason": "stream_retry", "turn": 2 }),
    );
    has(
        &sent,
        "hook.failed",
        json!({ "hook_event": "preToolUse", "blocked": true, "exit_code": 2 }),
    );
    assert_eq!(
        sent.iter()
            .filter(|(n, _)| n == "worker.acceptance")
            .count(),
        1
    );
    has(
        &sent,
        "worker.acceptance",
        json!({ "phase": "unconfirmed", "criteria_total": 2, "criteria_met": 1, "criteria_blocked": 1 }),
    );
    has(
        &sent,
        "background_job.finished",
        json!({ "ok": false, "exit_code": 1 }),
    );
    has(
        &sent,
        "run.error",
        json!({
        "reason": "transport_http", "http_status": 502, "provider_code": "bad_gateway", "phase": "retry",
        "turns_so_far": 2, "retries_so_far": 1, "had_first_token": true, "last_retry_kind": "rate_limit",
        "last_response_outcome": "complete" }),
    );
    has(
        &sent,
        "run.finished",
        json!({
        "provider_empty_responses": 1, "message_resets_count": 1, "hooks_executed": 1, "hooks_failed": 1,
        "hooks_blocked": 1, "translation_failures_count": 1, "tool_calls_repaired": 1, "tool_calls_retried": 1 }),
    );
}

#[test]
fn reports_setup_commands_by_their_outcome() {
    let mut tracker = TelemetryTracker::new(Box::new(|| 0.0));
    let config = HarnessConfig::default();
    let mut sent: Vec<(String, Value)> = Vec::new();
    let missing = Error::missing_key("openai", "OPENAI_API_KEY");
    let unavailable = Error::new(codes::PROVIDER_FAILED, "bad").with_status(503);
    let transport = ProviderFailure::Transport {
        reason: "http",
        provider_code: None,
        limit_kind: None,
    };
    let tested = json!({ "result": { "ok": false, "latencyMs": 85, "errorKind": "transport_http", "status": 401 } });
    let probed =
        json!({ "result": { "text": true, "tools": false, "reasoning": true, "latencyMs": 240 } });
    let mcp = json!({ "mcp": [
        { "id": "gh", "state": "ready", "tools": 6 },
        { "id": "db", "state": "failed", "tools": 0, "error": "secret" },
    ] });
    for (input, reply, error, provider) in [
        (
            json!({ "type": "voice.transcribe", "id": "1", "audio": "AAAA" }),
            None,
            Some(&missing),
            None,
        ),
        (
            json!({ "type": "provider.test", "providerId": "openai", "model": "gpt-5.1" }),
            Some(&tested),
            None,
            None,
        ),
        (
            json!({ "type": "model.probe", "provider": "openai", "model": "gpt-5.1" }),
            Some(&probed),
            None,
            None,
        ),
        (json!({ "type": "mcp.reconnect" }), Some(&mcp), None, None),
        (
            json!({ "type": "provider.discover", "protocol": "openai-chat" }),
            None,
            Some(&unavailable),
            Some(transport),
        ),
    ] {
        let outcome = CommandOutcome {
            ok: error.is_none(),
            duration_ms: 90.0,
            reply,
            error,
            provider_failure: provider,
        };
        track_command_telemetry(
            &mut tracker,
            &input,
            &outcome,
            &mut |name, p| sent.push((name.into(), p)),
            &config,
        );
    }
    has(
        &sent,
        "command.failed",
        json!({ "command": "voice.transcribe", "subsystem": "voice", "error_kind": "missing_api_key" }),
    );
    has(
        &sent,
        "provider.tested",
        json!({ "ok": false, "error_kind": "transport_http", "http_status": 401 }),
    );
    has(
        &sent,
        "model.probed",
        json!({ "ok": true, "supports_text": true, "supports_tools": false, "supports_reasoning": true }),
    );
    has(
        &sent,
        "mcp.health",
        json!({ "trigger": "reconnect", "servers_total": 2, "mcp_ready_count": 1, "mcp_failed_count": 1, "mcp_tools_count": 6 }),
    );
    has(
        &sent,
        "provider.discovered",
        json!({ "ok": false, "error_kind": "transport_http", "http_status": 503 }),
    );
}

#[tokio::test]
async fn a_failed_migration_says_which_limit() {
    let (url, bodies) = server(200).await;
    let dir = temp_dir();
    let mut config = HarnessConfig::default();
    config.telemetry.endpoint = Some(url);
    let runtime = TelemetryRuntime::new(TelemetryOptions {
        cwd: dir.to_path_buf(),
        source: Arc::new(Source(Mutex::new(config))),
        env: Some(env(&[
            ("FLECTEN_POSTHOG_API_KEY", "phc_test"),
            ("FLECTEN_TELEMETRY", "1"),
        ])),
        flush_interval: Some(std::time::Duration::ZERO),
    });
    runtime.record_startup(StartupMetrics {
        startup_ms: 50.0,
        ..Default::default()
    });
    let limit = Error::new(codes::PROVIDER_LIMIT, "limit").with_detail(fl_base::error::Limit {
        kind: LimitKind::Rate,
        reset_at: Some(10),
    });
    runtime.record_migration(MigrationResult {
        ok: false,
        duration_ms: 12.0,
        error: Some(&limit),
    });
    runtime.shutdown().await;
    let sent: Vec<(String, Value)> = bodies
        .lock()
        .unwrap()
        .iter()
        .flat_map(|body| body["batch"].as_array().unwrap().clone())
        .map(|item| {
            (
                item["event"].as_str().unwrap().into(),
                item["properties"].clone(),
            )
        })
        .collect();
    has(
        &sent,
        "storage.migration.failed",
        json!({ "duration_ms": 12, "error_kind": "provider_limit", "limit_kind": "rate" }),
    );
}

#[test]
fn a_stopped_tool_is_counted_and_not_reported_as_failed() {
    let mut tracker = TelemetryTracker::new(Box::new(|| 0.0));
    let mut sent: Vec<(String, Value)> = Vec::new();
    let finished = json!({
        "type": "tool.finished", "sessionId": "s", "call": { "id": "c", "name": "read", "args": {} },
        "result": { "ok": false, "output": "", "error": "stopped", "data": { "errorKind": "aborted", "aborted": true } },
    });
    let config = HarnessConfig::default();
    tracker.handle_event(
        &event(finished),
        &mut |name, p| sent.push((name.into(), p)),
        &config,
    );
    has(
        &sent,
        "tool.executed",
        json!({ "tool": "read", "ok": false, "error_kind": "aborted" }),
    );
    assert!(sent.iter().all(|(name, _)| name != "tool.failed"));
}
