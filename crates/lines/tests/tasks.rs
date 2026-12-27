use std::time::Duration;

use std::sync::Arc;

use fl_atlas::lines::{Delegate, TaskRequest};
use fl_base::Abort;
use fl_events::command::RunCommand;
use fl_lines::Line;
use fl_ports::testing::text_turn;
use fl_proto_services::lines::LinesTaskState;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::support::{Stage, call, desktop, lock, row, say, until};

fn request(fields: Value) -> TaskRequest {
    serde_json::from_value(fields).unwrap()
}

#[tokio::test]
async fn tasks_name_every_missing_field_and_continue_sends_the_given_words() {
    let stage = Stage::new(Vec::new()).await;
    let line = stage.line();
    let status = request(json!({ "operation": "status" }));
    let missing = line
        .tasks
        .perform(status, &line.signal, false)
        .await
        .unwrap_err();
    assert_eq!(missing.message, "status needs project and sessionId.");
    let more = request(json!({
        "operation": "continue", "project": stage.project, "sessionId": "s", "text": "Also add tests",
    }));
    line.tasks.perform(more, &line.signal, false).await.unwrap();
    let sent = json!({
        "type": "run", "sessionId": "s", "prompt": "Also add tests", "continuation": false,
        "origin": "lines",
    });
    assert_eq!(stage.daemon.commands(), [sent]);
    stage.end().await;
}

#[tokio::test]
async fn a_line_works_only_in_its_own_projects() {
    let stage = Stage::new(vec![text_turn("")]).await;
    let project = stage.project.clone();
    let delegate = |id: &str| {
        let args = json!({ "project": project, "title": "List files", "brief": "List files", "sandbox": false });
        call(id, "delegate", args)
    };
    let other = json!({ "name": "Other", "projects": ["/elsewhere"] });
    stage.home.create(other).await.unwrap();
    let other = stage.home.find("other").unwrap();
    until("the greeting", || !stage.model.requests().is_empty()).await;
    for turn in [
        delegate("work"),
        say("started", &[]),
        delegate("outside"),
        say("refused", &[]),
    ] {
        stage.model.push(turn);
    }
    stage.say(&stage.line(), "List the files").await;
    let work = stage.result("work").unwrap();
    assert!(work.ok);
    let task = lock(&stage.line().book).tasks[0].clone();
    assert_eq!(work.data.unwrap()["sessionId"], task.session_id.as_str());
    assert_eq!(stage.daemon.kinds(), ["run"]);
    stage.say(&other, "List the files").await;
    let refused = stage.result("outside").unwrap().error.unwrap();
    assert_eq!(
        refused,
        "This project is not one of yours. It belongs to Lines."
    );
    assert!(lock(&other.book).tasks.is_empty());
    stage.end().await;
}

#[tokio::test]
async fn a_file_of_the_person_goes_to_the_task_its_message_is_about() {
    let stage = Stage::new(vec![say("seen", &[])]).await;
    let line = stage.line();
    let picture = format!("{}/shot.png", stage.project);
    std::fs::write(&picture, "pixels").unwrap();
    let message = RunCommand {
        prompt: "Fix this button".into(),
        attachments: Some(vec![picture.clone()]),
        ..RunCommand::default()
    };
    line.person(message, desktop(), None).await.unwrap();
    let id = row(&line, |row| row.text.as_deref() == Some("Fix this button"))
        .unwrap()
        .entry
        .id;
    let args = json!({ "project": stage.project, "title": "Fix", "brief": "Fix the button",
        "sandbox": false, "attach": [id] });
    let args: Delegate = serde_json::from_value(args).unwrap();
    line.tasks.delegate(args, &line.signal, None).await.unwrap();
    let sent = stage.daemon.commands().pop().unwrap();
    assert_eq!(
        (&sent["type"], &sent["attachments"]),
        (&json!("run"), &json!([picture]))
    );
    assert!(sent["prompt"].as_str().unwrap().contains("Fix this button"));
    stage.end().await;
}

#[tokio::test]
async fn a_project_that_is_gone_does_not_hide_the_others() {
    let stage = Stage::new(Vec::new()).await;
    let line = stage.line();
    let gone = format!("{}/gone", stage.project);
    std::fs::create_dir(&gone).unwrap();
    for project in [&gone, &stage.project] {
        let args =
            json!({ "project": project, "title": "Build", "brief": "Build", "sandbox": false });
        let args = Delegate::parse(args).unwrap();
        line.tasks.delegate(args, &line.signal, None).await.unwrap();
    }
    std::fs::remove_dir(&gone).unwrap();
    *lock(&stage.daemon.open) = vec![gone.clone(), stage.project.clone()];
    stage
        .daemon
        .answers(|_| async { json!({ "ok": true, "sessions": [] }) });
    let all = request(json!({ "operation": "list" }));
    let listed = line.tasks.perform(all, &line.signal, false).await.unwrap();
    assert!(
        listed.contains(&format!("Could not read {gone}: ")),
        "{listed}"
    );
    let one = request(json!({ "operation": "list", "project": gone }));
    assert!(line.tasks.perform(one, &line.signal, false).await.is_err());
    stage.end().await;
}

