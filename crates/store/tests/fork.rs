use std::fs;
use std::path::Path;

use fl_base::Abort;
use fl_base::paths::session_paths;
use fl_base::testing::temp_dir;
use fl_events::EventKind;
use fl_events::storage::{ForkSessionOptions, SessionListOptions};
use fl_ports::PageSink;
use fl_store::events::{fork_session, list_sessions, read_session, read_tolerant};
use fl_store::pages::SessionPages;
use serde_json::{Value, json};

use crate::support::{answer, finished, put, read_json, seed, started, text, turn};

async fn events(cwd: &Path, id: &str) -> Vec<Value> {
    let read = read_session(cwd, id).await.unwrap();
    read.into_iter()
        .map(|timed| serde_json::to_value(timed.event).unwrap())
        .collect()
}

async fn answers(cwd: &Path, options: ForkSessionOptions) -> Vec<String> {
    let copy = fork_session(cwd, "s", options).await.unwrap();
    let events = events(cwd, &copy.id).await;
    let texts = events
        .iter()
        .filter(|event| event["type"] == "message.finished");
    texts
        .map(|event| event["text"].as_str().unwrap().to_owned())
        .collect()
}

fn chat() -> Vec<Value> {
    vec![
        started("s", "First prompt"),
        turn("s", "started", 1),
        answer("s", "one"),
        turn("s", "finished", 1),
        finished("s", "end"),
        started("s", "Second prompt"),
        turn("s", "started", 2),
        answer("s", "two"),
        turn("s", "started", 3),
        answer("s", "three"),
    ]
}

