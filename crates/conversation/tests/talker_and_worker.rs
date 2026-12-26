//! The two halves of a chat work at once and hear of each other.

use fl_events::command::RunCommand;
use fl_events::event::RunRole;
use fl_events::{Command, EventKind, RunStopReason};
use fl_session::is_persistent_event;
use serde_json::json;

use crate::support::*;

#[tokio::test]
async fn the_worker_works_on_while_the_talker_answers() {
    let release = Gate::new();
    let talker = script(vec![
        start("Inspect and verify the project."),
        text("It has begun."),
        call(
            "steer",
            "worker",
            json!({ "operation": "steer", "message": "Also verify the cancellation path." }),
        ),
        text("I passed it on."),
        summary("All done."),
    ]);
    let worker = work(vec![
        call("reused", "check", json!({})),
        summary("Verified."),
    ]);
    let project = Project::new(
        &talker,
        &worker,
        vec![gated_tool("check", &release, RunRole::Worker)],
    );
    let chat = project.open().await;

    chat.run("Check the project. Do not change the API.").await;
    until("the Worker calls", || {
        !chat.worker("tool.started").is_empty()
    })
    .await;
    assert!(chat.session.is_busy());
    assert!(!chat.session.peek().running, "the Talker is free to answer");
    assert_eq!(chat.texts().last().unwrap(), "It has begun.");
    assert!(!chat.is_complete());
    let Some(EventKind::ToolStarted { call }) = chat.worker("tool.started").pop() else {
        panic!("no call");
    };
    assert!(call.id.starts_with("w_"), "{}", call.id);

    chat.session
        .update(Box::new(|options| options.max_output_tokens = 1999));
    chat.run("And check the cancellation, please.").await;
    assert_eq!(chat.texts().last().unwrap(), "I passed it on.");
    assert_eq!(worker.requests().len(), 1);

    release.cancel();
    until("the final answer", || chat.is_complete()).await;
    assert_eq!(chat.phase(), "accepted");
    let steered = &worker.requests()[1];
    assert!(heard(steered).contains("Also verify the cancellation path."));
    assert!(heard(&worker.requests()[0]).starts_with("Inspect and verify the project."));
    assert!(heard(&talker.requests()[4]).contains("Verified."));

    chat.session.flush().await.unwrap();
    let written = lock(&chat.logs.0).clone();
    let shown: Vec<_> = chat
        .events()
        .into_iter()
        .filter(is_persistent_event)
        .collect();
    assert_eq!(written, shown, "the journal keeps the order of the chat");
}

#[tokio::test]
async fn each_half_gets_its_own_model_tools_and_prompt() {
    use fl_events::event::RunRole::{Talker, Worker};
    let talker = script(vec![start("Look around."), text("Yes."), text("Ready.")]);
    let worker = work(vec![summary("Seen.")]);
    let tools = vec![
        tool_of("read", &[Worker]),
        tool_of("grep", &[Worker]),
        tool_of("web_fetch", &[Worker]),
        tool_of("edit", &[Worker]),
        tool_of("bash", &[Worker]),
        tool_of("chats", &[Worker]),
        tool_of("memory", &[Worker]),
        tool_of("canvas", &[Talker]),
        tool_of("both", &[Talker, Worker]),
        tool_of("done", &[Worker]),
    ];
    let chat = Project::new(&talker, &worker, tools).open().await;
    chat.run("Look around").await;
    until("the Worker answers", || !worker.requests().is_empty()).await;

    let (ours, theirs) = (&talker.requests()[0], &worker.requests()[0]);
    // Without a memory nobody gets its tool.
    assert_eq!(
        offered(ours),
        [
            "read",
            "grep",
            "web_fetch",
            "chats",
            "canvas",
            "both",
            "worker"
        ]
    );
    assert_eq!(
        offered(theirs),
        [
            "read",
            "grep",
            "web_fetch",
            "edit",
            "bash",
            "both",
            "criterion",
            "ask_talker"
        ]
    );
    for request in [ours, theirs] {
        assert!(request.system.contains("SHARED_SECTION"));
    }
    assert_ne!(ours.system, theirs.system);
}

