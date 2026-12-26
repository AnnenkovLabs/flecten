use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fl_base::Error;
use fl_config::HarnessConfig;
use fl_events::tool::ToolResult;
use fl_observability::{
    CommandOutcome, TelemetryTracker, classify_failure, classify_tool_failure_detail,
    normalize_tool_name, track_command_telemetry,
};
use serde_json::{Value, json};

use crate::support::event;

fn done(ok: bool) -> CommandOutcome<'static> {
    CommandOutcome {
        ok,
        duration_ms: 3.0,
        reply: None,
        error: None,
        provider_failure: None,
    }
}

#[test]
fn follows_a_run_without_its_content() {
    let now = Arc::new(AtomicU64::new(1000));
    let clock = now.clone();
    let mut tracker = TelemetryTracker::new(Box::new(move || clock.load(Ordering::Relaxed) as f64));
    let config = HarnessConfig {
        provider: "anthropic".into(),
        ..HarnessConfig::default()
    };
    let mut captured: Vec<(String, Value)> = Vec::new();
    let mut emit = |name: &str, properties: Value| captured.push((name.to_owned(), properties));

    let feed = |tracker: &mut TelemetryTracker, emit: &mut dyn FnMut(&str, Value), value: Value| {
        tracker.handle_event(&event(value), emit, &config);
    };
    feed(
        &mut tracker,
        &mut emit,
        json!({
            "type": "session.started", "sessionId": "s_1", "provider": "anthropic",
            "model": "claude-sonnet-4-5", "role": "talker", "prompt": "TOP_SECRET", "reasoning": "high",
        }),
    );
    now.store(1250, Ordering::Relaxed);
    feed(
        &mut tracker,
        &mut emit,
        json!({ "type": "turn.started", "sessionId": "s_1", "turn": 1 }),
    );
    feed(
        &mut tracker,
        &mut emit,
        json!({ "type": "message.delta", "sessionId": "s_1", "text": "x" }),
    );
    feed(
        &mut tracker,
        &mut emit,
        json!({
            "type": "tool.started", "sessionId": "s_1",
            "call": { "id": "c1", "name": "terminal", "args": { "command": "rm /secret/path" } },
        }),
    );
    now.store(2000, Ordering::Relaxed);
    let stop = json!({ "type": "stop", "sessionId": "s_1", "mode": "force" });
    track_command_telemetry(&mut tracker, &stop, &done(true), &mut emit, &config);
    feed(
        &mut tracker,
        &mut emit,
        json!({
            "type": "tool.finished", "sessionId": "s_1",
            "call": { "id": "c1", "name": "terminal", "args": {} },
            "result": { "ok": false, "output": "SECRET_OUTPUT", "durationMs": 750, "data": { "exitCode": 1 } },
        }),
    );
    now.store(3000, Ordering::Relaxed);
    feed(
        &mut tracker,
        &mut emit,
        json!({
            "type": "session.finished", "sessionId": "s_1",
            "result": {
                "sessionId": "s_1", "pass": false, "stopReason": "stopped", "summary": "SECRET_SUMMARY",
                "turns": 1, "usage": { "input": 1000, "output": 200, "cached": 800 },
            },
        }),
    );
    let write = json!({ "type": "ide.terminal", "action": "write", "data": "secret" });
    track_command_telemetry(&mut tracker, &write, &done(true), &mut emit, &config);
    let idle = json!({ "type": "stop", "mode": "graceful" });
    track_command_telemetry(&mut tracker, &idle, &done(true), &mut emit, &config);

    let text = format!("{captured:?}");
    for secret in [
        "TOP_SECRET",
        "/secret/path",
        "SECRET_OUTPUT",
        "SECRET_SUMMARY",
    ] {
        assert!(!text.contains(secret), "{secret} leaked");
    }
    let of = |name: &str| {
        captured
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, p)| p)
            .collect::<Vec<_>>()
    };
    assert_eq!(of("run.stopped").len(), 1);
    assert_eq!(of("run.stopped")[0]["active_tool"], "terminal");
    assert_eq!(of("run.stopped")[0]["elapsed_ms"], 1000);
    assert_eq!(of("tool.failed")[0]["error_kind"], "exit_nonzero");
    assert!(of("feature.ide").is_empty());
    let finished = of("run.finished")[0];
    assert_eq!(finished["cache_hit_ratio"], 0.8);
    assert_eq!(finished["ttft_ms"], 250);
    assert_eq!(finished["total_tokens"], 1200);
    assert_eq!(finished["tool_calls_failed"], 1);
    assert_eq!(finished["was_force_stopped"], true);
}

#[test]
fn reports_only_real_response_failures() {
    let mut tracker = TelemetryTracker::new(Box::new(|| 0.0));
    let config = HarnessConfig::default();
    let mut names = Vec::new();
    let response = |outcome: &str, status: &str, requested: bool, tools: u64| {
        event(
            json!({ "type": "provider.response", "sessionId": "s", "response": {
            "protocol": "openai-chat", "status": status, "outcome": outcome, "requested": requested,
            "frames": 0, "invalidFrames": 0, "unsupportedFrames": 0, "textBytes": 0,
            "reasoningBytes": 0, "toolCalls": tools, "usage": "missing", "terminal": true, "durationMs": 1,
        } }),
        )
    };
    for next in [
        response("tool_use", "complete", true, 1),
        response("aborted", "failed", true, 0),
        response("http", "failed", false, 0),
        response("end", "complete", true, 0),
    ] {
        tracker.handle_event(&next, &mut |name, _| names.push(name.to_owned()), &config);
    }
    assert_eq!(names, ["provider.response.failed"]);
}

#[test]
fn classifies_by_type_not_by_message() {
    let missing = classify_failure(&Error::missing_key("openai", "OPENAI_API_KEY"), None);
    assert_eq!(missing.error_kind, "missing_api_key");
    let file = Error::from(std::io::Error::from(std::io::ErrorKind::NotFound));
    let file = classify_failure(&file, None);
    assert_eq!(
        (file.error_kind.as_str(), file.error_code.as_deref()),
        ("os_error", Some("ENOENT"))
    );
    assert_eq!(
        classify_failure(&Error::cancelled(), None).error_kind,
        "aborted"
    );
    assert_eq!(
        classify_failure(&Error::invalid("x"), None).error_kind,
        "invalid_input"
    );
    let mut result = ToolResult::ok(String::new());
    result.ok = false;
    result.data = Some(json!({ "status": 503, "kind": "nonsense" }));
    assert_eq!(
        classify_tool_failure_detail(&result).error_kind,
        "transient"
    );
    assert_eq!(normalize_tool_name("mcp_server_thing"), "mcp");
    assert_eq!(normalize_tool_name("my_tool"), "module_tool");
}
