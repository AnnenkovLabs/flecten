use std::sync::atomic::Ordering;
use std::time::Duration;

use fl_ports::testing::text_turn;
use fl_proto_services::lines::LinesWatchResult;
use serde_json::{Value, json};

use crate::support::{Stage, call, lock, row, until};

async fn watch(stage: &Stage, more: Value) -> String {
    let mut watch = json!({
        "title": "Builds", "instruction": "Look at the builds", "news": "Failures",
        "when": { "event": "task.failed" }, "respectRest": false,
    });
    for (key, value) in more.as_object().unwrap() {
        watch[key] = value.clone();
    }
    stage.line().save_watch(watch).await.unwrap()
}

#[tokio::test]
async fn a_watch_looks_with_reading_tools_and_reports_to_its_line() {
    let stage = Stage::new(vec![
        call(
            "note",
            "notes",
            json!({ "operation": "checkpoint", "text": "Seen up to 41" }),
        ),
        call("report", "report", json!({ "text": "Build 42 failed" })),
        text_turn("done"),
        text_turn("noted"),
    ])
    .await;
    let line = stage.line();
    let id = watch(&stage, json!({})).await;
    let found = line.watch(&id).unwrap();
    line.start_watch(
        found,
        fl_base::time::now_ms(),
        Some("Task failed".to_owned()),
    )
    .await
    .unwrap();
    let requests = stage.model.requests();
    let names: Vec<_> = requests[0]
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect();
    assert_eq!(names, ["tasks", "notes", "report"]);
    let tasks = &requests[0].tools[0].parameters["properties"]["operation"]["enum"];
    assert!(
        !tasks.as_array().unwrap().contains(&json!("stop")),
        "{tasks}"
    );
    assert!(requests[0].system.contains("Task failed"));
    // The line hears of it without a gate of its own only through a thread, so it is asked first.
    assert!(stage.seen().contains("Build 42 failed"));
    let watch = line.watch(&id).unwrap().watch;
    assert_eq!(watch.last_result, Some(LinesWatchResult::Reported));
    let notes = stage.profile.join("lines/lines/scouts").join(&id);
    let notes: Vec<_> = std::fs::read_dir(notes).unwrap().collect();
    assert_eq!(notes.len(), 1);
    stage.end().await;
}

#[tokio::test]
async fn a_background_run_is_stopped_by_ten_minutes_of_silence() {
    let stage = Stage::new(Vec::new()).await;
    let line = stage.line();
    let id = watch(&stage, json!({})).await;
    stage.silent.store(true, Ordering::SeqCst);
    let run = line.start_watch(line.watch(&id).unwrap(), fl_base::time::now_ms(), None);
    let run = tokio::spawn(run);
    until("the run", || !lock(&line.book).scouts.is_empty()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(9 * 60)).await;
    assert!(!run.is_finished());
    tokio::time::advance(Duration::from_secs(61)).await;
    tokio::time::resume();
    run.await.unwrap().unwrap();
    let watch = line.watch(&id).unwrap().watch;
    assert_eq!(watch.last_result, Some(LinesWatchResult::Failed));
    assert!(lock(&line.book).scouts.is_empty());
    stage.end().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_check_that_finds_nothing_costs_no_model_and_leaves_no_process() {
    let stage = Stage::new(Vec::new()).await;
    let line = stage.line();
    let marker = stage.profile.join("late");
    let slow = format!("(sleep 2; touch '{}') & sleep 30", marker.display());
    for (command, seconds) in [("exit 1", 30), (slow.as_str(), 1)] {
        let check = json!({ "command": command, "timeoutSeconds": seconds });
        let id = watch(&stage, json!({ "id": "checked", "check": check })).await;
        line.start_watch(line.watch(&id).unwrap(), fl_base::time::now_ms(), None)
            .await
            .unwrap();
        let watch = line.watch(&id).unwrap().watch;
        assert_eq!(watch.last_result, Some(LinesWatchResult::Skipped));
    }
    assert!(stage.model.requests().is_empty());
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!marker.exists());
    stage.end().await;
}

#[tokio::test]
async fn a_finished_task_starts_the_watches_that_wait_for_it() {
    let stage = Stage::new(vec![text_turn("")]).await;
    let line = stage.line();
    let id = watch(&stage, json!({ "when": { "event": "task.finished" } })).await;
    let args =
        json!({ "project": stage.project, "title": "Build", "brief": "Build", "sandbox": false });
    let args = fl_atlas::lines::Delegate::parse(args).unwrap();
    let session = line
        .tasks
        .delegate(args, &line.signal, None)
        .await
        .unwrap()
        .session_id;
    let ended = json!({
        "kind": "task", "project": stage.project, "sessionId": session, "state": "finished",
        "source": "", "body": "All built", "trust": "relay", "dedupeKey": "end",
    });
    stage.model.push(text_turn(""));
    stage.home.relay(ended).await.unwrap();
    until("the watch", || {
        line.watch(&id).unwrap().watch.last_result.is_some()
    })
    .await;
    let woken = row(&line, |row| {
        row.entry.act.is_some() && row.dedupe_key.is_some()
    })
    .unwrap();
    assert_eq!(woken.entry.source, format!("{}: Build", stage.project));
    assert_eq!(woken.entry.title.as_deref(), Some("Build"));
    stage.end().await;
}
