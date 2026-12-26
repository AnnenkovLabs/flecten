use fl_base::{Error, time};
use fl_events::event::MessageOrigin;
use fl_events::tool::ToolCall;
use fl_events::{Event, EventKind, ToolResult};
use fl_lines::Projection;
use fl_ports::testing::text_turn;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto_services::lines::LinesDecision;
use fl_proto_services::lines_activity::LinesActionBatch;
use serde_json::{Value, json};

use crate::support::{Stage, call, gate, lock, row, say, until};

fn actions(actions: &[Value]) -> LinesActionBatch {
    let now = time::now_ms();
    let actions: Vec<_> = actions
        .iter()
        .map(|action| {
            let mut action = action.clone();
            action["at"] = now.into();
            action["screen"] = "Chat".into();
            action
        })
        .collect();
    let batch = json!({ "device": "desktop", "now": now, "actions": actions });
    serde_json::from_value(batch).unwrap()
}

#[tokio::test]
async fn a_line_reacts_and_sees_what_was_just_pressed() {
    let stage = Stage::new(vec![
        call("heart", "react", json!({ "emoji": "🫶", "done": true })),
        call("two", "react", json!({ "emoji": "🔥🔥" })),
        call("back", "react", json!({ "emoji": "", "done": true })),
    ])
    .await;
    let line = stage.line();
    let pressed = json!({ "kind": "press", "name": "Apply", "role": "button", "region": "Sandbox", "disabled": true });
    let opened = json!({ "kind": "open", "name": "the screen Chat" });
    stage
        .home
        .observe(actions(&[opened, pressed]))
        .await
        .unwrap();
    stage.say(&line, "oh, missed that").await;
    let first = row(&line, |row| row.origin.is_some()).unwrap();
    let seen = first.actions.unwrap();
    assert!(seen.contains("## What they did in Flecten just before"));
    assert!(seen.contains("Chat > Sandbox: pressed the disabled button \"Apply\""));
    assert!(stage.seen().contains("pressed the disabled button"));
    assert!(
        stage
            .seen()
            .contains(&format!("Message id: {}", first.entry.id))
    );
    let reactions = &stage.home.state().unwrap()["lines"][0]["reactions"];
    assert_eq!(reactions, &json!({ first.entry.id.as_str(): "🫶" }));
    assert_eq!(stage.model.requests().len(), 1);

    // The press is not told again, and two emoji are refused.
    stage.say(&line, "why is it grey?").await;
    assert!(
        row(&line, |row| row.origin.is_some())
            .unwrap()
            .actions
            .is_none()
    );
    let refused = stage.result("two").unwrap();
    assert_eq!(refused.error.as_deref(), Some("Send exactly one emoji."));
    let reactions = &stage.home.state().unwrap()["lines"][0]["reactions"];
    assert_eq!(reactions, &json!({ first.entry.id.as_str(): "🫶" }));
    stage.end().await;
}

#[tokio::test]
async fn an_error_shown_to_the_person_wakes_a_line_once() {
    let stage = Stage::new(vec![gate(false)]).await;
    let line = stage.line();
    let failure =
        json!({ "kind": "error", "name": "Provider request failed", "sessionId": "chat-1" });
    stage
        .home
        .observe(actions(std::slice::from_ref(&failure)))
        .await
        .unwrap();
    until("the gate", || {
        row(&line, |row| row.entry.decision == LinesDecision::Skipped).is_some()
    })
    .await;
    assert!(
        stage
            .seen()
            .contains("Error shown to the person: Provider request failed")
    );
    stage.home.observe(actions(&[failure])).await.unwrap();
    // The chat of the line reports its own failures.
    let own = json!({ "kind": "error", "name": "Another one", "sessionId": line.session_id });
    stage.home.observe(actions(&[own])).await.unwrap();
    stage
        .home
        .change(json!({ "awareness": false }))
        .await
        .unwrap();
    let press = json!({ "kind": "press", "name": "Send", "role": "button" });
    stage.home.observe(actions(&[press])).await.unwrap();
    stage.model.push(text_turn("Hi"));
    stage.say(&line, "hello").await;
    assert!(
        row(&line, |row| row.origin.is_some())
            .unwrap()
            .actions
            .is_none()
    );
    assert_eq!(stage.model.requests().len(), 2);
    stage.end().await;
}

#[tokio::test]
async fn the_model_and_reasoning_of_a_line_reach_its_requests() {
    let stage = Stage::new(vec![text_turn("one"), text_turn("two")]).await;
    let line = stage.line();
    stage.say(&line, "one").await;
    let model =
        json!({ "provider": "openai", "model": "big", "reasoning": "high", "variant": "fast" });
    stage
        .home
        .update("lines", json!({ "model": model }))
        .await
        .unwrap();
    stage.say(&line, "two").await;
    let requests = stage.model.requests();
    assert_eq!(requests[0].reasoning, Some(ReasoningEffort::Low));
    assert_eq!(requests[1].reasoning, Some(ReasoningEffort::High));
    assert_eq!(requests[1].model, "big");
    assert_eq!(requests[1].variant.as_deref(), Some("fast"));
    // The memory of the line is its system prompt.
    assert!(requests[1].system.contains("Lines"));
    stage.end().await;
}

