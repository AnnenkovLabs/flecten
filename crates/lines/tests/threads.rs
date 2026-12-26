use fl_atlas::lines::Delegate;
use fl_lines::undo;
use fl_ports::testing::text_turn;
use fl_proto_services::lines::{LinesDecision, LinesThreadStatus, LinesWaitingOn};
use fl_proto_services::lines_acts::LinesAct;
use serde_json::{Value, json};

use crate::support::{Stage, call, lock, row, until};

fn ship() -> Value {
    json!({
        "id": "ship", "title": "Ship", "description": "Release", "notes": "Ready",
        "waitingOn": "person", "status": "todo", "due": "2030-01-01", "wakeAt": "2030-01-02",
        "source": { "kind": "task", "ref": "release", "quote": "Ship" },
    })
}

async fn add(stage: &Stage, thread: Value) {
    let saving = lock(&stage.line().book)
        .upsert(thread, true, true)
        .unwrap()
        .1;
    saving.await.unwrap();
}

#[tokio::test]
async fn an_update_keeps_the_fields_it_did_not_send_and_a_missing_field_is_named() {
    let upsert = |id: &str, thread: Value| {
        call(
            id,
            "threads",
            json!({ "operation": "upsert", "thread": thread }),
        )
    };
    let stage = Stage::new(vec![
        upsert("one", json!({ "id": "ship", "status": "in_progress" })),
        upsert("two", json!({ "id": "ship", "waitingOn": null, "due": "" })),
        call(
            "close",
            "threads",
            json!({ "operation": "close", "id": "ship" }),
        ),
        upsert("new", json!({ "id": "new", "title": "New" })),
        text_turn(""),
    ])
    .await;
    add(&stage, ship()).await;
    stage.say(&stage.line(), "Update it").await;
    let line = stage.line();
    let thread = lock(&line.book).thread("ship").unwrap().clone();
    assert_eq!(thread.title, "Ship");
    assert_eq!(thread.notes, "Ready");
    assert_eq!(thread.status, LinesThreadStatus::InProgress);
    assert_eq!(thread.waiting_on, None);
    assert_eq!(thread.due, None);
    assert_eq!(thread.wake_at.as_deref(), Some("2030-01-02"));
    assert_eq!(
        stage.result("close").unwrap().error.unwrap(),
        "close needs status, reason."
    );
    let missing = stage.result("new").unwrap().error.unwrap();
    assert_eq!(
        missing,
        "A new thread needs description, status, waitingOn, source."
    );
    // The schema the registry checks does not demand `waitingOn`, the one the model reads does.
    let tools = stage.model.requests()[0].tools.clone();
    let threads = tools.iter().find(|tool| tool.name == "threads").unwrap();
    let required = &threads.parameters["properties"]["thread"]["required"];
    assert!(required.as_array().unwrap().contains(&json!("waitingOn")));
    stage.end().await;
}

#[tokio::test]
async fn undo_reopens_a_thread_closed_by_the_line() {
    let close =
        json!({ "operation": "close", "id": "ship", "status": "done", "reason": "Published" });
    let stage = Stage::new(vec![call("close", "threads", close), text_turn("")]).await;
    let line = stage.line();
    add(&stage, ship()).await;
    stage.say(&line, "Close it").await;
    assert_eq!(
        lock(&line.book).thread("ship").unwrap().status,
        LinesThreadStatus::Done
    );
    let entry = row(&line, |row| row.entry.undo.is_some()).unwrap();
    assert_eq!(entry.entry.act, Some(LinesAct::ThreadDone));
    undo(line.clone(), entry.entry.id.clone()).await.unwrap();
    let thread = lock(&line.book).thread("ship").unwrap().clone();
    assert_eq!(thread.status, LinesThreadStatus::Todo);
    assert_eq!(thread.notes, "Ready");
    assert!(undo(line.clone(), entry.entry.id).await.is_err());
    stage.end().await;
}

#[tokio::test]
async fn hand_off_moves_a_thread_and_its_task_and_wakes_the_receiving_line() {
    let stage = Stage::new(vec![text_turn("")]).await;
    let project = stage.project.clone();
    let release = json!({ "name": "Release", "template": "github", "projects": [project] });
    stage.home.create(release).await.unwrap();
    let other = stage.home.find("release").unwrap();
    until("the greeting", || {
        row(&other, |row| row.entry.decision == LinesDecision::Silent).is_some()
    })
    .await;
    assert!(!lock(&other.book).watches.is_empty());
    let line = stage.line();
    // Its computer is offline, so the task waits in the queue.
    let offline = json!({
        "id": "laptop", "name": "Laptop", "online": false, "lastSeenAt": "",
        "projects": [{ "name": "app", "path": project }],
    });
    lock(&stage.daemon.computers).push(offline);
    let args = json!({ "project": project, "title": "Build", "brief": "Brief for the task" });
    let args = Delegate::parse(args).unwrap();
    let task = line.tasks.delegate(args, &line.signal, None).await.unwrap();
    let build = task.thread_id.clone();
    let args = json!({
        "operation": "hand_off", "id": build, "to": "release", "note": "Check the release",
    });
    for turn in [call("hand", "threads", args), text_turn(""), text_turn("")] {
        stage.model.push(turn);
    }
    stage.say(&line, "Hand it over").await;
    assert_eq!(stage.result("hand").unwrap().output, "Handed over.");
    until("the receiver", || {
        stage.seen().contains("Check the release")
    })
    .await;
    assert!(stage.seen().contains("Reason: handed over"));
    assert!(lock(&line.book).threads.is_empty() && lock(&line.book).tasks.is_empty());
    let handed = row(&line, |row| row.entry.act == Some(LinesAct::ThreadHanded)).unwrap();
    assert_eq!(handed.entry.note.as_deref(), Some("Release"));
    let thread = lock(&other.book).thread(&build).unwrap().clone();
    assert_eq!(thread.handed_from.as_deref(), Some("Lines"));
    assert_eq!(thread.waiting_on, Some(LinesWaitingOn::Lines));
    assert_eq!(lock(&other.book).tasks[0].session_id, task.session_id);

    // The receiver starts it once the computer is there.
    lock(&stage.daemon.computers)[0]["online"] = true.into();
    line.tasks.start_queued(&line.signal).await.unwrap();
    assert!(stage.daemon.kinds().is_empty());
    let made = json!({ "ok": true, "sandbox": { "id": "box" }, "sessionId": "s_box" });
    stage.daemon.answers(move |_| {
        let made = made.clone();
        async move { made }
    });
    other.tasks.start_queued(&other.signal).await.unwrap();
    assert_eq!(stage.daemon.kinds(), ["sandboxes.create", "run"]);
    assert_eq!(lock(&other.book).tasks[0].session_id, "s_box");
    stage.end().await;
}
