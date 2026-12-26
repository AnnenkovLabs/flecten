use std::fs;
use std::io::Write;
use std::path::Path;

use fl_base::paths::session_paths;
use fl_base::testing::temp_dir;
use fl_config::default_config;
use fl_events::storage::SessionListOptions;
use fl_ports::SessionLogs;
use fl_session_host::{InterruptedRun, SessionStorage, auto_resumable, mark_interrupted};
use fl_store::events::session_index_path;
use serde_json::{Value, json};

use crate::support::{
    ended, event, finished, journal_types, of_worker, record, started, started_with, storage,
};

async fn recover(storage: &SessionStorage) -> Vec<InterruptedRun> {
    let mut runs = mark_interrupted(storage, &|_| true).await.unwrap();
    storage.indexed().await.unwrap();
    runs.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    runs
}

fn ids(runs: &[InterruptedRun]) -> Vec<&str> {
    runs.iter().map(|run| run.session_id.as_str()).collect()
}

fn resumable(runs: &[InterruptedRun]) -> Vec<&str> {
    let runs = auto_resumable(&default_config(), runs);
    runs.into_iter()
        .map(|run| run.session_id.as_str())
        .collect()
}

fn subagent(id: &str, session: &str) -> fl_events::Event {
    event(json!({
        "type": "subagent.started",
        "sessionId": session,
        "subagent": {
            "id": id, "callId": "c1", "name": "Milo", "avatar": 0, "agent": "scout", "prompt": "go",
        },
    }))
}

fn last_event(cwd: &Path, id: &str) -> Value {
    let text = fs::read_to_string(session_paths(cwd, id).unwrap().events).unwrap();
    serde_json::from_str::<Value>(text.lines().last().unwrap()).unwrap()["event"].clone()
}

#[tokio::test]
async fn a_run_that_was_cut_off_is_ended_once_and_goes_on_once() {
    let dir = temp_dir();
    let storage = storage(&dir);
    record(
        &storage,
        [
            started("s_crashed", "go"),
            started("s_done", "go"),
            finished("s_done"),
            started_with("s_again", json!({ "resumed": true })),
        ],
    )
    .await;
    assert!(
        mark_interrupted(&storage, &|_| false)
            .await
            .unwrap()
            .is_empty()
    );
    let runs = recover(&storage).await;
    assert_eq!(ids(&runs), ["s_again", "s_crashed"]);
    assert!(runs[0].was_resumed && !runs[1].was_resumed);
    assert_eq!(resumable(&runs), ["s_crashed"]);
    let mut off = default_config();
    off.sessions.auto_resume = false;
    assert!(auto_resumable(&off, &runs).is_empty());

    assert_eq!(
        journal_types(&dir, "s_crashed"),
        ["session.started", "run.interrupted"]
    );
    let reason = &last_event(&dir, "s_crashed")["reason"];
    assert_eq!(reason, "Agent process stopped while this run was active.");
    let listed = storage.list(SessionListOptions::default()).await.unwrap();
    let crashed = listed
        .iter()
        .find(|session| session.id == "s_crashed")
        .unwrap();
    assert_eq!(
        (crashed.running, crashed.interrupted),
        (Some(false), Some(true))
    );
    assert!(recover(&storage).await.is_empty());
}

#[tokio::test]
async fn the_state_of_every_run_is_known_without_the_index() {
    let dir = temp_dir();
    let storage = storage(&dir);
    let interrupted = json!({
        "type": "run.interrupted", "sessionId": "s_interrupted", "at": 1, "reason": "crash",
    });
    record(
        &storage,
        [
            started("s_crashed", "go"),
            started("s_done", "go"),
            finished("s_done"),
            started("s_restarted", "go"),
            finished("s_restarted"),
            started("s_restarted", "go"),
            started("s_interrupted", "go"),
            event(interrupted),
        ],
    )
    .await;
    storage.close_all().await.unwrap();
    fs::write(session_index_path(&dir), "{broken index").unwrap();
    assert_eq!(ids(&recover(&storage).await), ["s_crashed", "s_restarted"]);
    assert!(recover(&storage).await.is_empty());
}

#[tokio::test]
async fn a_worker_goes_on_after_its_first_crash_only() {
    let dir = temp_dir();
    let storage = storage(&dir);
    for (id, resumed) in [("s_first", false), ("s_second", true)] {
        let worker = started_with(&format!("{id}_worker"), json!({ "resumed": resumed }));
        record(
            &storage,
            [started(id, "go"), finished(id), of_worker(id, &worker)],
        )
        .await;
    }
    let runs = recover(&storage).await;
    assert_eq!(ids(&runs), ["s_first", "s_second"]);
    assert_eq!(resumable(&runs), ["s_first"]);
    let types = journal_types(&dir, "s_first");
    assert_eq!(types[3..], ["worker.run.interrupted", "run.interrupted"]);
}