/// Queues a task of a computer that comes online right after, and makes sandboxes wait for a permit.
async fn queued(stage: &Stage) -> (Arc<Line>, Arc<Semaphore>) {
    let line = stage.line();
    let laptop = json!({
        "id": "laptop", "name": "Laptop", "online": false, "lastSeenAt": "",
        "projects": [{ "name": "app", "path": stage.project }],
    });
    lock(&stage.daemon.computers).push(laptop);
    let args = json!({ "project": stage.project, "title": "Later", "brief": "Later" });
    let args = Delegate::parse(args).unwrap();
    line.tasks.delegate(args, &line.signal, None).await.unwrap();
    assert_eq!(lock(&line.book).tasks[0].state, LinesTaskState::Queued);
    let ready = Arc::new(Semaphore::new(0));
    let permits = ready.clone();
    stage.daemon.answers(move |command| {
        let permits = permits.clone();
        async move {
            if command["type"] == "sandboxes.create" {
                permits.acquire().await.unwrap().forget();
            }
            json!({ "ok": true, "sandbox": { "id": "box" }, "sessionId": "s_box" })
        }
    });
    lock(&stage.daemon.computers)[0]["online"] = true.into();
    (line, ready)
}

fn queue_file(stage: &Stage) -> Value {
    let path = stage.profile.join("lines/lines/queue.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[tokio::test]
async fn a_queued_task_stays_queued_until_its_sandbox_is_ready_and_it_runs() {
    let stage = Stage::new(Vec::new()).await;
    let (line, ready) = queued(&stage).await;
    let started = {
        let line = line.clone();
        tokio::spawn(async move { line.tasks.start_queued(&line.signal).await })
    };
    until("the sandbox", || stage.daemon.kinds().len() == 1).await;
    assert_eq!(queue_file(&stage)[0]["title"], "Later");
    line.tasks.start_queued(&line.signal).await.unwrap();
    assert_eq!(stage.daemon.kinds(), ["sandboxes.create"]);
    ready.add_permits(1);
    started.await.unwrap().unwrap();
    assert_eq!(stage.daemon.kinds(), ["sandboxes.create", "run"]);
    assert_eq!(stage.daemon.commands()[1]["sessionId"], "s_box");
    assert_eq!(queue_file(&stage), json!([]));
    let task = lock(&line.book).tasks[0].clone();
    assert_eq!(task.session_id, "s_box");
    assert_eq!(task.state, LinesTaskState::Running);
    stage.end().await;
}

#[tokio::test]
async fn stopping_while_a_sandbox_is_made_keeps_the_task_queued_and_removes_the_sandbox() {
    let stage = Stage::new(Vec::new()).await;
    let (line, ready) = queued(&stage).await;
    let stopping = Abort::new();
    let started = {
        let (line, stopping) = (line.clone(), stopping.clone());
        tokio::spawn(async move { line.tasks.start_queued(&stopping).await })
    };
    until("the sandbox", || stage.daemon.kinds().len() == 1).await;
    stopping.cancel();
    started.await.unwrap().unwrap();
    assert_eq!(queue_file(&stage)[0]["title"], "Later");
    assert_eq!(lock(&line.book).tasks[0].state, LinesTaskState::Queued);
    ready.add_permits(1);
    until("the removal", || stage.daemon.kinds().len() == 2).await;
    assert_eq!(
        stage.daemon.kinds(),
        ["sandboxes.create", "sandboxes.remove"]
    );
    stage.end().await;
}

#[tokio::test]
async fn stopping_a_queued_task_removes_that_one() {
    let stage = Stage::new(Vec::new()).await;
    let (line, _) = queued(&stage).await;
    let id = lock(&line.book).tasks[0].session_id.clone();
    // The line dropped the thread before.
    lock(&line.book).threads.clear();
    let stop = json!({ "operation": "stop", "project": stage.project, "sessionId": id });
    let done = line
        .tasks
        .perform(request(stop), &line.signal, false)
        .await
        .unwrap();
    assert_eq!(done, "Removed the queued task.");
    assert!(lock(&line.book).tasks.is_empty());
    assert_eq!(queue_file(&stage), json!([]));
    stage.end().await;
}

#[tokio::test]
async fn a_task_that_a_restart_cut_off_wakes_its_line() {
    let stage = Stage::new(vec![say("hello", &[]), say("lost", &[])]).await;
    let line = stage.line();
    let args = json!({ "project": stage.project, "title": "Build", "brief": "Build it", "sandbox": false });
    let args: Delegate = serde_json::from_value(args).unwrap();
    line.tasks.delegate(args, &line.signal, None).await.unwrap();
    stage.daemon.answers(|command| async move {
        match command["type"].as_str() {
            Some("status") => json!({ "ok": true, "state": { "running": false } }),
            Some("sessions.get") => json!({ "ok": true, "events": [
                { "type": "session.started" },
                { "type": "message.finished", "text": "HALF DONE" },
            ] }),
            _ => json!({ "ok": true }),
        }
    });
    stage.home.start();
    until("the greeting", || stage.result("hello").is_some()).await;
    until("the first look", || {
        stage.daemon.kinds().iter().any(|kind| kind == "status")
    })
    .await;
    stage.pass(Duration::from_secs(31)).await;
    until("the wake", || stage.result("lost").is_some()).await;
    assert_eq!(lock(&line.book).tasks[0].state, LinesTaskState::Interrupted);
    assert!(stage.seen().contains("HALF DONE"));
    stage.end().await;
}

#[tokio::test]
async fn a_queued_task_that_cannot_start_wakes_its_line() {
    let stage = Stage::new(vec![say("told", &[])]).await;
    queued(&stage).await;
    stage
        .daemon
        .answers(|_| async { json!({ "ok": false, "error": "No disk space." }) });
    let online = json!({ "kind": "link", "online": true });
    stage.home.relay(online).await.unwrap();
    until("the wake", || stage.result("told").is_some()).await;
    assert!(stage.seen().contains("Could not start: Error:"));
    stage.end().await;
}
