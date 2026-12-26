use std::sync::Arc;

use fl_base::Error;
use fl_base::testing::temp_dir;
use fl_config::HarnessConfig;
use fl_observability::{DiagnosticsRuntime, redact_deep};
use serde_json::json;

use crate::support::{event, server};

#[tokio::test]
async fn keeps_operational_evidence_without_content() {
    let dir = temp_dir();
    let runtime = Arc::new(DiagnosticsRuntime::new(&dir));
    runtime.record(&event(
        json!({ "type": "message.delta", "sessionId": "s_trace", "text": "private prompt" }),
    ));
    runtime.record(&event(json!({
        "type": "tool.finished", "sessionId": "s_trace",
        "call": { "id": "c1", "name": "read", "args": { "path": "private-path" } },
        "result": { "ok": true, "output": "private file content", "durationMs": 5 },
    })));
    runtime.record(&event(json!({
        "type": "worker.event", "sessionId": "s_trace",
        "event": {
            "type": "provider.retry", "sessionId": "s_trace_worker", "kind": "network",
            "attempt": 2, "delayMs": 400, "until": 900, "reason": "retryable network failure",
        },
    })));
    runtime.record(&event(json!({
        "type": "error", "sessionId": "s_trace", "code": "tool_failed",
        "message": "failure sk-abcdefghijk",
    })));
    let config = HarnessConfig::default();
    let config_path = dir.join("custom.json");
    let bundle = runtime.bundle(&config, &config_path).await.unwrap();
    let text = std::fs::read_to_string(&bundle.path).unwrap();
    assert!(text.contains("custom.json") && text.contains("\"tool.finished\": 1"));
    let directory = bundle.path.parent().unwrap();
    let journal = std::fs::read_to_string(directory.join("events.jsonl")).unwrap();
    let errors = std::fs::read_to_string(directory.join("recent-errors.jsonl")).unwrap();
    assert!(journal.contains("s_trace_worker") && journal.contains("\"attempt\":2"));
    assert!(journal.contains("\"durationMs\":5}"));
    for text in [&text, &journal, &errors] {
        for secret in [
            "private prompt",
            "private-path",
            "private file content",
            "sk-abcdefghijk",
        ] {
            assert!(!text.contains(secret), "{secret} leaked");
        }
    }
    runtime
        .crash(&Error::internal("crash sk-abcdefghijk"))
        .await;
    let crash = std::fs::read_to_string(directory.join("crash.json")).unwrap();
    assert!(crash.contains("crash") && !crash.contains("sk-abcdefghijk"));
}

#[tokio::test]
async fn posts_counters_only_after_opt_in() {
    let (url, bodies) = server(200).await;
    let dir = temp_dir();
    let runtime = DiagnosticsRuntime::new(&dir);
    let mut config = HarnessConfig::default();
    config.telemetry.enabled = false;
    config.telemetry.endpoint = Some(url);
    runtime.telemetry(&config).await.unwrap();
    assert!(bodies.lock().unwrap().is_empty());
    config.telemetry.enabled = true;
    runtime.telemetry(&config).await.unwrap();
    let bodies = bodies.lock().unwrap();
    let mut keys: Vec<_> = bodies[0].as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["metrics", "platform", "schemaVersion", "version"]);
}

#[test]
fn masks_credentials_by_name_and_stops_at_depth() {
    let redacted = redact_deep(&json!({
        "Headers": { "x": "y" }, "api_key": "k", "max_tokens": 5,
        "a": { "b": { "c": { "d": { "e": { "f": { "g": { "h": { "i": { "j": 1 } } } } } } } } },
    }));
    assert_eq!(redacted["Headers"], "[redacted]");
    assert_eq!(redacted["api_key"], "[redacted]");
    assert_eq!(redacted["max_tokens"], 5);
    assert!(redacted.to_string().contains("[truncated]"));
}

#[test]
fn a_panic_leaves_a_report_without_secrets() {
    let dir = temp_dir();
    let runtime = Arc::new(DiagnosticsRuntime::new(&dir));
    runtime.monitor_panics();
    let failed = std::thread::spawn(|| panic!("rejected operation sk-abcdefghijk")).join();
    assert!(failed.is_err());
    let report = std::fs::read_to_string(dir.join(".flecten/diagnostics/crash.json")).unwrap();
    assert!(report.contains("rejected operation") && !report.contains("sk-abcdefghijk"));
}
