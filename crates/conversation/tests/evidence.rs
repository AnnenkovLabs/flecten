//! What a tool result proves: by which name it is found, and for how long.

use std::sync::{Arc, Mutex};

use fl_events::event::RunRole;
use fl_ports::Tool;
use serde_json::{Value, json};

use crate::support::*;

fn assign() -> Turn {
    let criterion =
        |id: &str| json!({ "id": id, "description": id, "evidenceRequirement": "tool_result" });
    let assignment = json!({
        "objective": "Change it and test it.",
        "userConstraints": [],
        "expectedOutputs": ["The change"],
        "acceptanceCriteria": [criterion("change"), criterion("test")],
    });
    let args = json!({ "operation": "start", "assignment": assignment });
    call("start", "worker", args)
}

/// Reports both criteria at once with these references. The provider uses one id for everything.
fn report(change: &str, test: &str) -> Turn {
    let met = |id: &str, call: &str| {
        json!({ "criterionId": id, "status": "met", "evidence": {
            "kind": "tool_result", "callId": call, "statement": "Seen.",
        } })
    };
    let reports = [met("change", change), met("test", test)];
    call(
        "call_0",
        "criterion",
        json!({ "operation": "report", "reports": reports }),
    )
}

fn tools(pause: &Gate) -> Vec<Arc<dyn Tool>> {
    vec![
        tool_of("draw", &[RunRole::Worker]),
        tool_of("bash", &[RunRole::Worker]),
        gated_tool("wait", pause, RunRole::Worker),
    ]
}

fn shown(chat: &Chat, tool: &str) -> String {
    let mut calls = chat.worker("tool.finished").into_iter().rev();
    let found = calls.find_map(|kind| match kind {
        fl_events::EventKind::ToolFinished { call, .. } if call.name == tool => Some(call.id),
        _ => None,
    });
    found.expect("a call")
}

fn evidence(chat: &Chat) -> Vec<Value> {
    let state = chat.acceptance().unwrap();
    let criteria = state.criteria.iter();
    criteria
        .map(|criterion| json!(criterion)["evidence"]["callId"].clone())
        .collect()
}

#[tokio::test]
async fn a_result_is_found_by_its_shown_id_and_by_its_tool_also_when_an_id_is_used_again() {
    let pause = Gate::new();
    let turns = Arc::new(Mutex::new(vec![
        call("call_0", "draw", json!({})),
        call("call_0", "bash", json!({})),
        call("call_0", "wait", json!({})),
    ]));
    let later = turns.clone();
    let worker = Model::new(move |number, _, _| {
        let turn = lock(&later).get(number - 1).cloned();
        Box::pin(async move { Ok(turn.unwrap_or_else(|| summary("Changed."))) })
    });
    let talker = script(vec![assign(), text("I am on it."), summary("Changed.")]);
    let chat = Project::new(&talker, &worker, tools(&pause)).open().await;
    chat.run("Change it").await;
    until("the pause", || chat.worker("tool.started").len() == 3).await;
    let (draw, bash) = (shown(&chat, "draw"), shown(&chat, "bash"));
    assert!(draw.starts_with("w_") && draw != bash);
    lock(&turns).push(report("draw", &bash));
    pause.cancel();
    until("the end", || chat.phase() == "accepted").await;
    assert_eq!(evidence(&chat), [draw, bash]);
}

#[tokio::test]
async fn after_a_restart_what_was_seen_before_the_last_direction_proves_nothing() {
    let never = Gate::new();
    let steer = json!({ "operation": "steer", "message": "Use the other file." });
    let talker = script(vec![
        assign(),
        text("I am on it."),
        call("steer", "worker", steer),
        text("I passed it on."),
    ]);
    let worker = work(vec![
        call("call_0", "draw", json!({})),
        call("call_1", "bash", json!({})),
        report("draw", "bash"),
        call("call_2", "wait", json!({})),
    ]);
    let chat = Project::new(&talker, &worker, tools(&never)).open().await;
    chat.run("Change it").await;
    until("the reports", || chat.worker("tool.started").len() == 4).await;
    let reports = chat.results(chat.worker("tool.finished"), "criterion");
    assert!(reports[0].ok, "{:?}", reports[0]);
    assert!(evidence(&chat).iter().all(Value::is_string));
    let old = shown(&chat, "draw");
    chat.run("Use the other file").await;
    chat.stop(false).await;
    chat.session.flush().await.unwrap();

    let resume = json!({ "operation": "resume" });
    let talker = script(vec![
        call("resume", "worker", resume),
        text("It goes on."),
        summary("Changed."),
    ]);
    let worker = work(vec![
        report(&old, "bash"),
        call("call_0", "draw", json!({})),
        call("call_0", "bash", json!({})),
        report("draw", "bash"),
        summary("Changed again."),
    ]);
    let project = Project::new(&talker, &worker, tools(&never));
    lock(&project.logs.0).extend(lock(&chat.logs.0).clone());
    let chat = project.open().await;
    chat.run("Take it up again.").await;
    until("the end", || chat.phase() == "accepted").await;
    let reports = chat.results(chat.worker("tool.finished"), "criterion");
    let taken: Vec<_> = reports.iter().map(|result| result.ok).collect();
    assert_eq!(taken, [false, true]);
    assert_eq!(
        evidence(&chat),
        [shown(&chat, "draw"), shown(&chat, "bash")]
    );
}
