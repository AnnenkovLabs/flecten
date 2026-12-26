use fl_base::testing::temp_dir;
use fl_ports::SessionLogs;
use fl_session_host::mark_interrupted;
use serde_json::{Value, json};

use crate::support::{event, finished, record, started, storage};

/// Whether a run that a crash cut off after these events may go on without the user.
async fn goes_on(events: &[Value]) -> bool {
    let dir = temp_dir();
    let storage = storage(&dir);
    storage.persist(started("s", "go")).await.unwrap();
    for value in events {
        let mut value = value.clone();
        value["sessionId"] = "s".into();
        storage.persist(event(value)).await.unwrap();
    }
    storage.indexed().await.unwrap();
    let runs = mark_interrupted(&storage, &|_| true).await.unwrap();
    assert_eq!(runs.len(), 1);
    !runs[0].needs_review
}

fn called(calls: &[&str], complete: bool) -> Value {
    let calls: Vec<_> = calls
        .iter()
        .map(|id| json!({ "id": id, "name": "write", "args": {} }))
        .collect();
    json!({
        "type": "message.finished", "text": "", "reasoning": "", "toolCalls": calls,
        "complete": complete,
    })
}

fn tool(kind: &str, id: &str) -> Value {
    json!({
        "type": format!("tool.{kind}"),
        "call": { "id": id, "name": "write", "args": {} },
        "result": { "ok": true, "output": "written" },
    })
}

fn turn(reason: &str) -> Value {
    json!({ "type": "turn.finished", "turn": 1, "reason": reason })
}

#[tokio::test]
async fn a_run_goes_on_only_after_a_known_result_and_an_open_turn() {
    assert!(goes_on(&[]).await);
    assert!(!goes_on(&[called(&["a"], false)]).await);
    assert!(!goes_on(&[called(&["a"], false), tool("started", "a")]).await);
    let done = [
        called(&["a"], false),
        tool("started", "a"),
        tool("finished", "a"),
    ];
    assert!(goes_on(&done).await);
    for (reason, open) in [
        ("end", false),
        ("stopped", false),
        ("page_blocked", false),
        ("tool_use", true),
    ] {
        let events: Vec<_> = done.iter().cloned().chain([turn(reason)]).collect();
        assert_eq!(goes_on(&events).await, open, "{reason}");
    }
    // The end of the work was announced; work that was sent back begins a new turn.
    let sent_back = [called(&[], true), turn("completion_deferred")];
    assert!(!goes_on(&sent_back).await);
    let next = json!({ "type": "turn.started", "turn": 2 });
    assert!(goes_on(&[sent_back[0].clone(), sent_back[1].clone(), next]).await);
}

fn state(more: Value) -> Value {
    let mut state = json!({
        "sessionId": "s", "epoch": "1", "revision": 1, "running": true, "interrupted": false,
        "turns": 1, "phase": "writing", "queue": [], "approvals": [], "jobs": [],
    });
    state
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    json!({ "type": "session.state", "state": state })
}

#[tokio::test]
async fn a_stop_an_open_question_a_refusal_or_an_error_need_the_user() {
    let approval = json!({
        "id": "a", "action": "shell", "tool": "bash", "target": "test", "reason": "review",
        "createdAt": 1, "expiresAt": 2,
    });
    let requested = json!({ "type": "approval.requested", "approval": approval });
    let resolved = |choice: &str| json!({ "type": "approval.resolved", "id": "a", "choice": choice, "by": "user" });
    assert!(goes_on(&[state(json!({}))]).await);
    assert!(goes_on(&[requested.clone(), resolved("allow_once")]).await);
    let budget = json!({ "spent": { "tokens": 1, "costUsd": 1, "wallClockMs": 1 }, "limits": {}, "remaining": {}, "exceeded": "tokens" });
    let blocked = [
        state(json!({ "stopRequested": true })),
        state(json!({ "phase": "failed" })),
        requested,
        resolved("deny"),
        json!({ "type": "error", "code": "provider", "message": "Sign in", "status": 401 }),
        json!({ "type": "budget", "budget": budget }),
    ];
    for blocked in &blocked {
        assert!(!goes_on(std::slice::from_ref(blocked)).await, "{blocked}");
    }
    // Only the run that was cut off counts.
    let again = json!({ "type": "session.started", "provider": "p", "model": "m", "prompt": "go" });
    assert!(goes_on(&[&blocked[..], &[again]].concat()).await);
}

#[tokio::test]
async fn work_on_another_machine_is_over_only_when_it_said_so() {
    let id = "remote-12345678-1234-1234-1234-123456789abc";
    let status = |status: &str| {
        let mut result = tool("finished", status);
        result["result"]["data"] = json!({
            "kind": "remote_job",
            "job": {
                "id": id,
                "target": { "host": "example.com", "cwd": "/tmp" },
                "directory": "/tmp",
                "argv": ["test"],
                "state": { "id": id, "argv": ["test"], "cwd": "/tmp", "status": status },
            },
        });
        result
    };
    let mut events = Vec::new();
    for (name, over) in [
        ("starting", false),
        ("running", false),
        ("uncertain", false),
        ("exited", true),
    ] {
        events.push(status(name));
        assert_eq!(goes_on(&events).await, over, "{name}");
    }
    for (place, value) in [
        ("/id", json!("remote-1")),
        ("/target/host", json!("-oProxyCommand=x")),
        ("/target/cwd", json!("tmp")),
        ("/target/port", json!(0)),
        ("/argv", json!([])),
        ("/state/status", json!("unknown")),
    ] {
        let mut damaged = status("exited");
        let (object, key) = place.rsplit_once('/').unwrap();
        damaged
            .pointer_mut(&format!("/result/data/job{object}"))
            .unwrap()[key] = value;
        assert!(!goes_on(&[damaged]).await, "{place}");
    }
}

#[tokio::test]
async fn a_bar_that_outlived_its_run_stops_once_where_it_was() {
    let dir = temp_dir();
    let storage = storage(&dir);
    let progress = event(json!({
        "type": "task.progress", "sessionId": "s",
        "progress": {
            "taskId": "old", "revision": 3, "status": "running", "phase": "reviewing", "basis": "activity",
            "rounds": 1, "check": "required", "reviewed": false, "at": 1_200, "startedAt": 1_000,
            "activeMs": 200, "value": 0.6, "confirmed": 0.4, "drift": { "ceiling": 0.7, "tauMs": 100 },
        },
    }));
    record(&storage, [started("s", "write"), finished("s"), progress]).await;
    for _ in 0..2 {
        assert!(
            mark_interrupted(&storage, &|_| true)
                .await
                .unwrap()
                .is_empty()
        );
    }
    let read = storage.read("s").await.unwrap();
    assert_eq!(read.len(), 4);
    let last = serde_json::to_value(&read[3].event).unwrap()["progress"].clone();
    let shown = ["taskId", "status", "revision", "activeMs", "value"].map(|key| last[key].clone());
    assert_eq!(json!(shown), json!(["old", "stopped", 4, 200, 0.6]));
}
