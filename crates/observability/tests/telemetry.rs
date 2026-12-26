use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_config::HarnessConfig;
use fl_observability::{
    StartupMetrics, TelemetryOptions, TelemetryRuntime, configured_access_mode,
};
use serde_json::{Value, json};

use crate::support::{Source, env, server};

fn runtime(source: &Arc<Source>, cwd: &std::path::Path, profile: &str) -> TelemetryRuntime {
    TelemetryRuntime::new(TelemetryOptions {
        cwd: cwd.to_owned(),
        source: source.clone(),
        env: Some(env(&[
            ("FLECTEN_PROFILE", profile),
            ("FLECTEN_POSTHOG_API_KEY", "phc_test"),
            ("FLECTEN_TELEMETRY", "1"),
        ])),
        flush_interval: Some(Duration::ZERO),
    })
}

fn source(url: &str) -> Arc<Source> {
    let mut config = HarnessConfig::default();
    config.telemetry.endpoint = Some(url.to_owned());
    Arc::new(Source(Mutex::new(config)))
}

fn sent(bodies: &Arc<Mutex<Vec<Value>>>) -> Vec<Value> {
    let bodies = bodies.lock().unwrap();
    bodies
        .iter()
        .flat_map(|body| body["batch"].as_array().unwrap().clone())
        .collect()
}

#[tokio::test]
async fn ships_batches_and_stops_on_opt_out() {
    let (url, bodies) = server(200).await;
    let dir = temp_dir();
    let source = source(&url);
    let runtime = runtime(&source, &dir, dir.to_str().unwrap());
    runtime.init();
    runtime.record_startup(StartupMetrics {
        startup_ms: 88.4,
        ..Default::default()
    });
    let track = |event: &str, properties: Value| {
        runtime.track_client(
            &json!({ "type": "telemetry.track", "event": event, "properties": properties }),
        )
    };
    track("ui.locale", json!({ "locale": "ru" })).unwrap();
    let screen = json!({ "screen": "agent", "surface": "thread", "layout": "focus", "viewport_bucket": "standard" });
    track("ui.screen_viewed", screen).unwrap();
    assert!(track("ui.action", json!({ "action": "nope" })).is_err());
    assert!(track("custom.leak", json!({ "text": "nope" })).is_err());
    let extra = json!({ "screen": "agent", "surface": "thread", "layout": "focus", "viewport_bucket": "standard", "prompt": "secret" });
    assert!(track("ui.screen_viewed", extra).is_err());
    runtime.send_manual().await.unwrap();

    let events = sent(&bodies);
    let names: Vec<_> = events
        .iter()
        .map(|item| item["event"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["app.started", "ui.screen_viewed", "telemetry.ping"]);
    assert_eq!(events[0]["properties"]["startup_ms"], 88);
    assert_eq!(events[0]["properties"]["$process_person_profile"], false);
    assert_eq!(events[1]["properties"]["ui_locale"], "ru");
    assert!(
        events[0]["distinct_id"]
            .as_str()
            .unwrap()
            .starts_with("anon_")
    );

    source.0.lock().unwrap().telemetry.enabled = false;
    runtime.record_command(&json!({ "type": "settings.save" }), true, 5.0, None, None);
    runtime.capture("should.not.send", json!({}));
    let error = runtime.send_manual().await.unwrap_err();
    assert_eq!(error.message, "Telemetry is disabled in settings");
    runtime.shutdown().await;
    assert_eq!(sent(&bodies).len(), 3);
}

#[tokio::test]
async fn a_rotation_elsewhere_shares_nothing_with_the_old_id() {
    let (url, bodies) = server(200).await;
    let (profile, cwd) = (temp_dir(), temp_dir());
    let profile = profile.to_str().unwrap().to_owned();
    let source = source(&url);
    let first = runtime(&source, &cwd, &profile);
    let second = runtime(&source, &cwd, &profile);
    first.init();
    second.init();
    let before = first.status().distinct_id.unwrap();
    second.send_manual().await.unwrap();
    let after = first.rotate_id().unwrap().distinct_id.unwrap();
    assert_ne!(before, after);
    second.send_manual().await.unwrap();
    let events = sent(&bodies);
    assert_eq!(events[0]["distinct_id"], before);
    assert_eq!(events[1]["distinct_id"], after);
    assert_ne!(
        events[0]["properties"]["app_session_id"],
        events[1]["properties"]["app_session_id"]
    );
}

#[tokio::test]
async fn diagnostics_and_usage_have_their_own_switch() {
    let (url, bodies) = server(200).await;
    let dir = temp_dir();
    let source = source(&url);
    let runtime = runtime(&source, &dir, dir.to_str().unwrap());
    runtime.init();
    let screen = json!({ "screen": "agent", "surface": "thread", "layout": "focus", "viewport_bucket": "standard" });
    let mut before = 0;
    for (diagnostics, usage, expected) in [
        (true, false, vec!["tool.failed", "telemetry.ping"]),
        (false, true, vec!["ui.screen_viewed", "telemetry.ping"]),
        (false, false, Vec::new()),
    ] {
        {
            let telemetry = &mut source.0.lock().unwrap().telemetry;
            telemetry.diagnostics = Some(diagnostics);
            telemetry.usage = Some(usage);
        }
        let active = diagnostics || usage;
        let status = json!(runtime.status());
        assert_eq!(status["active"], active);
        assert_eq!(
            (&status["diagnostics"], &status["usage"]),
            (&json!(diagnostics), &json!(usage))
        );
        runtime.capture("tool.failed", json!({ "tool": "bash" }));
        let viewed =
            json!({ "type": "telemetry.track", "event": "ui.screen_viewed", "properties": screen });
        runtime.track_client(&viewed).unwrap();
        match runtime.send_manual().await {
            Ok(_) => assert!(active),
            Err(error) => assert_eq!(
                (active, error.message.as_str()),
                (false, "Telemetry is disabled in settings")
            ),
        }
        let events = sent(&bodies);
        let names: Vec<_> = events[before..]
            .iter()
            .map(|item| item["event"].as_str().unwrap())
            .collect();
        assert_eq!(names, expected);
        before = events.len();
    }
}

#[test]
fn an_access_mode_is_named_only_where_every_field_fits() {
    let mut config = fl_config::default_config();
    assert_eq!(configured_access_mode(&config).as_str(), "agent");
    assert_eq!(config.permissions.external_path.as_str(), "ask");
    assert!(config.sandbox.allow_network);
    config.sandbox.allow_network = false;
    assert_eq!(configured_access_mode(&config).as_str(), "custom");
}
