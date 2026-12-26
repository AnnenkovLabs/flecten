//! The bar of a task.

use fl_events::command::RunCommand;
use fl_events::{Command, Event, EventKind, ToolResult};
use fl_ports::testing::FakeTool;
use fl_proto::task_progress::TaskProgress;
use serde_json::{Value, json};

use std::sync::Arc;

use crate::support::*;

fn stopped(task: &str, check: &str) -> Event {
    let now = fl_base::time::now_ms();
    serde_json::from_value(json!({
        "type": "task.progress", "sessionId": "chat",
        "progress": {
            "taskId": task, "revision": 3, "phase": "working", "status": "stopped",
            "basis": "activity", "check": check, "reviewed": false, "value": 0.3,
            "confirmed": 0.3, "rounds": 0, "activeMs": 35_000, "at": now - 5_000,
            "startedAt": now - 40_000,
        },
    }))
    .expect("a progress")
}

fn last(chat: &Chat) -> Value {
    json!(chat.progress().last().expect("a progress"))
}

#[tokio::test]
async fn an_estimate_is_asked_beside_the_chat_and_never_enters_it() {
    let read = |path: &str| {
        let mut turn = call(path, "read", json!({ "path": path }));
        turn.insert(0, cached(4000.0, 3900.0, 15.0));
        turn
    };
    let mut estimate = text(r#"{"percent":62,"confidence":"medium"}"#);
    estimate.insert(0, cached(4000.0, 3900.0, 15.0));
    let mut answer = summary("Research delivered.");
    answer.insert(0, cached(4000.0, 3900.0, 15.0));
    // The answer comes after the estimate, which runs beside the calls.
    let turns = vec![read("a"), read("b"), read("c"), answer];
    let turns = std::sync::Mutex::new(turns.into_iter());
    let model = Model::new(move |_, request, _| {
        let is_estimate = heard(&request).contains("Private progress estimate");
        let turn = if is_estimate {
            Some(estimate.clone())
        } else {
            lock(&turns).next()
        };
        Box::pin(async move {
            if !is_estimate {
                tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            }
            Ok(turn.expect("a turn"))
        })
    });
    let project = Project::single(&model, vec![tool_of("read", &[])]);
    lock(&project.logs.0).push(stopped("resumed", "absent"));
    let chat = project.open().await;
    let run = chat.start(RunCommand {
        prompt: "Compare the sources".into(),
        resumed: true,
        ..RunCommand::default()
    });
    run.await.unwrap();
    until("the end", || last(&chat)["status"] == "unverified").await;
    chat.session.flush().await.unwrap();

    let requests = model.requests();
    let is_estimate = |request: &&fl_events::provider::ModelRequest| {
        heard(request).contains("Private progress estimate")
    };
    let asked: Vec<_> = requests.iter().filter(is_estimate).collect();
    assert_eq!(asked.len(), 1);
    let bars = chat.progress();
    let percent = |bar: &TaskProgress| json!(bar)["estimate"]["percent"] == 62;
    assert!(bars.iter().any(percent));
    assert_eq!(last(&chat)["taskId"], "resumed");
    assert_eq!(last(&chat)["value"], 0.95);
    let Some(EventKind::TaskBudget { budget }) = chat.named("task.budget").pop() else {
        panic!("no budget");
    };
    assert_eq!(json!(budget)["spent"]["tokens"], 5 * 4015);
    let written = lock(&chat.logs.0).clone();
    let bars_on_disk = written
        .iter()
        .filter(|event| event.kind.name() == "task.progress");
    assert_eq!(bars_on_disk.count(), bars.len() + 1);
    assert!(!heard(requests.last().unwrap()).contains("Private progress estimate"));
    let history = json!(chat.session.history()).to_string();
    assert!(!history.contains("Private progress estimate"));
    assert!(
        !json!(written)
            .to_string()
            .contains("Private progress estimate")
    );
}

#[tokio::test]
async fn a_task_goes_on_with_its_bar_after_a_restart() {
    let project = Project::single(&script(vec![summary("Out.")]), Vec::new());
    lock(&project.logs.0).push(stopped("old", "required"));
    let chat = project.open().await;
    let run = chat.start(RunCommand {
        prompt: "Continue".into(),
        continuation: true,
        ..RunCommand::default()
    });
    run.await.unwrap();
    let first = json!(chat.progress()[0]);
    assert_eq!(first["taskId"], "old");
    assert_eq!(first["check"], "required");
    assert_eq!(first["value"], 0.3);
    assert_eq!(first["revision"], 4);
    assert_eq!(last(&chat)["status"], "unverified");
}

#[tokio::test]
async fn a_single_agent_is_done_when_twin_says_so_and_a_check_passed() {
    let release = Gate::new();
    let open = release.clone();
    let twin = Watcher::new(0, move |_, _, _| {
        let open = open.clone();
        Box::pin(async move {
            open.cancelled().await;
            Ok(decision(json!({ "voice": "Good" })))
        })
    });
    let shell = |id: &str, verification: bool| {
        call(
            id,
            "bash",
            json!({ "command": "echo", "verification": verification }),
        )
    };
    let model = script(vec![
        call(
            "write",
            "write",
            json!({ "path": "out.txt", "content": "result" }),
        ),
        shell("inspect", false),
        shell("check", true),
        summary("Delivered."),
    ]);
    let mut bash = FakeTool::new("bash", "");
    bash.spec.mutating = true;
    bash.answer = Arc::new(|_, _| {
        Box::pin(async {
            Ok(ToolResult {
                data: Some(json!({ "exitCode": 0 })),
                ..ToolResult::ok("ok".to_owned())
            })
        })
    });
    let mut write = FakeTool::new("write", "written");
    write.spec.mutating = true;
    let project = Project::single(&model, vec![Arc::new(bash), Arc::new(write)]);
    let chat = project.with_twin(&twin).open().await;
    chat.run("Create the output").await;
    until("the look", || twin.looks().len() == 1).await;
    assert_eq!(last(&chat)["phase"], "reviewing");
    assert_eq!(last(&chat)["status"], "running");
    assert_eq!(last(&chat)["check"], "passed");
    assert!(chat.progress().iter().all(|bar| bar.value <= 0.95));
    release.cancel();
    until("the end", || last(&chat)["status"] == "complete").await;
    assert_eq!(last(&chat)["reviewed"], true);
    assert_eq!(last(&chat)["value"], 1.0);
}

#[tokio::test]
async fn a_new_question_starts_a_new_bar() {
    let model = script(vec![summary("One."), summary("Two.")]);
    let chat = Project::single(&model, Vec::new()).open().await;
    for prompt in ["First", "Second"] {
        chat.run(prompt).await;
    }
    let mut tasks: Vec<_> = chat.progress().into_iter().map(|bar| bar.task_id).collect();
    tasks.dedup();
    assert_eq!(tasks.len(), 2);
    let status = chat.send(Command::Status).await.unwrap();
    assert_eq!(status["twin"], json!({ "running": false }));
}
