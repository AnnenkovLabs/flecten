use std::time::Duration;

use fl_base::testing::{TempDir, temp_dir};
use fl_daemon_core::{RingLimits, StreamEvent};
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::support::{Daemon, EPOCH, Setup, daemon, until};

/// The first events of a new stream.
async fn events(daemon: &Daemon, id: &str, count: usize, after: Option<&str>) -> Vec<StreamEvent> {
    let mut reader = daemon.client.events(id, after).await.unwrap();
    let mut events = Vec::new();
    while events.len() < count {
        let next = timeout(Duration::from_secs(5), reader.next_event())
            .await
            .expect("an event");
        let Some(event) = next.unwrap() else { break };
        events.push(event);
    }
    events
}

fn document(event: &StreamEvent) -> Value {
    serde_json::from_str(&event.data).unwrap()
}

fn emit(text: &str, count: u32) -> Value {
    json!({ "type": "status", "fake": "emit", "text": text, "count": count })
}

async fn workspace(setup: Setup) -> (Daemon, String, TempDir) {
    let daemon = daemon(setup).await;
    let folder = temp_dir();
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    (daemon, id, folder)
}

#[tokio::test]
async fn open_with_stream_hello_and_continue_from_the_last_event_id_without_a_gap() {
    let (daemon, id, _folder) = workspace(Setup::default()).await;
    let first = events(&daemon, &id, 1, None).await.remove(0);
    assert_eq!(
        document(&first),
        json!({
            "type": "stream.hello", "protocolVersion": 1, "epoch": EPOCH, "cursor": 1, "resumed": false,
        })
    );
    assert_eq!(first.id, Some(format!("{EPOCH}-1")));

    daemon.send(&id, emit("a", 3)).await.unwrap();
    let resumed = events(&daemon, &id, 4, first.id.as_deref()).await;
    let hello = document(&resumed[0]);
    assert_eq!(
        (&hello["resumed"], &hello["cursor"]),
        (&json!(true), &json!(4))
    );
    let ids: Vec<_> = resumed[1..]
        .iter()
        .filter_map(|event| event.id.clone())
        .collect();
    assert_eq!(ids, [2, 3, 4].map(|cursor| format!("{EPOCH}-{cursor}")));
    let texts: Vec<_> = resumed[1..]
        .iter()
        .map(|event| document(event)["text"].clone())
        .collect();
    assert_eq!(texts, ["a-0", "a-1", "a-2"]);

    let mut live = daemon.client.events(&id, None).await.unwrap();
    live.next_event().await.unwrap();
    daemon.send(&id, emit("live", 1)).await.unwrap();
    let event = live.next_event().await.unwrap().unwrap();
    assert_eq!(document(&event)["text"], "live-0");
    drop(live);
    let workspace = daemon.registry.get(&id).unwrap();
    until("the reader is gone", || workspace.info().clients == 0).await;
}

#[tokio::test]
async fn say_why_a_stream_cannot_continue_so_the_client_reloads_state() {
    let ring = RingLimits {
        max_entries: 2,
        max_chars: 1_000_000,
    };
    let (daemon, id, _folder) = workspace(Setup {
        ring,
        ..Setup::default()
    })
    .await;
    daemon.send(&id, emit("b", 5)).await.unwrap();
    // The ring holds two entries: an older position and one from the future both expire.
    for (after, reason) in [
        ("nonsense".to_owned(), "invalid_cursor"),
        (format!("{}-6", "0".repeat(16)), "epoch_changed"),
        (format!("{EPOCH}-1"), "cursor_expired"),
        (format!("{EPOCH}-99"), "cursor_expired"),
    ] {
        let hello = document(&events(&daemon, &id, 1, Some(&after)).await[0]);
        assert_eq!(
            (&hello["resumed"], &hello["reason"]),
            (&json!(false), &json!(reason)),
            "{after}"
        );
    }
    let hello = document(&events(&daemon, &id, 1, Some(&format!("{EPOCH}-4"))).await[0]);
    assert_eq!(
        (&hello["resumed"], &hello["cursor"]),
        (&json!(true), &json!(6))
    );
}

#[tokio::test]
async fn a_client_gets_everything_the_ring_still_holds_however_far_it_is_behind() {
    let (daemon, id, _folder) = workspace(Setup::default()).await;
    daemon.send(&id, emit("far", 4_900)).await.unwrap();
    let missed = events(&daemon, &id, 4_901, Some(&format!("{EPOCH}-1"))).await;
    assert_eq!(document(missed.last().unwrap())["text"], "far-4899");
    let workspace = daemon.registry.get(&id).unwrap();
    until("the reader is gone", || workspace.info().clients == 0).await;
}

#[tokio::test]
async fn a_closed_workspace_ends_its_streams() {
    let (daemon, id, _folder) = workspace(Setup::default()).await;
    let mut reader = daemon.client.events(&id, None).await.unwrap();
    reader.next_event().await.unwrap().unwrap();
    daemon.client.close(&id).await.unwrap();
    assert_eq!(
        timeout(Duration::from_secs(5), reader.next_event())
            .await
            .unwrap()
            .unwrap(),
        None
    );
}
