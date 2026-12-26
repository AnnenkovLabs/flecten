use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use fl_base::Error;
use fl_base::testing::temp_dir;
use fl_daemon_core::{ServerRuntimes, WorkspaceState};
use fl_proto_services::server::ProjectLocation;
use serde_json::json;
use tokio::time::sleep;

use crate::support::{Setup, code, daemon, daemon_with};

#[tokio::test]
async fn all_workspaces_agree_to_stop_or_go_on_as_before() {
    let daemon = daemon(Setup::default()).await;
    let (first, second) = (temp_dir(), temp_dir());
    let cwd = first.to_str().unwrap();
    let id = daemon.running(cwd).await.id;
    let other = daemon
        .client
        .open(second.to_str().unwrap(), true)
        .await
        .unwrap();
    daemon.state(&other.id, WorkspaceState::Running).await;
    let registry = &daemon.registry;
    assert!(!registry.busy().await);

    daemon.script.busy.store(true, SeqCst);
    assert!(registry.busy().await);
    let refused = registry.prepare_restart().await;
    assert_eq!(
        refused.as_ref().unwrap_err().message,
        "wait for active workspaces to become idle"
    );
    assert_eq!(code(refused), (409, "command_refused".into()));
    assert_eq!(
        daemon.send(&id, json!({ "type": "status" })).await.unwrap()["ok"],
        true
    );

    daemon.script.busy.store(false, SeqCst);
    let folders: Vec<_> = registry.prepare_restart().await.unwrap();
    assert_eq!(
        json!(folders),
        json!([{ "cwd": cwd, "projectless": false }, { "cwd": second.to_str(), "projectless": true }])
    );
    // Until the new daemon is there, nothing begins here.
    assert_eq!(
        code(registry.prepare_restart().await),
        (409, "command_refused".into())
    );
    assert_eq!(
        code(daemon.client.open(cwd, false).await),
        (503, "shutting_down".into())
    );
    assert_eq!(
        code(daemon.client.close(&id).await),
        (503, "shutting_down".into())
    );
    let refused = daemon.send(&id, json!({ "type": "status" })).await;
    assert_eq!(
        refused.as_ref().unwrap_err().message,
        "daemon is restarting"
    );
    assert_eq!(code(refused), (409, "command_refused".into()));

    registry.cancel_restart();
    assert_eq!(
        daemon.send(&id, json!({ "type": "status" })).await.unwrap()["ok"],
        true
    );
}

#[tokio::test]
async fn a_restart_waits_for_a_burst_of_reads_to_finish() {
    let daemon = daemon(Setup::default()).await;
    let folder = temp_dir();
    let id = daemon.running(folder.to_str().unwrap()).await.id;
    let workspace = daemon.registry.get(&id).unwrap();
    let slow = json!({ "type": "settings.get", "requestId": "slow", "delayMs": 200 });
    let slow = fl_ports::CommandInput::parse(slow).unwrap();
    let answer = workspace.request(slow, Duration::from_secs(5), None);
    assert!(workspace.awaits("slow"));
    assert_eq!(daemon.registry.prepare_restart().await.unwrap().len(), 1);
    assert!(answer.await.is_ok());
}

#[tokio::test]
async fn a_folder_elsewhere_gets_the_runtime_of_its_place() {
    let daemon = daemon_with(Setup::default(), |options| {
        let spawn = Arc::clone(&options.spawn);
        options.computers = Some(Arc::new(move |id| match id {
            "pc_0123456789abcdef" => Ok(Arc::clone(&spawn)),
            _ => Err(Error::invalid("Unknown computer.")),
        }));
    })
    .await;
    let open = |cwd: &str, location: &str| {
        daemon
            .registry
            .open(json!({ "cwd": cwd, "location": location }))
    };
    let refused = open("/srv/app", "server");
    assert_eq!(
        refused.as_ref().err().unwrap().message,
        "This computer is not linked to a server."
    );
    assert_eq!(code(refused), (409, "command_refused".into()));
    assert_eq!(
        open("/a", "pc_fedcba9876543210").err().unwrap().message,
        "Unknown computer."
    );
    assert_eq!(
        code(open("app", "pc_0123456789abcdef")),
        (422, "invalid_workspace".into())
    );

    let there = open(r"C:\Users\me\app", "pc_0123456789abcdef").unwrap();
    assert_eq!(
        there.location(),
        Some(&ProjectLocation::Computer("pc_0123456789abcdef".into()))
    );
    daemon.state(there.id(), WorkspaceState::Running).await;
    // Its own daemon decides whether it is at work, so it never holds up a restart here.
    daemon.script.busy.store(true, SeqCst);
    assert_eq!(daemon.registry.prepare_restart().await.unwrap(), []);
    // It stops once nobody looks at it.
    sleep(Duration::from_millis(400)).await;
    assert_eq!(there.info().state, WorkspaceState::Stopped);
}

#[tokio::test]
async fn the_home_of_lines_on_the_server_is_known_by_its_folder() {
    let daemon = daemon_with(Setup::default(), |options| {
        options.server = Some(ServerRuntimes {
            spawn: Arc::clone(&options.spawn),
            home: Arc::new(|| Some("/srv/lines".to_owned())),
        });
    })
    .await;
    let open = |cwd| {
        daemon
            .registry
            .open(json!({ "cwd": cwd, "location": "server" }))
            .unwrap()
    };
    let (home, app) = (open("/srv/lines"), open("/srv/app"));
    assert_eq!((home.is_lines_home(), app.is_lines_home()), (true, false));
    assert_eq!(daemon.registry.remote().len(), 2);
    let info = json!(app.info());
    assert_eq!(
        (&info["location"], info.get("lines")),
        (&json!("server"), None)
    );
}
