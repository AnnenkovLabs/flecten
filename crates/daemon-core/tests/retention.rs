use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_daemon_core::{Retention, WorkspaceState};
use serde_json::json;
use tokio::time::sleep;

use crate::support::{Setup, daemon};
use crate::ws::open;

fn clients(grace: u64) -> Setup {
    Setup {
        retain: Retention::Clients,
        grace: Duration::from_millis(grace),
        ..Setup::default()
    }
}

#[tokio::test]
async fn stops_when_the_last_client_lets_go_and_starts_again_on_demand() {
    let daemon = daemon(clients(60_000)).await;
    let folder = temp_dir();
    let info = daemon.running(folder.to_str().unwrap()).await;
    let first = open(&daemon, &info.id, "").await;
    let second = open(&daemon, &info.id, "").await;
    first.close(1000).await;
    sleep(Duration::from_millis(50)).await;
    assert_eq!(daemon.registry.list()[0].state, WorkspaceState::Running);
    second.close(1000).await;
    // A stop the daemon asked for is not reported as a crash: the cursor did not move.
    let stopped = daemon.state(&info.id, WorkspaceState::Stopped).await;
    assert_eq!((stopped.cursor, stopped.pid), (info.cursor, None));
    assert_eq!(
        daemon
            .send(&info.id, json!({ "type": "status" }))
            .await
            .unwrap()["ok"],
        true
    );
}

#[tokio::test]
async fn waits_for_a_dropped_client_and_for_an_agent_at_work() {
    let daemon = daemon(clients(150)).await;
    let folder = temp_dir();
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    open(&daemon, &id, "").await.close(4000).await;
    let back = open(&daemon, &id, "").await;
    sleep(Duration::from_millis(400)).await;
    assert_eq!(daemon.script.starts(), 1);
    assert_eq!(daemon.registry.list()[0].state, WorkspaceState::Running);

    daemon.script.busy.store(true, SeqCst);
    back.close(4000).await;
    sleep(Duration::from_millis(400)).await;
    assert_eq!(daemon.registry.list()[0].state, WorkspaceState::Running);
    daemon.script.busy.store(false, SeqCst);
    daemon.state(&id, WorkspaceState::Stopped).await;
}

#[tokio::test]
async fn a_task_keeps_the_runtime_without_any_client() {
    let daemon = daemon(clients(50)).await;
    let folder = temp_dir();
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    let task = daemon.registry.get(&id).unwrap().retain_task();
    sleep(Duration::from_millis(250)).await;
    assert_eq!(daemon.registry.list()[0].state, WorkspaceState::Running);
    drop(task);
    daemon.state(&id, WorkspaceState::Stopped).await;
}