#[tokio::test]
async fn what_nobody_can_judge_needs_the_user() {
    let dir = temp_dir();
    let storage = storage(&dir);
    record(&storage, [started("s_torn", "go")]).await;
    let path = session_paths(&dir, "s_torn").unwrap().events;
    let mut torn = fs::OpenOptions::new().append(true).open(path).unwrap();
    torn.write_all(b"{\"type\":\"tool.started\"\n").unwrap();
    // The worker of another chat came along with a copy.
    let copied = of_worker("s_copy", &started("s_original_worker", "go"));
    record(
        &storage,
        [started("s_copy", "go"), copied, finished("s_copy")],
    )
    .await;
    // The user stopped the chat while its Worker went on.
    let worker = of_worker("s_stop", &started("s_stop_worker", "go"));
    record(
        &storage,
        [started("s_stop", "go"), worker, ended("s_stop", "stopped")],
    )
    .await;
    let stopped = event(json!({
        "type": "worker.acceptance",
        "sessionId": "s_stopped",
        "acceptance": {
            "taskId": "t", "revision": 1, "phase": "stopped", "legacy": false, "directions": [],
            "criteria": [{ "id": "c", "status": "open" }],
            "assignment": {
                "objective": "Check", "userConstraints": [], "expectedOutputs": ["Review"],
                "acceptanceCriteria": [{
                    "id": "c", "description": "Review", "evidenceRequirement": "model_assertion",
                }],
            },
        },
    }));
    let again = started("s_stopped", "go");
    record(
        &storage,
        [
            started("s_stopped", "go"),
            stopped,
            finished("s_stopped"),
            again,
        ],
    )
    .await;
    let runs = recover(&storage).await;
    assert_eq!(ids(&runs), ["s_copy", "s_stop", "s_stopped", "s_torn"]);
    assert!(runs.iter().all(|run| run.needs_review && !run.was_resumed));
}

#[tokio::test]
async fn work_below_a_run_is_ended_too_and_a_broken_chat_keeps_nobody_back() {
    let dir = temp_dir();
    let storage = storage(&dir);
    record(&storage, [started("s_broken", "go")]).await;
    record(
        &storage,
        [
            started("s_top", "go"),
            subagent("sub-1", "s_top"),
            ended("s_top", "stopped"),
        ],
    )
    .await;
    let compaction = json!({
        "type": "context.compaction", "sessionId": "s_below_worker", "id": "k1",
        "trigger": "automatic", "status": "started", "before": 10,
    });
    let progress = json!({
        "type": "task.progress",
        "sessionId": "s_below",
        "progress": {
            "taskId": "t", "revision": 4, "status": "running", "phase": "working",
            "basis": "steps", "rounds": 1, "check": "absent", "reviewed": false, "value": 0.4,
            "confirmed": 0.3, "at": 10, "startedAt": 1, "activeMs": 9,
            "drift": { "ceiling": 0.5, "tauMs": 100 }, "eta": { "lowMs": 1, "highMs": 2 },
        },
    });
    record(
        &storage,
        [
            started("s_below", "go"),
            of_worker("s_below", &subagent("sub-2", "s_below_worker")),
            of_worker("s_below", &event(compaction)),
            event(progress),
        ],
    )
    .await;
    storage.close_all().await.unwrap();
    let broken = session_paths(&dir, "s_broken").unwrap().events;
    fs::remove_file(&broken).unwrap();
    fs::create_dir(&broken).unwrap();

    let runs = recover(&storage).await;
    assert_eq!(ids(&runs), ["s_below"]);
    assert!(runs[0].needs_review);
    let ended = last_event(&dir, "s_top");
    assert_eq!(
        (&ended["type"], &ended["id"]),
        (&json!("subagent.finished"), &json!("sub-1"))
    );
    assert_eq!(ended["cancelled"], true);
    assert_eq!(
        ended["result"]["summary"],
        "Subagent process stopped before completion."
    );
    let types = journal_types(&dir, "s_below");
    assert_eq!(
        types[4..],
        [
            "task.progress",
            "worker.context.compaction",
            "worker.subagent.finished",
            "run.interrupted",
        ]
    );
    let read = storage.read("s_below").await.unwrap();
    let stopped = serde_json::to_value(&read[4]).unwrap()["progress"].clone();
    assert_eq!(
        (&stopped["status"], &stopped["revision"]),
        (&json!("stopped"), &json!(5))
    );
    assert!(stopped.get("eta").is_none() && stopped.get("drift").is_none());
    assert!(recover(&storage).await.is_empty());
    assert_eq!(journal_types(&dir, "s_top").len(), 4);
}

#[tokio::test]
async fn an_edit_that_never_ran_shows_the_message_it_replaced() {
    let dir = temp_dir();
    let storage = storage(&dir);
    let edit = json!({
        "type": "history.edited", "sessionId": "s_edit", "branchId": "v_1",
        "parentBranchId": "original", "messageId": "m_1", "targetSequence": 1,
    });
    record(
        &storage,
        [started("s_edit", "first"), finished("s_edit"), event(edit)],
    )
    .await;
    assert!(recover(&storage).await.is_empty());
    let last = last_event(&dir, "s_edit");
    assert_eq!(
        (&last["type"], &last["branchId"]),
        (&json!("history.selected"), &json!("original"))
    );
    assert_eq!(storage.read("s_edit").await.unwrap().len(), 2);
}