#[tokio::test]
async fn a_stop_reaches_the_worker_after_the_talker_answered() {
    let never = Gate::new();
    let talker = script(vec![start("Wait."), text("It has begun.")]);
    let worker = work(vec![call("a", "check", json!({}))]);
    let project = Project::new(
        &talker,
        &worker,
        vec![gated_tool("check", &never, RunRole::Worker)],
    );
    let chat = project.open().await;
    chat.run("Begin").await;
    until("the Worker calls", || {
        !chat.worker("tool.started").is_empty()
    })
    .await;

    chat.stop(false).await;
    until("the Worker ends", || {
        !chat.worker("session.finished").is_empty()
    })
    .await;
    let Some(EventKind::SessionFinished { result }) = chat.worker("session.finished").pop() else {
        panic!("no end");
    };
    assert_eq!(result.stop_reason, RunStopReason::Stopped);
    until("the chat rests", || !chat.session.is_busy()).await;
    assert_eq!(chat.phase(), "stopped");
    assert_eq!(worker.requests().len(), 1);
    assert_eq!(
        talker.requests().len(),
        2,
        "nobody wakes the Talker after a stop"
    );
}

#[tokio::test]
async fn a_call_nobody_knows_is_not_cancelled() {
    let chat = Project::new(&script(vec![]), &script(vec![]), Vec::new())
        .open()
        .await;
    let cancel = Command::ToolCancel {
        call_id: "w_unknown".into(),
    };
    assert_eq!(
        chat.send(cancel).await.unwrap(),
        json!({ "cancelled": false })
    );
}

#[tokio::test]
async fn one_call_of_the_worker_is_cancelled_from_its_card() {
    let never = Gate::new();
    let talker = script(vec![
        start("Wait."),
        text("It runs."),
        summary("Cancelled."),
    ]);
    let worker = work(vec![call("a", "check", json!({})), summary("Without it.")]);
    let tools = vec![gated_tool("check", &never, RunRole::Worker)];
    let chat = Project::new(&talker, &worker, tools).open().await;
    chat.run("Begin").await;
    until("the call", || !chat.worker("tool.started").is_empty()).await;
    let Some(EventKind::ToolStarted { call }) = chat.worker("tool.started").pop() else {
        panic!("no call");
    };
    let cancel = Command::ToolCancel { call_id: call.id };
    assert_eq!(
        chat.send(cancel).await.unwrap(),
        json!({ "cancelled": true })
    );
    until("the final answer", || chat.is_complete()).await;
    let results = chat.results(chat.worker("tool.finished"), "check");
    assert_eq!(results[0].data, Some(json!({ "cancelled": true })));
    assert_eq!(worker.requests().len(), 2, "the run goes on");
}

#[tokio::test]
async fn a_reopened_chat_gives_the_worker_his_own_history() {
    let talker = script(vec![start("Verify it."), text("Yes."), summary("Checked.")]);
    let worker = work(vec![
        call("reused", "check", json!({})),
        summary("Verified."),
    ]);
    let open = Gate::new();
    open.cancel();
    let project = Project::new(
        &talker,
        &worker,
        vec![gated_tool("check", &open, RunRole::Worker)],
    );
    let chat = project.open().await;
    chat.run("Keep my exact words.").await;
    until("the final answer", || chat.is_complete()).await;
    until("the chat rests", || !chat.session.is_busy()).await;
    let Some(EventKind::ToolStarted { call: known }) = chat.worker("tool.started").pop() else {
        panic!("no call");
    };

    let talker = script(vec![
        start("Look at the last check."),
        text("Yes."),
        summary("Same."),
    ]);
    let worker = work(vec![summary("It was fine.")]);
    let chat = chat.reopen(&talker, &worker).await;
    chat.run("Go on").await;
    until("the Worker answers", || !worker.requests().is_empty()).await;
    let request = &worker.requests()[0];
    let is_known = |message: &fl_events::Message| match message {
        fl_events::Message::Tool(message) => message.tool_call_id == known.id,
        _ => false,
    };
    assert!(request.messages.iter().any(is_known));
    assert!(!heard(request).contains("Keep my exact words."));
    let ours = heard(&talker.requests()[0]);
    assert!(ours.contains("Keep my exact words."));
}

#[tokio::test]
async fn an_error_of_the_worker_leaves_the_task_open_and_the_chat_usable() {
    let talker = script(vec![
        start("Fail."),
        text("It has begun."),
        text("I see it failed."),
    ]);
    let chat = Project::new(&talker, &script(Vec::new()), Vec::new());
    let chat = chat.open().await;
    chat.run("Do it").await;
    until("the error", || chat.phase() == "error").await;
    until("the chat rests", || !chat.session.is_busy()).await;
    assert!(!chat.is_complete());
    assert_eq!(
        chat.worker("error").len(),
        1,
        "the user sees the error once"
    );
    assert_eq!(
        chat.run("What happened?").await.stop_reason,
        RunStopReason::End
    );
    assert_eq!(chat.texts().last().unwrap(), "I see it failed.");
}

