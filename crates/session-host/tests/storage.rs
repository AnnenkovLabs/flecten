use std::fs;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use fl_base::paths::session_paths;
use fl_base::testing::temp_dir;
use fl_events::event::TitleSource;
use fl_events::storage::{ForkSessionOptions, SessionListOptions};
use fl_ports::SessionLogs;
use fl_session_host::EventLogs;
use fl_store::events::session_index_path;
use serde_json::json;

use crate::support::{
    Modules, event, finished, journal_types, of_worker, put, record, started, storage, storage_with,
};

#[tokio::test]
async fn a_chat_can_be_named_while_its_first_event_is_written() {
    let dir = temp_dir();
    let storage = storage(&dir);
    let written = storage.write(started("s_named", "go"));
    let renamed = storage
        .rename("s_named", "Fix the flaky test", TitleSource::User)
        .await
        .unwrap();
    written.await.unwrap();
    assert_eq!(renamed.title, "Fix the flaky test");
    let listed = storage.list(SessionListOptions::default()).await.unwrap();
    assert_eq!(listed[0].title, "Fix the flaky test");
}

#[tokio::test]
async fn the_journal_has_no_live_output_and_no_repeated_state() {
    let dir = temp_dir();
    let storage = storage(&dir);
    let output = |id: &str| {
        event(json!({ "type": "tool.output", "sessionId": id, "callId": "c", "text": "part\n" }))
    };
    let state = |revision: u64, phase: &str, turns: u64| {
        event(json!({
            "type": "session.state",
            "sessionId": "s",
            "state": {
                "sessionId": "s", "epoch": "1", "revision": revision, "phase": phase,
                "running": phase != "idle", "interrupted": false, "turns": turns, "queue": [],
                "approvals": [], "jobs": [],
            },
        }))
    };
    record(
        &storage,
        [
            started("s", "go"),
            output("s"),
            of_worker("s", &output("s_worker")),
            state(1, "running", 1),
            state(2, "writing", 1),
            state(3, "running", 2),
            state(4, "idle", 2),
        ],
    )
    .await;
    assert_eq!(
        journal_types(&dir, "s"),
        ["session.started", "session.state", "session.state"]
    );
}

#[tokio::test]
async fn few_journals_stay_open_and_a_closed_one_opens_again() {
    let dir = temp_dir();
    let logs = EventLogs::with_limit(dir.to_owned(), 3);
    for index in 0..8 {
        logs.persist(started(&format!("s_{index}"), "go"))
            .await
            .unwrap();
    }
    assert!(logs.open_count() <= 3, "{}", logs.open_count());
    let turn = json!({ "type": "turn.started", "sessionId": "s_0", "turn": 1 });
    logs.persist(event(turn)).await.unwrap();
    logs.close_all().await.unwrap();
    assert_eq!(
        journal_types(&dir, "s_0"),
        ["session.started", "turn.started"]
    );
}

#[tokio::test]
async fn an_event_is_written_down_although_the_list_of_chats_cannot_be() {
    let dir = temp_dir();
    let storage = storage(&dir);
    record(&storage, [started("s", "go")]).await;
    let index = session_index_path(&dir);
    fs::remove_file(&index).unwrap();
    fs::create_dir_all(index.join("in the way")).unwrap();
    let _ = storage.persist(finished("s")).await;
    let _ = storage.persist(started("s", "again")).await;
    let _ = storage.close_all().await;
    assert_eq!(
        journal_types(&dir, "s"),
        ["session.started", "session.finished", "session.started"]
    );
}

#[tokio::test]
async fn keys_reach_neither_the_journal_nor_a_title() {
    let dir = temp_dir();
    let storage = storage_with(&dir, Arc::default(), vec!["opaque \"credential".into()]);
    record(&storage, [started("s", "use opaque \"credential now")]).await;
    storage
        .rename("s", "The opaque \"credential", TitleSource::User)
        .await
        .unwrap();
    let path = session_paths(&dir, "s").unwrap().events;
    let text =
        fs::read_to_string(path).unwrap() + &fs::read_to_string(session_index_path(&dir)).unwrap();
    assert!(
        text.contains("[redacted]") && !text.contains("credential"),
        "{text}"
    );
}

#[tokio::test]
async fn times_come_from_the_journal_and_are_never_made_up() {
    let dir = temp_dir();
    let storage = storage(&dir);
    let path = session_paths(&dir, "s").unwrap().events;
    let line = |event: &fl_events::Event, seq: u64, ts: &str| {
        let line =
            json!({ "seq": seq, "ts": ts, "schemaVersion": 1, "sessionId": "s", "event": event });
        format!("{line}\n")
    };
    let (start, end) = (started("s", "go"), finished("s"));
    let first = line(&start, 1, "2026-11-14T01:40:00.000Z");
    put(&path, first + &line(&end, 2, "2026-11-14T01:40:45.000Z"));
    let times = |events: Vec<fl_ports::TimedEvent>| -> Vec<Option<i64>> {
        events.into_iter().map(|event| event.timestamp).collect()
    };
    let start_ms = 1_794_620_400_000;
    let read = storage.read("s").await.unwrap();
    assert_eq!((&read[0].event, &read[1].event), (&start, &end));
    assert_eq!(times(read), [Some(start_ms), Some(start_ms + 45_000)]);
    put(
        &path,
        [&start, &end]
            .map(|event| serde_json::to_string(event).unwrap() + "\n")
            .concat(),
    );
    assert_eq!(times(storage.read("s").await.unwrap()), [None, None]);
}

#[tokio::test]
async fn a_module_in_front_of_the_storage_sees_every_request() {
    let dir = temp_dir();
    let modules = Arc::new(Modules {
        wrapped: true,
        ..Modules::default()
    });
    let storage = storage_with(&dir, Arc::clone(&modules), Vec::new());
    storage.persist(started("s", "go")).await.unwrap();
    storage.persist(finished("s")).await.unwrap();
    storage.indexed().await.unwrap();
    let (envelopes, damaged) = storage.recorded("s").await.unwrap();
    assert_eq!((envelopes.len(), damaged), (2, false));
    let named = storage
        .rename("s", "Named", TitleSource::User)
        .await
        .unwrap();
    assert_eq!(named.title, "Named");
    let copy = storage
        .fork("s", ForkSessionOptions::default())
        .await
        .unwrap();
    assert_eq!(
        storage
            .list(SessionListOptions::default())
            .await
            .unwrap()
            .len(),
        2
    );
    storage.close("s").await.unwrap();
    assert_eq!(storage.delete("s").await.unwrap().id, "s");
    assert_ne!(copy.id, "s");
    assert_eq!(modules.asked.load(Relaxed), 7);

    let path = session_paths(&dir, &copy.id).unwrap().events;
    let journal = fs::read_to_string(&path).unwrap() + "{torn\n";
    put(&path, journal);
    assert!(
        storage.recorded(&copy.id).await.unwrap().1,
        "damage is seen through a module too"
    );
    assert!(storage.read("../s").await.is_err());
}
