//! Commands of a window that are refused, and those that fail only later.

use serde_json::{Value, json};

use crate::provider::{Turn, serve};
use crate::support::{CHAT, Home};

fn too_many() -> Value {
    json!(vec![
        json!({ "start": 0, "path": "a.png", "label": "Image 1" });
        101
    ])
}

#[tokio::test]
async fn what_makes_no_sense_is_refused_before_anything_starts() {
    let provider = serve(Vec::new()).await;
    let home = Home::new(&provider);
    let mut sidecar = home.start();
    let post = |message: Value| json!({ "type": "subagent.message", "sessionId": CHAT, "message": message });
    let direct = json!({ "kind": "direct", "ids": ["parent", "sa_one"] });
    let many = json!({ "kind": "direct", "ids": ["a", "b", "c"] });
    for (command, reason) in [
        (
            json!({ "type": "run", "prompt": "   " }),
            "prompt is required",
        ),
        (
            json!({ "type": "run", "prompt": "hi", "sessionId": "../x" }),
            "sessionId is invalid",
        ),
        (
            json!({ "type": "run", "prompt": "hi", "difficulty": "impossible" }),
            "difficulty",
        ),
        (
            json!({ "type": "run", "prompt": "hi", "inlineImages": too_many() }),
            "inlineImages",
        ),
        (
            json!({ "type": "sessions.delete", "id": "s1" }),
            "confirm: true is required",
        ),
        (
            json!({ "type": "approval.respond", "id": "a1", "decision": "maybe" }),
            "invalid approval decision",
        ),
        (
            json!({ "type": "stop", "mode": "unknown" }),
            "invalid stop mode",
        ),
        (
            json!({ "type": "stop", "target": "all-models" }),
            "invalid stop target",
        ),
        (
            post(json!({ "text": "Hi", "target": direct, "from": { "id": "parent" } })),
            "from",
        ),
        (post(json!({ "text": "Hi", "target": many })), "target"),
        (post(json!({ "text": " ", "target": direct })), "text"),
        (
            post(json!({ "text": "x".repeat(4001), "target": direct })),
            "text",
        ),
    ] {
        let answer = sidecar.ask(command.clone()).await;
        assert_eq!(answer["ok"], false, "{command}");
        let error = answer["error"].as_str().unwrap();
        assert!(error.contains(reason), "{reason}: {error}");
    }
    assert!(provider.requests.lock().unwrap().is_empty());
    sidecar.end().await;
}

#[tokio::test]
async fn a_message_nobody_waits_for_tells_its_failure_as_an_event() {
    let provider = serve(vec![Turn::Silence]).await;
    let home = Home::new(&provider);
    let mut sidecar = home.start();
    // Refused at once.
    let wrong = json!({ "type": "run", "prompt": "raw", "sessionId": CHAT, "clientId": "window-1",
        "inlineImages": too_many() });
    sidecar.send(wrong.clone()).await;
    let error = sidecar.of("error").await;
    assert_eq!(
        (&error["sessionId"], &error["clientId"]),
        (&json!(CHAT), &json!("window-1")),
        "{error}"
    );
    let mut request = wrong;
    request["requestId"] = "one".into();
    sidecar.send(request).await;
    let answer = sidecar
        .until(|m| m["type"] == "error" || m["requestId"] == "one")
        .await;
    assert_eq!(
        (&answer["requestId"], &answer["ok"]),
        (&json!("one"), &json!(false)),
        "{answer}"
    );

    // Refused by the chat, which is busy.
    let run = json!({ "type": "run", "prompt": "Wait", "sessionId": CHAT, "clientId": "window-1" });
    sidecar.send(run.clone()).await;
    sidecar.of("turn.started").await;
    let mut next = run;
    next["clientId"] = "window-2".into();
    sidecar.send(next).await;
    let error = sidecar.of("error").await;
    assert_eq!(
        (&error["sessionId"], &error["clientId"]),
        (&json!(CHAT), &json!("window-2")),
        "{error}"
    );
    sidecar
        .send(json!({ "type": "stop", "sessionId": CHAT }))
        .await;
    sidecar.finished(CHAT).await;
    assert!(provider.requests.lock().unwrap().len() <= 1);
    sidecar.end().await;
}

#[tokio::test]
async fn a_command_file_works_from_the_moment_it_is_there() {
    let provider = serve(Vec::new()).await;
    let home = Home::new(&provider);
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    sidecar.run(CHAT, "Hello").await;
    let folder = home.project.join(".flecten/commands");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("later.md"), "Added while running: $ARGUMENTS").unwrap();
    let listed = sidecar.get(json!({ "type": "commands.list" })).await;
    assert!(
        listed["commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "later"),
        "{listed}"
    );
    sidecar.run(CHAT, "/later the rest").await;
    let sent = provider.last()["messages"].to_string();
    assert!(sent.contains("Added while running: the rest"), "{sent}");
    sidecar.end().await;
}
