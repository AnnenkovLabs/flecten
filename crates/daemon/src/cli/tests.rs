use std::path::Path;

use fl_config::{default_config, parse_config};
use serde_json::json;

use super::acp::{prompt_text, update};
use super::args::{Format, Mode, Options, parse};
use super::atif::{Collected, Trajectory, trajectory};
use super::config::headless_config;

fn options(args: &[&str]) -> Result<Options, String> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    parse(&args, Path::new("/work"))
}

#[test]
fn reads_flags_and_names_what_is_wrong() {
    let read = options(&["--model", "relay/gpt", "fix", "the", "bug"]).unwrap();
    assert_eq!(read.provider.as_deref(), Some("relay"));
    assert_eq!(read.model.as_deref(), Some("gpt"));
    assert_eq!(read.prompt.as_deref(), Some("fix the bug"));
    assert!(read.single_session);
    let read = options(&[
        "-p",
        "Fix bug",
        "--model",
        "anthropic/claude-sonnet-4-5",
        "--output-format",
        "stream-json",
        "--plan",
        "--mode",
        "acp",
    ])
    .unwrap();
    assert_eq!(read.prompt.as_deref(), Some("Fix bug"));
    assert_eq!(read.provider.as_deref(), Some("anthropic"));
    assert_eq!(read.model.as_deref(), Some("claude-sonnet-4-5"));
    assert!(read.plan);
    assert_eq!(
        (read.output_format, read.mode),
        (Format::StreamJson, Mode::Acp)
    );
    let error = |args: &[&str]| options(args).unwrap_err();
    assert_eq!(error(&["--nope"]), "Unknown option: --nope");
    assert_eq!(error(&["--mode", "x"]), "Invalid --mode: \"x\"");
    assert_eq!(
        error(&["--max-turns", "0"]),
        "Invalid --max-turns: expected a positive integer, got \"0\""
    );
}

#[test]
fn benchmark_and_provider_flags_shape_settings_that_load_again() {
    let flags = options(&[
        "--benchmark",
        "--provider",
        "relay",
        "--model",
        "gpt-5.4",
        "--base-url",
        "https://relay.example.com/v1",
        "--api-key",
        "sk-abc",
        "--max-turns",
        "25",
        "--max-cost",
        "5",
        "--timeout",
        "120000",
        "--reasoning",
        "medium",
    ])
    .unwrap();
    let written = headless_config(&default_config(), &flags).unwrap();
    let read = parse_config(written.clone()).unwrap();
    assert!(!read.conversation.enabled);
    assert!(!read.sandbox.enabled);
    assert_eq!(written["permissions"]["destructive"], "allow");
    assert_eq!(written["checkpoints"]["shell"], false);
    assert_eq!(written["telemetry"]["enabled"], false);
    assert_eq!(written["catalog"]["autoRefresh"], false);
    assert_eq!(
        written["skills"],
        json!({ "sources": [], "builtin": false })
    );
    assert_eq!(written["loop"]["maxTurns"], 25);
    assert_eq!(written["budgets"]["maxWallClockMs"], 120_000);
    assert_eq!(read.provider, "relay");
    assert_eq!(read.model, "gpt-5.4");
    assert_eq!(written["providers"]["relay"]["apiKey"], "sk-abc");
}

#[test]
fn builds_a_trajectory_from_the_events_of_a_run() {
    let events: Vec<Collected> = [
        json!({ "type": "session.started", "provider": "anthropic", "model": "m", "prompt": "Fix" }),
        json!({ "type": "message.finished", "text": "Reading", "reasoning": "Check",
            "toolCalls": [{ "id": "t1", "name": "read", "args": { "path": "a" } }] }),
        json!({ "type": "tool.finished", "call": { "id": "t1" },
            "result": { "ok": true, "output": "x" } }),
        json!({ "type": "usage", "usage": { "input": 120, "output": 30, "cached": 40 } }),
        json!({ "type": "budget", "budget": { "spent": { "costUsd": 0.002 } } }),
    ]
    .into_iter()
    .map(|event| Collected {
        event,
        ts: "2026-11-28T12:00:00.000Z".into(),
    })
    .collect();
    let result = json!({ "stopReason": "done", "pass": true, "turns": 1, "summary": "Fixed",
        "usage": { "input": 120, "output": 30, "cached": 40 },
        "budget": { "spent": { "costUsd": 0.002 } } });
    let atif = trajectory(Trajectory {
        session_id: "s",
        provider: "anthropic",
        model: "m",
        prompt: "Fix",
        events: &events,
        result: &result,
    });
    assert_eq!(atif["agent"]["model_name"], "anthropic/m");
    assert_eq!(atif["steps"].as_array().map(Vec::len), Some(2));
    let step = &atif["steps"][1];
    assert_eq!(step["tool_calls"][0]["function_name"], "read");
    assert_eq!(step["observation"]["results"][0]["content"], "x");
    assert_eq!(step["metrics"]["prompt_tokens"], 120);
    assert_eq!(atif["final_metrics"]["total_cost_usd"], 0.002);
    assert_eq!(atif["final_metrics"]["total_steps"], 2);
}

#[test]
fn speaks_the_agent_client_protocol() {
    let blocks = json!({ "prompt": [
        { "type": "text", "text": "one" }, { "type": "image" }, { "type": "text", "text": "two" },
    ] });
    assert_eq!(prompt_text(&blocks), "one\ntwo");
    let event = json!({ "type": "tool.finished", "sessionId": "s", "call": { "id": "c" },
        "result": { "ok": false } });
    let sent = update(&event).unwrap();
    assert_eq!(sent["params"]["update"]["status"], "failed");
    assert!(update(&json!({ "type": "usage" })).is_none());
}

/// The interface, an update and a computer added over SSH all go by this version.
#[test]
fn the_core_has_the_version_of_the_product() {
    let package: serde_json::Value =
        serde_json::from_str(include_str!("../../../../package.json")).unwrap();
    assert_eq!(package["version"], env!("CARGO_PKG_VERSION"));
}
