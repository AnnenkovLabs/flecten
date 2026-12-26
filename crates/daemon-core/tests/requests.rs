use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_daemon_core::{Retention, WorkspaceState, locate_daemon};
use serde_json::json;

use crate::raw::ask;
use crate::support::{Setup, code, daemon};

#[tokio::test]
async fn returns_the_response_of_the_runtime_and_keeps_a_given_request_id() {
    let daemon = daemon(Setup {
        command_timeout: Duration::from_millis(200),
        ..Setup::default()
    })
    .await;
    let folder = temp_dir();
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    let generated = daemon
        .send(&id, json!({ "type": "sessions.list", "text": "привет" }))
        .await
        .unwrap();
    assert_eq!(generated["echo"], "sessions.list");
    assert_eq!(generated["text"], "привет");
    assert!(
        generated["requestId"]
            .as_str()
            .unwrap()
            .starts_with("http-")
    );
    let named = daemon
        .send(&id, json!({ "type": "status", "requestId": "mine" }))
        .await
        .unwrap();
    assert_eq!(named["requestId"], "mine");

    let silent = daemon
        .send(&id, json!({ "type": "status", "fake": "silent" }))
        .await;
    assert_eq!(
        silent.as_ref().unwrap_err().message,
        "no response within 200 ms"
    );
    assert_eq!(code(silent), (504, "command_timeout".into()));
    assert_eq!(
        daemon.send(&id, json!({ "type": "status" })).await.unwrap()["ok"],
        true
    );
}

#[tokio::test]
async fn a_restart_needs_idle_workspaces_and_shutdown_ends_the_work() {
    let daemon = daemon(Setup::default()).await;
    let folder = temp_dir();
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    assert_eq!(ask(&daemon, "POST /v1/restart", &[], "").await.status, 401);
    daemon.script.busy.store(true, SeqCst);
    assert_eq!(
        code(daemon.client.restart().await),
        (409, "command_refused".into())
    );
    assert_eq!(
        daemon.send(&id, json!({ "type": "status" })).await.unwrap()["ok"],
        true
    );
    daemon.script.busy.store(false, SeqCst);
    daemon.client.restart().await.unwrap();
    assert_eq!(daemon.client.workspaces().await.unwrap(), []);

    daemon.client.shutdown().await.unwrap();
    assert_eq!(daemon.shutdowns.load(SeqCst), 1);
    assert_eq!(
        code(daemon.client.shutdown().await),
        (503, "shutting_down".into())
    );
    assert_eq!(
        code(daemon.client.workspaces().await),
        (503, "shutting_down".into())
    );
    assert!(daemon.client.hello().await.is_ok());
    daemon.server.stop().await;
    assert!(daemon.client.hello().await.is_err());
}

#[tokio::test]
async fn closing_a_workspace_stops_its_runtime_and_never_takes_the_home_of_lines() {
    let (folder, home) = (temp_dir(), temp_dir());
    let home = home.to_str().unwrap().to_owned();
    let setup = Setup {
        home: Some(home.clone()),
        retain: Retention::Clients,
        ..Setup::default()
    };
    let daemon = daemon(setup).await;
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    let workspace = daemon.registry.get(&id).unwrap();
    daemon.client.close(&id).await.unwrap();
    assert_eq!(workspace.info().state, WorkspaceState::Stopped);
    assert_eq!(
        code(daemon.client.close(&id).await),
        (404, "workspace_not_found".into())
    );

    let lines = daemon.running(&home).await;
    assert!(lines.lines);
    assert_eq!(
        code(daemon.client.close(&lines.id).await),
        (409, "command_refused".into())
    );
    assert!(daemon.registry.close(&lines.id, true).await.unwrap());
    assert!(!daemon.registry.close(&lines.id, true).await.unwrap());
}

#[tokio::test]
async fn nobody_answers_for_a_profile_without_a_daemon() {
    assert!(locate_daemon(&temp_dir()).await.unwrap().is_none());
}