#[tokio::test]
async fn a_copy_keeps_the_chat_up_to_a_point_under_its_own_id() {
    let dir = temp_dir();
    seed(&dir, "s", &chat());
    put(
        &session_paths(&dir, "s").unwrap().logs.join("tool.log"),
        "copied",
    );
    put(
        &session_paths(&dir, "s").unwrap().attachments.join("a.bin"),
        [0, 255],
    );
    let source = text(&session_paths(&dir, "s").unwrap().events);

    let copy = fork_session(
        &dir,
        "s",
        ForkSessionOptions {
            turn: Some(1),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(copy.id.starts_with("s_fork_"));
    assert_eq!(
        (copy.title.as_str(), copy.message_count),
        ("First prompt (fork)", 1)
    );
    let copied = events(&dir, &copy.id).await;
    assert!(
        copied
            .iter()
            .all(|event| event["sessionId"] == copy.id.as_str())
    );
    let last = copied.last().unwrap();
    assert_eq!(
        (&last["type"], &last["result"]["summary"]),
        (&json!("session.finished"), &json!("Forked from s."))
    );
    assert_eq!(
        (&last["result"]["turns"], &last["result"]["stopReason"]),
        (&json!(1), &json!("end"))
    );
    let paths = session_paths(&dir, &copy.id).unwrap();
    assert_eq!(text(&paths.logs.join("tool.log")), "copied");
    assert_eq!(fs::read(paths.attachments.join("a.bin")).unwrap(), [0, 255]);
    assert_eq!(text(&session_paths(&dir, "s").unwrap().events), source);
    let first = text(&paths.events)
        .lines()
        .next()
        .map(str::to_owned)
        .unwrap();
    assert!(first.starts_with(
        r#"{"seq":1,"ts":"2026-10-25T12:00:00.000Z","schemaVersion":1,"sessionId":"s_fork_"#
    ));
    let query = SessionListOptions {
        query: Some(copy.id.clone()),
        ..Default::default()
    };
    assert_eq!(list_sessions(&dir, query).await.unwrap(), [copy]);
}

#[tokio::test]
async fn the_point_is_a_number_a_message_or_a_turn() {
    let dir = temp_dir();
    seed(&dir, "s", &chat());
    let by = |sequence, message, turn| ForkSessionOptions {
        sequence,
        message,
        turn,
        title: None,
    };
    assert_eq!(answers(&dir, by(Some(3), None, None)).await, ["one"]);
    assert_eq!(answers(&dir, by(None, Some(1), None)).await, ["one"]);
    assert_eq!(
        answers(&dir, by(None, Some(2), None)).await,
        ["one", "two", "three"]
    );
    // A turn that never finished ends where the next one starts.
    assert_eq!(answers(&dir, by(None, None, Some(2))).await, ["one", "two"]);
    assert_eq!(
        answers(&dir, by(None, None, None)).await,
        ["one", "two", "three"]
    );
    for (options, message) in [
        (by(None, Some(3), None), "session s has 2 user messages"),
        (by(None, None, Some(9)), "turn 9 not found in session s"),
        (by(None, None, Some(0)), "turn must be a positive integer"),
        (by(Some(0), None, None), "nothing to fork from session s"),
    ] {
        assert_eq!(
            fork_session(&dir, "s", options).await.unwrap_err().message,
            message
        );
    }
    let unknown = fork_session(&dir, "none", ForkSessionOptions::default())
        .await
        .unwrap_err();
    assert_eq!(unknown.message, "unknown session: none");
    let folders = fs::read_dir(dir.join(".flecten/sessions"))
        .unwrap()
        .flatten();
    let empty = folders
        .filter(|folder| folder.path().is_dir() && !folder.path().join("events.jsonl").exists());
    assert_eq!(empty.count(), 0);
}

#[tokio::test]
async fn a_copy_of_a_long_chat_keeps_what_a_newer_version_wrote() {
    let dir = temp_dir();
    let future = json!({ "type": "future.event", "sessionId": "s", "z": 0.9353963141028753, "a": { "deep": true } });
    seed(&dir, "s", &[started("s", "hi"), future, answer("s", "one")]);
    let copy = fork_session(&dir, "s", ForkSessionOptions::default())
        .await
        .unwrap();
    let journal = text(&session_paths(&dir, &copy.id).unwrap().events);
    assert!(journal.contains(r#""z":0.9353963141028753,"a":{"deep":true}"#));
}

fn sink(cwd: &Path, id: &str) -> SessionPages {
    SessionPages::new(
        session_paths(cwd, id).unwrap(),
        std::sync::Arc::new(Vec::new),
        None,
    )
}

async fn write_page(cwd: &Path, id: &str, page: u32, text: &str) {
    let write = sink(cwd, id)
        .write(
            page,
            text.to_owned(),
            Some(format!("{text} in full")),
            Abort::new(),
        )
        .await;
    write.unwrap();
}

#[tokio::test]
async fn archived_pages_go_along_and_the_history_points_to_the_copies() {
    let dir = temp_dir();
    let (own, worker) = (
        session_paths(&dir, "s").unwrap(),
        session_paths(&dir, "s_worker").unwrap(),
    );
    write_page(&dir, "s", 1, "auth").await;
    write_page(&dir, "s", 2, "later").await;
    write_page(&dir, "s_worker", 1, "worker").await;
    let compacted = |id: &str, pages: &Path, logs: &Path| {
        let page = pages.join("1.md");
        json!({
            "type": "context.compacted", "sessionId": id, "page": 1, "pruned": 0, "kept": 0,
            "summary": format!("Saved {} and {}", page.display(), logs.display()), "path": page,
        })
    };
    seed(
        &dir,
        "s",
        &[
            started("s", "Build app"),
            compacted("s", &own.pages, &own.logs),
            json!({ "type": "worker.event", "sessionId": "s", "event": started("s_worker", "work") }),
            json!({ "type": "worker.event", "sessionId": "s", "event": compacted("s_worker", &worker.pages, &worker.logs) }),
        ],
    );
    let copy = fork_session(&dir, "s", ForkSessionOptions::default())
        .await
        .unwrap();
    let target = session_paths(&dir, &copy.id).unwrap();
    let worker_id = format!("{}_worker", copy.id);
    let target_worker = session_paths(&dir, &worker_id).unwrap();
    assert_eq!(sink(&dir, &copy.id).count().await.unwrap(), 1);
    assert_eq!(text(&target.pages.join("1.transcript.md")), "auth in full");
    assert_eq!(text(&target_worker.pages.join("1.md")), "worker");

    let journal = read_tolerant(&target.events).await.unwrap();
    assert!(journal.corrupt.is_empty());
    let copied: Vec<Value> = journal
        .envelopes
        .iter()
        .map(|one| serde_json::to_value(&one.event).unwrap())
        .collect();
    assert_eq!(
        copied[1]["path"],
        target.pages.join("1.md").to_str().unwrap()
    );
    let saved = format!(
        "Saved {} and {}",
        target.pages.join("1.md").display(),
        target.logs.display()
    );
    assert_eq!(copied[1]["summary"], saved);
    assert_eq!(copied[3]["event"]["sessionId"], worker_id.as_str());
    assert_eq!(
        copied[3]["event"]["path"],
        target_worker.pages.join("1.md").to_str().unwrap()
    );
    // The Worker was at work, so its run is closed as well.
    assert_eq!(copied[4]["event"]["type"], "run.interrupted");
    assert!(matches!(
        journal.envelopes[5].event.kind,
        EventKind::SessionFinished { .. }
    ));
    let index = read_json(&dir.join(".flecten/sessions/index.json"));
    assert_eq!(index["sessions"].as_array().unwrap().len(), 2);
}
