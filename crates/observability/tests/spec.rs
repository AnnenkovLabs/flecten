use std::sync::Arc;

use fl_base::Error;
use fl_base::error::{Limit, LimitKind, ProjectLocked, codes};
use fl_base::testing::temp_dir;
use fl_events::tool::ToolResult;
use fl_observability::{
    FlushOptions, PostHogBatchItem, PostHogClient, PostHogOptions, PostHogTarget, classify_failure,
    classify_tool_failure_detail, load_or_create_distinct_id, normalize_model, normalize_provider,
    resolve_posthog_settings, sanitize_properties,
};
use fl_ports::ProviderFailure;
use serde_json::{Value, json};

use crate::support::{env, server};

#[test]
fn a_tool_failure_carries_only_its_kind_and_codes() {
    for (data, expected) in [
        (
            json!({ "timedOut": true }),
            json!({ "error_kind": "timeout" }),
        ),
        (
            json!({ "kind": "sandbox" }),
            json!({ "error_kind": "sandbox" }),
        ),
        (
            json!({ "status": 503 }),
            json!({ "error_kind": "transient", "http_status": 503 }),
        ),
        (
            json!({ "status": 404 }),
            json!({ "error_kind": "client", "http_status": 404 }),
        ),
        (
            json!({ "exitCode": 127 }),
            json!({ "error_kind": "exit_nonzero", "exit_code": 127 }),
        ),
        (
            json!({ "errorCode": "ENOENT" }),
            json!({ "error_kind": "os_error", "errno": "ENOENT" }),
        ),
        (
            json!({ "kind": "hook", "event": "preToolUse" }),
            json!({ "error_kind": "hook", "hook_event": "preToolUse" }),
        ),
        (
            json!({ "kind": "approval", "by": "timeout" }),
            json!({ "error_kind": "approval", "approval_by": "timeout" }),
        ),
    ] {
        let mut result = ToolResult::ok(String::new());
        result.ok = false;
        result.data = Some(data);
        assert_eq!(json!(classify_tool_failure_detail(&result)), expected);
    }
}

#[test]
fn a_failure_names_no_message() {
    let limit = Error::new(codes::PROVIDER_LIMIT, "secret sk-1234").with_detail(Limit {
        kind: LimitKind::FiveHour,
        reset_at: None,
    });
    let locked = Error::new(codes::PROJECT_LOCKED, "/secret/lock").with_detail(ProjectLocked {
        pid: 42,
        path: "/secret/lock".into(),
    });
    let failed = |message: &str| Error::new(codes::PROVIDER_FAILED, message);
    for (found, expected) in [
        (
            classify_failure(&limit, None),
            json!({ "error_kind": "provider_limit", "error_code": "provider_limit", "limit_kind": "five_hour", "error_name": "LimitError" }),
        ),
        (
            classify_failure(&locked, None),
            json!({ "error_kind": "project_locked", "error_name": "ProjectLockedError" }),
        ),
        (
            classify_failure(
                &failed("x"),
                Some(ProviderFailure::Response {
                    outcome: "incomplete".into(),
                }),
            ),
            json!({ "error_kind": "provider_stream", "error_code": "provider_failed", "response_outcome": "incomplete", "retryable": false, "error_name": "ProviderResponseError" }),
        ),
        (
            classify_failure(
                &failed("bearer tok-secret").with_status(429),
                Some(ProviderFailure::Transport {
                    reason: "http",
                    provider_code: Some("rate_limit_exceeded".into()),
                    limit_kind: Some(LimitKind::Rate),
                }),
            ),
            json!({ "error_kind": "transport_http", "error_code": "provider_failed", "http_status": 429, "provider_code": "rate_limit_exceeded", "limit_kind": "rate", "retryable": false, "error_name": "TransportError" }),
        ),
    ] {
        assert_eq!(json!(found), expected);
    }
}

#[test]
fn only_flat_safe_values_and_known_names_leave() {
    let sent = sanitize_properties(json!({
        "ok": true, "count": 42, "secret": "token sk-abcdefghijk123",
        "nested": { "leak": "nope" }, "list": ["nope"], "none": Value::Null,
    }));
    assert_eq!(sent.keys().collect::<Vec<_>>(), ["ok", "count", "secret"]);
    assert!(!sent["secret"].to_string().contains("sk-abcdefghijk123"));
    assert_eq!(normalize_provider("corp-gateway"), "custom");
    assert_eq!(
        normalize_model("anthropic", "claude-sonnet-4-5"),
        "claude-sonnet-4-5"
    );
    assert_eq!(
        normalize_model("corp-gateway", "internal-secret-model"),
        "custom"
    );
}

#[test]
fn the_anonymous_id_lasts_and_survives_a_broken_file() {
    let (profile, cwd) = (temp_dir(), temp_dir());
    let env = env(&[("FLECTEN_PROFILE", profile.to_str().unwrap())]);
    let first = load_or_create_distinct_id(&cwd, &env);
    assert!(first.starts_with("anon_"));
    assert_eq!(load_or_create_distinct_id(&cwd, &env), first);
    let file = profile.join("telemetry-id.json");
    std::fs::write(&file, "{broken json").unwrap();
    let next = load_or_create_distinct_id(&cwd, &env);
    assert_ne!(next, first);
    let stored: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    assert_eq!(stored["distinctId"], next);
}

#[test]
fn telemetry_is_on_by_default_until_the_environment_says_no() {
    let config = fl_config::default_config();
    let on = resolve_posthog_settings(
        &config,
        &env(&[
            ("FLECTEN_POSTHOG_API_KEY", "phc_test"),
            ("FLECTEN_TELEMETRY", "1"),
        ]),
    );
    assert!(on.active);
    assert_eq!(
        on.batch_url.as_deref(),
        Some("https://eu.i.posthog.com/batch/")
    );
    let off = resolve_posthog_settings(
        &config,
        &env(&[
            ("FLECTEN_POSTHOG_API_KEY", "phc_test"),
            ("DO_NOT_TRACK", "1"),
        ]),
    );
    assert!(!off.active && off.disabled_by_env);
}

#[tokio::test]
async fn shutdown_sends_what_arrived_during_a_flush() {
    let (url, bodies) = server(200).await;
    let batch_url = format!("{url}/batch/");
    let client = PostHogClient::new(PostHogOptions {
        target: Box::new(move || {
            Some(PostHogTarget {
                api_key: "phc_local".into(),
                batch_url: batch_url.clone(),
            })
        }),
        flush_interval: Some(std::time::Duration::ZERO),
        batch_size: None,
        max_queue_size: None,
        now_ms: Some(Box::new(|| 0)),
    });
    let item = |event: &str| PostHogBatchItem {
        event: event.into(),
        distinct_id: "d".into(),
        timestamp: "t".into(),
        uuid: "u".into(),
        properties: Default::default(),
    };
    let client = Arc::new(client);
    client.enqueue(item("app.started"));
    let (first, ()) = tokio::join!(client.flush(FlushOptions::default()), async {
        client.enqueue(item("app.shutdown"));
        client.shutdown().await;
    });
    first.unwrap();
    let bodies = bodies.lock().unwrap();
    assert_eq!(bodies[0]["api_key"], "phc_local");
    assert_eq!(bodies[0]["historical_migration"], false);
    let names: Vec<_> = bodies
        .iter()
        .map(|body| body["batch"][0]["event"].clone())
        .collect();
    assert_eq!(names, ["app.started", "app.shutdown"]);
    assert_eq!(client.queue_length(), 0);
}
