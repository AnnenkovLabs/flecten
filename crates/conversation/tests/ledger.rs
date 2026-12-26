//! What a chat spent and what its Worker left open are known again after a restart.

use std::sync::Arc;

use fl_conversation::conversation_budget;
use fl_events::{Event, RunStopReason, UsagePrice};
use fl_ports::SessionOptions;
use fl_ports::testing::session_options;
use fl_tools_session::{Registry, RegistryOptions};
use serde_json::{Value, json};

use crate::support::*;

fn event(session: &str, mut fields: Value) -> Event {
    fields["sessionId"] = json!(session);
    serde_json::from_value(fields).expect("an event")
}

fn worker(fields: Value) -> Event {
    let inner = event("chat_worker", fields);
    event("chat", json!({ "type": "worker.event", "event": inner }))
}

fn fixed(cost: f64) -> UsagePrice {
    Arc::new(move |_| Some(cost))
}

fn options() -> SessionOptions {
    let tools = Registry::new(
        Vec::new(),
        RegistryOptions::new(fl_ports::testing::tool_limits()),
    );
    let mut options = session_options(".".as_ref(), script(Vec::new()), tools);
    "local".clone_into(&mut options.provider_id);
    "main".clone_into(&mut options.model);
    options.price = Some(fixed(9.0));
    options.price_for = Some(Arc::new(|_, model| {
        (model == "backup").then(|| fixed(0.03))
    }));
    options
}

#[test]
fn every_request_after_the_last_saved_total_is_counted_at_the_price_of_who_answered() {
    let usage = || json!({ "type": "usage", "usage": { "input": 20, "output": 10, "cached": 0 } });
    let fallback = json!({
        "type": "model.fallback", "provider": "local", "model": "backup", "reason": "limit",
        "from": { "provider": "local", "model": "main" },
    });
    let started = json!({
        "type": "session.started", "provider": "local", "model": "backup", "prompt": "Go",
    });
    let twin = json!({ "type": "twin.activity", "activity": {
        "phase": "prepare", "state": "pass", "emotion": "calm", "voice": "Fine", "instructions": "",
        "entryIds": [], "corrections": 0, "provider": "local", "model": "main",
        "usage": {
            "input": 20, "output": 10, "cached": 0, "missingRequests": 1,
            "charges": [{ "input": 20, "output": 10, "cached": 0, "costUsd": 0.03 }],
        },
    } });
    let unavailable = json!({ "type": "usage.unavailable", "provider": "local", "model": "main" });
    let saved = json!({ "type": "task.budget", "budget": {
        "status": "ok", "spent": { "tokens": 100, "costUsd": 1.0, "wallClockMs": 5 }, "limits": {},
        "accounting": { "status": "reported", "missingRequests": 0, "knownCostUsd": 1.0 },
    } });
    let mut named = usage();
    named["model"] = json!("backup");
    let child = event("child", usage());
    let nested = json!({ "type": "subagent.event", "id": "a", "event": child });
    let table = [
        (vec![event("chat", usage())], 30, 9.0, 0),
        (vec![event("chat", named.clone())], 30, 0.03, 0),
        (vec![worker(fallback), worker(usage())], 30, 0.03, 0),
        // Its session is another one: the route of the Worker says nothing about it.
        (vec![worker(started.clone()), worker(nested)], 30, 9.0, 0),
        (vec![event("chat", twin)], 30, 0.03, 1),
        (
            vec![event("chat", unavailable), event("chat", named)],
            30,
            0.03,
            1,
        ),
        // The saved total holds what came before it, and the route from before it goes on.
        (
            vec![
                worker(started),
                worker(usage()),
                event("chat", saved),
                worker(usage()),
            ],
            130,
            1.03,
            0,
        ),
    ];
    for (events, tokens, cost, missing) in table {
        let view = conversation_budget(&options(), &events).view();
        let view = serde_json::to_value(view).unwrap();
        assert_eq!(view["spent"]["tokens"], tokens, "{events:?}");
        let known = view["accounting"]["knownCostUsd"].as_f64().unwrap();
        assert!((known - cost).abs() < 1e-9, "{known} {events:?}");
        assert_eq!(view["accounting"]["missingRequests"], missing, "{events:?}");
        assert_eq!(view["spent"]["costUsd"].is_null(), missing > 0, "{view}");
    }
}

#[tokio::test]
async fn a_chat_of_one_agent_stays_over_its_limit_after_a_restart() {
    let mut turn = summary("Done.");
    turn.insert(0, usage(20.0, 10.0));
    let limited = |model: &Arc<Model>| {
        let project = Project::single(model, Vec::new());
        let mut options = lock(&project.options);
        options.budgets.max_tokens = Some(25);
        options.price = Some(fixed(0.02));
        drop(options);
        project
    };
    let chat = limited(&script(vec![turn])).open().await;
    chat.run("first").await;
    chat.session.flush().await.unwrap();
    let written = lock(&chat.logs.0).clone();
    let total = written
        .iter()
        .rfind(|event| event.kind.name() == "task.budget");
    let total = serde_json::to_value(total.expect("a total")).unwrap();
    assert_eq!(total["budget"]["spent"]["tokens"], 30);
    assert_eq!(total["budget"]["spent"]["costUsd"], 0.02);

    let model = script(vec![summary("Too much.")]);
    let project = limited(&model);
    lock(&project.logs.0).extend(written);
    let result = project.open().await.run("continue").await;
    assert_eq!(result.stop_reason, RunStopReason::Budget);
    assert!(model.requests().is_empty());
}

#[tokio::test]
async fn unfinished_calls_and_jobs_elsewhere_are_named_to_who_goes_on() {
    let id = "remote-01234567-89ab-cdef-0123-456789abcdef";
    let target =
        json!({ "host": "example.invalid", "port": 22, "cwd": "/work", "python": "python3" });
    let submitted = |data: Value| {
        worker(json!({
            "type": "tool.finished",
            "call": { "id": "submit", "name": "jobs", "args": { "op": "submit" } },
            "result": { "ok": false, "output": "", "data": data },
        }))
    };
    let begun = |id: &str| {
        worker(json!({ "type": "tool.started", "call": {
            "id": id, "name": "bash", "args": { "command": "run-training" },
        } }))
    };
    let lost =
        json!({ "kind": "remote_job", "id": id, "state": "uncertain", "remote": target.clone() });
    let state =
        json!({ "id": id, "argv": ["python3", "train.py"], "cwd": "/work", "status": "running" });
    let found = json!({ "kind": "remote_job", "job": {
        "id": id, "target": target, "directory": "/work/.flecten-jobs/test",
        "argv": ["python3", "train.py"], "state": state,
    } });
    let mut events = vec![begun("train"), submitted(lost)];
    for (status, command) in [
        ("uncertain", Value::Null),
        ("running", json!("python3 train.py")),
    ] {
        let model = script(vec![
            call("s", "worker", json!({ "operation": "status" })),
            text("Ok."),
        ]);
        let project = Project::new(&model, &model, Vec::new());
        lock(&project.logs.0).extend(events.clone());
        let chat = project.open().await;
        let recovery = chat.status().await["worker"]["recovery"].clone();
        assert_eq!(recovery["uncertainEffects"][0]["callId"], "train");
        assert_eq!(recovery["uncertainEffects"][0]["tool"], "bash");
        assert_eq!(recovery["jobs"][0]["id"], id);
        assert_eq!(recovery["jobs"][0]["status"], status);
        assert_eq!(recovery["jobs"][0]["command"], command);
        assert_eq!(recovery["jobs"][0]["remote"]["host"], "example.invalid");
        events.push(submitted(found.clone()));
    }
}
