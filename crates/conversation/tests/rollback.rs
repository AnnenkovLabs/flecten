//! The Talker takes back what the Worker changed.

use std::sync::Arc;

use fl_checkpoints::CheckpointStore;
use fl_events::ToolResult;
use fl_events::event::RunRole;
use fl_ports::testing::FakeTool;
use fl_ports::{CheckpointCapture, Checkpoints, FileImage, FileImages};
use serde_json::{Value, json};

use crate::support::*;

/// What a tool of a session did to `a.txt`.
fn change(session: &str) -> CheckpointCapture {
    let images = |content: &str| {
        let image = FileImage {
            content: content.into(),
            mode: None,
        };
        FileImages::from([("a.txt".to_owned(), Some(image))])
    };
    CheckpointCapture {
        paths: vec!["a.txt".to_owned()],
        label: "write a.txt".to_owned(),
        tool: "write".to_owned(),
        session_id: Some(session.to_owned()),
        before: images("as it was"),
        after: Some(images("changed")),
        gap: None,
        command: None,
        started_at: None,
    }
}

#[tokio::test]
async fn the_talker_puts_back_the_files_the_worker_changed() {
    let (talker, turns) = talking(vec![start("Change it."), text("It runs.")]);
    let never = Gate::new();
    let worker = work(vec![
        call("w", "write", json!({})),
        call("h", "wait", json!({})),
    ]);
    let mut write = FakeTool::new("write", "");
    write.answer = Arc::new(|_, context| {
        Box::pin(async move {
            let store = context.checkpoints.clone().expect("checkpoints");
            let capture = change(&context.session_id);
            let made = store.capture(capture, context.signal.clone()).await?;
            std::fs::write(context.cwd.join("a.txt"), "changed")?;
            Ok(ToolResult {
                data: Some(json!({ "checkpointId": made.id })),
                ..ToolResult::ok("written".to_owned())
            })
        })
    });
    let project = Project::new(
        &talker,
        &worker,
        vec![Arc::new(write), gated_tool("wait", &never, RunRole::Worker)],
    );
    let file = project.dir.join("a.txt");
    std::fs::write(&file, "as it was").unwrap();
    let store = Arc::new(CheckpointStore::new(&project.dir, None));
    lock(&project.options).checkpoints = Some(store.clone());
    let chat = project.open().await;
    let back = |id: &Value| {
        let args = json!({ "operation": "rollback", "checkpointId": id });
        call("b", "worker", args)
    };
    chat.run("Change it").await;
    until("the second call", || chat.worker("tool.started").len() == 2).await;
    let id = chat.status().await["worker"]["checkpointId"].clone();
    assert!(id.is_string());
    let early = command(&chat, &talker, &turns, back(&id)).await;
    assert!(!early.ok, "the Worker still works");
    chat.stop(true).await;
    until("the stop", || chat.phase() == "stopped").await;
    until("the chat rests", || !chat.session.is_busy()).await;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed");
    let foreign = store.capture(change("s_other"), Gate::new()).await.unwrap();
    let foreign = command(&chat, &talker, &turns, back(&json!(foreign.id))).await;
    assert!(!foreign.ok, "a change of another chat");

    let result = command(&chat, &talker, &turns, back(&id)).await;
    assert!(result.ok, "{:?}", result.error);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "as it was");
}
