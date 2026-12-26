use std::fs;
use std::path::Path;
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_base::{Abort, paths::session_paths};
use fl_events::event::TitleSource;
use fl_events::storage::{SessionListOptions, SessionSummary};
use fl_store::events::{
    SESSION_INDEX_VERSION, backfill_attention, delete_session, fork_session, list_sessions,
    read_summary, record_session_event, rename_session, session_index_path, with_session_index,
};
use serde_json::{Value, json};

use crate::support::{answer, event, finished, put, read_json, seed, started};

async fn list(cwd: &Path) -> Vec<SessionSummary> {
    list_sessions(cwd, SessionListOptions::default())
        .await
        .unwrap()
}

async fn record(cwd: &Path, value: Value) {
    record_session_event(cwd, &event(value)).await.unwrap();
}

fn ids(sessions: &[SessionSummary]) -> Vec<&str> {
    let mut ids: Vec<&str> = sessions.iter().map(|session| session.id.as_str()).collect();
    ids.sort_unstable();
    ids
}

fn on_disk(cwd: &Path) -> Value {
    read_json(&session_index_path(cwd))["sessions"][0].clone()
}

#[tokio::test]
async fn the_index_is_built_from_journals_and_repaired() {
    let dir = temp_dir();
    seed(
        &dir,
        "s-one",
        &[
            started("s-one", "First prompt\nmore"),
            answer("s-one", "hi"),
            finished("s-one", "end"),
        ],
    );
    let first = list(&dir).await;
    let session = serde_json::to_value(&first[0]).unwrap();
    assert_eq!(session["title"], "First prompt");
    assert_eq!(session["lastPrompt"], "First prompt\nmore");
    assert_eq!(
        session["project"],
        dir.file_name().unwrap().to_str().unwrap()
    );
    assert_eq!(session["createdAt"], crate::support::TS);
    assert_eq!(
        (&session["messageCount"], &session["tokens"]),
        (&json!(1), &json!(2))
    );
    assert_eq!(
        (&session["stopReason"], &session["running"]),
        (&json!("end"), &json!(false))
    );
    assert_eq!(session["attention"], json!({ "waiting": false }));
    let index = read_json(&session_index_path(&dir));
    assert_eq!(
        (&index["version"], &index["marks"]),
        (&json!(SESSION_INDEX_VERSION), &json!(true))
    );

    assert_eq!(
        read_summary(&dir, "s-one").await.unwrap(),
        first.into_iter().next()
    );
    assert!(read_summary(&dir, "none").await.unwrap().is_none());

    seed(&dir, "s-late", &[started("s-late", "Late")]);
    seed(&dir, "s-empty", &[]);
    assert_eq!(ids(&list(&dir).await), ["s-late", "s-one"]);
    for damaged in [
        "{broken",
        r#"{"version":1,"sessions":[]}"#,
        r#"{"version":2,"sessions":[{"id":"x"}]}"#,
    ] {
        fs::write(session_index_path(&dir), damaged).unwrap();
        assert_eq!(ids(&list(&dir).await), ["s-late", "s-one"]);
        assert_eq!(
            read_json(&session_index_path(&dir))["sessions"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }
}

#[tokio::test]
async fn a_rebuilt_index_knows_how_the_last_run_ended() {
    let dir = temp_dir();
    let interrupted =
        json!({ "type": "run.interrupted", "sessionId": "cut", "at": 1, "reason": "crash" });
    seed(&dir, "crashed", &[started("crashed", "a")]);
    seed(
        &dir,
        "again",
        &[
            started("again", "a"),
            finished("again", "done"),
            started("again", "b"),
        ],
    );
    seed(&dir, "cut", &[started("cut", "a"), interrupted]);
    let sessions = list(&dir).await;
    let of = |id: &str| sessions.iter().find(|session| session.id == id).unwrap();
    assert_eq!(
        (of("crashed").running, of("crashed").interrupted),
        (Some(true), None)
    );
    assert_eq!(
        (of("again").running, of("again").stop_reason),
        (Some(true), None)
    );
    assert_eq!(
        (of("cut").running, of("cut").interrupted),
        (Some(false), Some(true))
    );
}

#[tokio::test]
async fn events_of_a_run_keep_the_index_current() {
    let dir = temp_dir();
    record(&dir, started("s", "Start prompt")).await;
    record(&dir, answer("s", "one")).await;
    record(&dir, finished("s", "done")).await;
    let session = &list(&dir).await[0];
    assert_eq!((session.message_count, session.tokens), (1, Some(2)));
    assert_eq!(session.title, "Start prompt");

    let auto = rename_session(&dir, "s", "By model", TitleSource::Auto)
        .await
        .unwrap();
    assert_eq!((auto.title.as_str(), auto.custom_title), ("By model", None));
    rename_session(&dir, "s", "  Custom title ", TitleSource::User)
        .await
        .unwrap();
    let kept = rename_session(&dir, "s", "By model", TitleSource::Auto)
        .await
        .unwrap();
    assert_eq!(
        (kept.title.as_str(), kept.custom_title),
        ("Custom title", Some(true))
    );
    let titled =
        json!({ "type": "session.titled", "sessionId": "s", "title": "Event", "source": "auto" });
    record(&dir, titled).await;
    record(&dir, started("s", "Continue")).await;
    let session = &list(&dir).await[0];
    assert_eq!(
        (session.title.as_str(), session.last_prompt.as_str()),
        ("Custom title", "Continue")
    );
    assert_eq!((session.running, session.stop_reason), (Some(true), None));

    let blank = rename_session(&dir, "s", "   ", TitleSource::User)
        .await
        .unwrap_err();
    assert_eq!(blank.message, "title is required");
    let unknown = rename_session(&dir, "none", "x", TitleSource::User)
        .await
        .unwrap_err();
    assert_eq!(unknown.message, "unknown session: none");
}

#[tokio::test(start_paused = true)]
async fn message_counts_wait_two_seconds_and_are_never_lost() {
    let dir = temp_dir();
    record(&dir, started("s", "Start")).await;
    record(&dir, answer("s", "one")).await;
    record(&dir, answer("s", "two")).await;
    assert_eq!(on_disk(&dir)["messageCount"], 0);
    assert_eq!(list(&dir).await[0].message_count, 2);
    rename_session(&dir, "s", "Custom", TitleSource::User)
        .await
        .unwrap();
    assert_eq!(on_disk(&dir)["messageCount"], 2);

    record(&dir, answer("s", "three")).await;
    tokio::time::sleep(Duration::from_millis(2100)).await;
    assert_eq!(list(&dir).await[0].message_count, 3);
    assert_eq!(
        (&on_disk(&dir)["messageCount"], &on_disk(&dir)["title"]),
        (&json!(3), &json!("Custom"))
    );

    // The folder of a project that is gone does not come back.
    record(&dir, answer("s", "four")).await;
    fs::remove_dir_all(&*dir).unwrap();
    tokio::time::sleep(Duration::from_millis(2100)).await;
    with_session_index(&dir, Box::new(|_| Ok(())))
        .await
        .unwrap();
    assert!(!dir.exists());
}

fn state(approvals: Value) -> Value {
    json!({ "type": "session.state", "sessionId": "s", "state": {
        "sessionId": "s", "epoch": "000000000000001-00000001-x", "revision": 1, "phase": "running",
        "running": true, "interrupted": false, "turns": 1, "queue": [], "approvals": approvals, "jobs": [],
    }})
}

#[tokio::test]
async fn an_open_approval_is_written_at_once_and_a_closed_one_later() {
    let dir = temp_dir();
    let open = state(
        json!([{ "id": "a", "action": "run", "tool": "shell", "target": "ls", "reason": "", "createdAt": 1, "expiresAt": 2 }]),
    );
    seed(&dir, "s", &[started("s", "Go"), open.clone()]);
    assert!(list(&dir).await[0].attention.unwrap().waiting);
    record(&dir, state(json!([]))).await;
    assert_eq!(on_disk(&dir)["attention"]["waiting"], true);
    assert!(!list(&dir).await[0].attention.unwrap().waiting);
    record(&dir, open).await;
    assert_eq!(on_disk(&dir)["attention"]["waiting"], true);
    assert!(list(&dir).await[0].attention.unwrap().waiting);
}

#[tokio::test]
async fn attention_is_added_to_old_summaries() {
    let dir = temp_dir();
    seed(&dir, "s", &[started("s", "Go")]);
    list(&dir).await;
    let mut index = read_json(&session_index_path(&dir));
    index["sessions"][0]
        .as_object_mut()
        .unwrap()
        .shift_remove("attention");
    fs::write(session_index_path(&dir), index.to_string()).unwrap();
    assert!(list(&dir).await[0].attention.is_none());
    backfill_attention(&dir, &Abort::new()).await.unwrap();
    assert!(list(&dir).await[0].attention.is_some());
}

#[tokio::test]
async fn the_list_learns_of_a_move_from_its_mark() {
    let dir = temp_dir();
    seed(&dir, "s", &[started("s", "Go")]);
    list(&dir).await;
    let peer = json!({ "location": null, "name": "there", "cwd": "" });
    let mark = session_paths(&dir, "s").unwrap().session.join("move.json");
    put(&mark, json!({ "id": "mv_1", "state": "leaving", "peer": peer, "at": crate::support::TS, "left": null }).to_string());
    let shown = |sessions: Vec<SessionSummary>| {
        serde_json::to_value(&sessions[0]).unwrap()["moved"].clone()
    };
    // An index of an older version knows nothing of marks, so they are read once.
    let mut index = read_json(&session_index_path(&dir));
    index.as_object_mut().unwrap().shift_remove("marks");
    fs::write(session_index_path(&dir), index.to_string()).unwrap();
    assert_eq!(
        shown(list(&dir).await),
        json!({ "state": "leaving", "peer": peer })
    );
    assert_eq!(on_disk(&dir)["moved"]["state"], "leaving");
    fs::remove_file(session_index_path(&dir)).unwrap();
    assert_eq!(shown(list(&dir).await)["state"], "leaving");
    // The mark has the last word over a stale index.
    fs::remove_file(&mark).unwrap();
    assert_eq!(shown(list(&dir).await), Value::Null);
    with_session_index(&dir, Box::new(|index| index.keep_moved("s", None)))
        .await
        .unwrap();
    assert!(on_disk(&dir).get("moved").is_none());
}

#[tokio::test]
async fn a_deleted_chat_goes_to_the_trash_with_its_scratch() {
    let dir = temp_dir();
    let gone = |id: &str| session_paths(&dir, id).unwrap();
    for round in 0..2 {
        seed(&dir, "s", &[started("s", "Delete me")]);
        put(&gone("s").logs.join("run.log"), "log body");
        put(&dir.join(".flecten-scratch/s/note.txt"), "own");
        put(&dir.join(".flecten-scratch/s_worker/note.txt"), "worker");
        put(&dir.join(".flecten-scratch/other/note.txt"), "other");
        list(&dir).await;
        let deleted = delete_session(&dir, "s").await.unwrap();
        let trash = Path::new(&deleted.trash);
        assert_eq!(trash == dir.join(".flecten/trash/s"), round == 0);
        assert!(trash.join("events.jsonl").exists());
        assert_eq!(
            fs::read_to_string(trash.join("logs/run.log")).unwrap(),
            "log body"
        );
        assert_eq!(
            fs::read_to_string(trash.join("scratch/note.txt")).unwrap(),
            "own"
        );
        assert_eq!(
            fs::read_to_string(trash.join("worker-scratch/note.txt")).unwrap(),
            "worker"
        );
        assert!(dir.join(".flecten-scratch/other/note.txt").exists());
        assert!(list(&dir).await.is_empty());
    }
    let unknown = delete_session(&dir, "s").await.unwrap_err();
    assert_eq!(unknown.message, "unknown session: s");
}

#[tokio::test]
async fn search_and_pages_need_no_journals() {
    let dir = temp_dir();
    let sessions: Vec<Value> = ["s-a", "s-b", "s-c", "s-d"]
        .iter()
        .zip(1..)
        .map(|(id, day)| {
            json!({
                "id": id,
                "title": format!("Альфа {day}"),
                "project": "project",
                "createdAt": format!("2026-01-0{day}T00:00:00.000Z"),
                "updatedAt": format!("2026-01-0{day}T00:00:00.000Z"),
                "messageCount": day,
                "lastPrompt": if day % 2 == 0 { "needle" } else { "other" },
            })
        })
        .collect();
    put(
        &session_index_path(&dir),
        json!({ "version": 2, "sessions": sessions }).to_string(),
    );
    let find = |query: Option<&str>, limit: Option<u64>, offset: Option<u64>| {
        let options = SessionListOptions {
            query: query.map(str::to_owned),
            limit,
            offset,
        };
        let found = list_sessions(&dir, options);
        async {
            found
                .await
                .unwrap()
                .into_iter()
                .map(|one| one.id)
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(
        find(Some(" альфа "), Some(2), Some(1)).await,
        ["s-c", "s-b"]
    );
    assert_eq!(find(Some("NEEDLE"), None, None).await, ["s-d", "s-b"]);
    assert_eq!(find(None, None, None).await, ["s-d", "s-c", "s-b", "s-a"]);
    assert!(find(None, Some(0), None).await.is_empty());
}

#[tokio::test]
async fn ids_never_lead_out_of_the_sessions() {
    let dir = temp_dir();
    for id in ["../escape", "a/b", "", ".", ".."] {
        let errors = [
            rename_session(&dir, id, "x", TitleSource::User)
                .await
                .unwrap_err(),
            delete_session(&dir, id).await.unwrap_err(),
            fork_session(&dir, id, Default::default())
                .await
                .unwrap_err(),
        ];
        assert!(
            errors
                .iter()
                .all(|error| error.message == "invalid session id")
        );
    }
}