#[tokio::test]
async fn a_refused_turn_is_tried_once_more_on_the_fallback_model() {
    let refused = || vec![Err(Error::invalid("No credit."))];
    let stage = Stage::new(vec![refused(), say("hello", &[]), refused()]).await;
    let line = stage.line();
    stage
        .home
        .update("lines", json!({ "fallbackModel": "spare/small" }))
        .await
        .unwrap();
    stage.say(&line, "hi").await;
    let requests = stage.model.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].model, "spare/small");
    let last = row(&line, |row| row.origin.is_some()).unwrap();
    assert_eq!(last.entry.decision, LinesDecision::Spoke);

    stage
        .home
        .update("lines", json!({ "fallbackModel": null }))
        .await
        .unwrap();
    stage.say(&line, "again").await;
    let last = row(&line, |row| row.origin.is_some()).unwrap();
    assert_eq!(last.entry.decision, LinesDecision::Failed);
    stage.end().await;
}

#[tokio::test]
async fn events_carry_where_a_message_came_from_and_hide_private_words() {
    let stage = Stage::new(vec![text_turn("thinking aloud"), say("hello", &[])]).await;
    let line = stage.line();
    stage.say(&line, "hi").await;
    stage.say(&line, "hi again").await;
    let id = row(&line, |row| row.origin.is_some()).unwrap().entry.id;
    let events = lock(&stage.pool.events).clone();
    let started = events.iter().rev().find_map(|event| match &event.kind {
        EventKind::SessionStarted(started) => Some(started.clone()),
        _ => None,
    });
    let started = started.unwrap();
    assert_eq!(started.message_id.as_deref(), Some(id.as_str()));
    assert!(matches!(started.origin, Some(MessageOrigin::Person(_))));
    let private = events.iter().all(|event| match &event.kind {
        EventKind::MessageFinished(message) => message.private == Some(true),
        _ => true,
    });
    assert!(private);
    // In a chat read back from its journal, a call to `say` shows what became of the message.
    let call = ToolCall {
        id: "hello".to_owned(),
        name: "say".to_owned(),
        args: json!({}),
        extra_content: None,
    };
    let result = Box::new(ToolResult::ok(String::new()));
    let read = Event::new(&line.session_id, EventKind::ToolFinished { call, result });
    let shown = Projection::new(&line).apply(read).unwrap();
    let EventKind::ToolFinished { result, .. } = shown.kind else {
        panic!("Another event came out");
    };
    assert_eq!(result.output, "Delivered.");
    let data = result.data.unwrap();
    assert_eq!(data["delivered"], true);
    assert_eq!(data["kind"], "done");
    stage.end().await;
}

#[tokio::test]
async fn the_desktop_tool_works_on_the_screen_only_where_flamewake_is_on() {
    let stage = Stage::new(vec![
        text_turn("one"),
        call(
            "off",
            "desktop",
            json!({ "operation": "do", "text": "Open the mail" }),
        ),
        text_turn(""),
        call(
            "on",
            "desktop",
            json!({ "operation": "do", "text": "Open the mail" }),
        ),
        call("now", "desktop", json!({ "operation": "status" })),
        call(
            "stop",
            "desktop",
            json!({ "operation": "stop", "id": "other" }),
        ),
        text_turn(""),
    ])
    .await;
    let line = stage.line();
    // Without an answer the tool stays and asks again.
    stage.say(&line, "one").await;
    let tools = stage.model.requests()[0].tools.clone();
    assert!(tools.iter().any(|tool| tool.name == "desktop"));
    let off = json!({ "status": "off", "state": null, "tasks": [] });
    *lock(&stage.daemon.flamewake) = Some(off);
    stage.say(&line, "two").await;
    let refused = stage.result("off").unwrap().error.unwrap();
    assert_eq!(
        refused,
        "Flamewake is off. It can be switched on in Settings."
    );
    let on = json!({
        "status": "on",
        "state": { "type": "state", "state": "working", "text": "Opening" },
        "tasks": [
            { "id": "screen", "lineId": "lines", "text": "Open the mail" },
            { "id": "other", "lineId": "release", "text": "Something else" },
        ],
    });
    *lock(&stage.daemon.flamewake) = Some(on);
    stage.say(&line, "three").await;
    assert_eq!(stage.result("on").unwrap().output, "Task id: screen");
    assert_eq!(
        stage.result("now").unwrap().output,
        "working Opening\nscreen: Open the mail"
    );
    assert_eq!(
        stage.result("stop").unwrap().error.unwrap(),
        "Unknown desktop task."
    );
    let asked = lock(&stage.daemon.desktop).clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, "POST /v1/flamewake/tasks");
    assert_eq!(
        asked[0].1,
        json!({ "lineId": "lines", "from": "Lines", "text": "Open the mail" })
    );
    stage.end().await;
}