#[tokio::test]
async fn work_that_was_cut_off_is_told_without_asking_the_idle_talker() {
    let talker = script(vec![start("Go."), text("It has begun."), text("I know.")]);
    let turn = || call("again", "look", json!({}));
    let worker = work(vec![turn(), turn(), turn()]);
    let project = Project::new(&talker, &worker, vec![tool_of("look", &[RunRole::Worker])]);
    lock(&project.options).run_loop.max_turns = 2;
    let chat = project.open().await;
    chat.run("Do it").await;
    until("the end of the work", || chat.texts().len() == 3).await;
    assert!(chat.texts()[2].contains("The turns are used up."));
    assert_eq!(talker.requests().len(), 2, "no request for it");
    chat.run("Why?").await;
    let last = heard(&talker.requests()[2]);
    assert!(last.contains("Worker status: max_turns"), "{last}");
    assert!(last.ends_with("Why?"));
}

#[tokio::test]
async fn the_report_of_a_page_is_kept_the_way_its_tool_reads_it() {
    // Models leave out `op` and send nulls.
    let finished = json!({
        "type": "worker.event", "sessionId": "chat",
        "event": {
            "type": "tool.finished", "sessionId": "chat_worker",
            "call": { "id": "page", "name": "context", "args": {
                "summary": "Half of it is read.", "evidence": ["read (a)"], "next": "Read on.",
                "result": "The first half is fine.", "focus": null,
            } },
            "result": { "ok": true, "output": "Kept." },
        },
    });
    let project = Project::new(&script(vec![]), &script(vec![]), Vec::new());
    lock(&project.logs.0).push(serde_json::from_value(finished).unwrap());
    let chat = project.open().await;
    let recovery = &chat.status().await["worker"]["recovery"];
    assert_eq!(recovery["partialResult"], "The first half is fine.");
}

#[tokio::test]
async fn work_that_was_cut_off_never_parts_a_call_of_the_talker_from_its_result() {
    let open = Gate::new();
    let talker = script(vec![
        start("Go."),
        call("own", "wait", json!({})),
        text("I heard of it."),
    ]);
    let turn = || call("again", "look", json!({}));
    let worker = work(vec![turn(), turn(), turn(), turn()]);
    let tools = vec![
        tool_of("look", &[RunRole::Worker]),
        gated_tool("wait", &open, RunRole::Talker),
    ];
    let project = Project::new(&talker, &worker, tools);
    lock(&project.options).run_loop.max_turns = 3;
    let chat = project.open().await;
    let run = chat.start(RunCommand {
        prompt: "Do it".into(),
        ..RunCommand::default()
    });
    until("the end of the work", || chat.phase() == "unconfirmed").await;
    open.cancel();
    run.await.unwrap();
    let messages = talker.requests()[2].messages.clone();
    let kinds = json!(messages.iter().collect::<Vec<_>>());
    let kinds: Vec<_> = kinds
        .as_array()
        .unwrap()
        .iter()
        .map(|one| &one["role"])
        .collect();
    assert_eq!(
        kinds,
        ["user", "assistant", "tool", "assistant", "tool", "user"]
    );
    assert!(said(messages.last().unwrap()).contains("Worker status: max_turns"));
}

#[tokio::test]
async fn a_message_for_a_busy_talker_waits_for_his_next_turn() {
    let open = Gate::new();
    let held = held_script(&open, vec![text("One."), text("Two.")]);
    let chat = Project::new(&held, &script(vec![]), Vec::new())
        .open()
        .await;
    let first = chat.start(RunCommand {
        prompt: "First".into(),
        ..RunCommand::default()
    });
    until("the first request", || !held.requests().is_empty()).await;
    let second = chat.start(RunCommand {
        prompt: "Second".into(),
        ..RunCommand::default()
    });
    second.await.unwrap();
    open.cancel();
    first.await.unwrap();
    assert!(heard(&held.requests()[1]).ends_with("Second"));
    assert_eq!(chat.named("session.started").len(), 1);
}
