use std::sync::atomic::Ordering::SeqCst;

use fl_base::testing::temp_dir;
use fl_daemon_core::{Retention, WorkspaceState};
use serde_json::json;

use crate::script::LOCKED;
use crate::support::{Setup, code, daemon, until};
use crate::ws::open;

#[tokio::test]
async fn reports_a_crash_fails_what_was_waiting_and_starts_again_on_the_next_command() {
    let daemon = daemon(Setup {
        retain: Retention::Clients,
        ..Setup::default()
    })
    .await;
    let folder = temp_dir();
    let info = daemon.running(folder.to_str().unwrap()).await;
    let mut socket = open(&daemon, &info.id, "?client=client-a").await;
    socket
        .send(json!({ "type": "status", "fake": "silent", "requestId": "waiting" }))
        .await;
    socket
        .send(json!({ "type": "nope", "requestId": "read" }))
        .await;
    socket.answer("read").await;
    let crash = daemon
        .send(&info.id, json!({ "type": "status", "fake": "crash" }))
        .await;
    assert_eq!(code(crash), (502, "runtime_exited".into()));

    let exit = socket
        .message("an exit", |message| message["type"] == "agent.exit")
        .await;
    assert_eq!(exit, json!({ "type": "agent.exit", "code": 3 }));
    assert_eq!(socket.seen(), ["read", "waiting", "agent.exit"]);
    assert_eq!(
        socket.answer("waiting").await["error"],
        "agent exited before completing the request"
    );
    assert_eq!(daemon.exits(), 1);

    assert_eq!(
        daemon
            .send(&info.id, json!({ "type": "status" }))
            .await
            .unwrap()["ok"],
        true
    );
    assert_ne!(
        daemon.state(&info.id, WorkspaceState::Running).await.pid,
        info.pid
    );
}

#[tokio::test]
async fn reports_a_line_that_is_not_json_without_losing_the_stream() {
    let daemon = daemon(Setup::default()).await;
    let folder = temp_dir();
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    let mut socket = open(&daemon, &id, "").await;
    let garbage = json!({ "type": "status", "fake": "garbage" });
    assert_eq!(daemon.send(&id, garbage).await.unwrap()["ok"], true);
    let error = socket
        .message("an error", |message| message["code"] == "protocol")
        .await;
    assert_eq!(
        error,
        json!({ "type": "error", "code": "protocol", "message": "agent sent invalid JSON" })
    );

    let failed = json!({ "type": "error", "code": "startup_failed", "message": "no config" });
    daemon
        .send(
            &id,
            json!({ "type": "status", "fake": "write", "message": failed }),
        )
        .await
        .unwrap();
    assert_eq!(
        *daemon.logged.lock().unwrap(),
        [format!("[{id}] runtime did not start: no config")]
    );
}

#[tokio::test]
async fn a_locked_project_starts_only_on_a_retry_a_new_task_or_a_reopen() {
    let daemon = daemon(Setup::default()).await;
    daemon.script.locked.store(true, SeqCst);
    let folder = temp_dir();
    let cwd = folder.to_str().unwrap();
    let id = daemon.client.open(cwd, false).await.unwrap().id;
    daemon.state(&id, WorkspaceState::Locked).await;
    until("the first exit", || daemon.exits() == 1).await;
    let mut socket = open(&daemon, &id, "?client=client-a").await;
    for cycle in ["poll-0", "poll-1"] {
        socket.send(json!({ "type": "status" })).await;
        socket
            .send(json!({ "type": "modules.list", "requestId": cycle }))
            .await;
        assert_eq!(
            socket.answer(cycle).await,
            json!({ "type": "response", "requestId": cycle, "ok": false, "error": LOCKED })
        );
    }
    assert_eq!(daemon.script.starts(), 1);
    for kind in ["hello", "run"] {
        socket
            .send(json!({ "type": kind, "requestId": kind }))
            .await;
        assert_eq!(socket.answer(kind).await["ok"], false);
    }
    assert_eq!(daemon.script.starts(), 3);
    daemon.client.open(cwd, false).await.unwrap();
    until("the fourth exit", || daemon.exits() == 4).await;
    assert_eq!(daemon.script.starts(), 4);

    daemon.script.locked.store(false, SeqCst);
    socket
        .send(json!({ "type": "hello", "requestId": "free" }))
        .await;
    assert_eq!(socket.answer("free").await["ok"], true);
    daemon.state(&id, WorkspaceState::Running).await;
}

#[tokio::test]
async fn what_comes_while_the_runtime_stops_goes_to_the_next_one() {
    let daemon = daemon(Setup {
        retain: Retention::Clients,
        ..Setup::default()
    })
    .await;
    let folder = temp_dir();
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    daemon.script.slow_stop.store(true, SeqCst);
    open(&daemon, &id, "").await.close(1000).await;
    until("the runtime stops", || {
        daemon.script.starts() == 1 && daemon.exits() == 0
    })
    .await;
    let answered = daemon
        .send(&id, json!({ "type": "sessions.list" }))
        .await
        .unwrap();
    assert_eq!(answered["echo"], "sessions.list");
    assert_eq!((daemon.script.starts(), daemon.exits()), (2, 1));
}
