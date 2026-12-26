use serde_json::json;

use crate::provider::{Turn, serve};
use crate::support::{CHAT, Home};

#[tokio::test]
async fn old_storage_moves_before_the_project_opens() {
    let home = Home::new(&serve(Vec::new()).await);
    let old = home.project.join(".liquid");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("memory.json"), "{}").unwrap();
    let mut sidecar = home.start();
    let state = sidecar.of("storage.migration").await["migration"].clone();
    assert_eq!(
        (&state["phase"], &state["version"]),
        (&json!("required"), &json!(1))
    );
    let refused = sidecar.ask(json!({ "type": "sessions.list" })).await;
    let text = "Complete storage migration before opening the core.";
    assert_eq!(
        (&refused["ok"], &refused["error"]),
        (&json!(false), &json!(text))
    );
    let early = sidecar.ask(json!({ "type": "storage.accept" })).await;
    assert_eq!(early["error"], "Storage migration has not completed.");

    sidecar.get(json!({ "type": "storage.migrate" })).await;
    let done = |message: &serde_json::Value| message["migration"]["phase"] == "complete";
    sidecar.until(done).await;
    sidecar.get(json!({ "type": "storage.accept" })).await;
    sidecar.of("status").await;
    let answer = sidecar.get(json!({ "type": "storage.status" })).await;
    assert_eq!(answer["migration"], json!(null));
    sidecar.get(json!({ "type": "sessions.list" })).await;
    sidecar.end().await;
}

/// With a state folder of its own a run keeps everything it writes for itself out of the project.
#[tokio::test]
async fn another_state_folder_leaves_the_project_clean() {
    let turns = vec![
        Turn::Tool("bash", json!({ "command": "echo done" })),
        Turn::Text("<summary>Ready.</summary>"),
    ];
    let home = Home::new(&serve(turns).await);
    let state = home.dir.join("state/isolated");
    let mut sidecar = home.start_with(&[("FLECTEN_STATE_DIR", &state)]);
    sidecar.get(json!({ "type": "trust.accept" })).await;
    assert_eq!(sidecar.run(CHAT, "Go").await["summary"], "Ready.");
    sidecar.end().await;
    for name in [".flecten", ".liquid", ".flecten-scratch"] {
        // The look for old data makes the folder itself, and nothing in it.
        let found = std::fs::read_dir(home.project.join(name))
            .into_iter()
            .flatten();
        let found: Vec<_> = found.map(|entry| entry.unwrap().path()).collect();
        assert!(found.is_empty(), "{found:?}");
    }
    assert!(
        state
            .join("sessions")
            .join(CHAT)
            .join("events.jsonl")
            .is_file()
    );
}
