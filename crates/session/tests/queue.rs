//! Messages that wait for the end of a run, and those that go into it.

use std::sync::Arc;

use fl_base::Error;
use fl_events::command::RunCommand;
use fl_events::command::StopMode;
use fl_events::event::RunRole;
use fl_events::provider::ModelRequest;
use fl_events::queue::QueueItemMode;
use fl_events::{Command, EventKind, RunStopReason, ToolResult};
use fl_ports::testing::FakeTool;
use serde_json::json;

use crate::support::{Chat, Gate, Model, call, ended, text, until};

/// A tool that opens `started` and works until `release`.
fn slow(started: &Gate, release: &Gate) -> Arc<FakeTool> {
    let (started, release) = (started.clone(), release.clone());
    Arc::new(FakeTool {
        answer: Arc::new(move |_, _| {
            let (started, release) = (started.clone(), release.clone());
            Box::pin(async move {
                started.cancel();
                release.cancelled().await;
                Ok(ToolResult::ok("step complete".into()))
            })
        }),
        ..FakeTool::new("work", "")
    })
}

fn works_once() -> Arc<Model> {
    Model::new(|n, _, _| {
        Box::pin(async move {
            Ok(if n == 1 {
                call("c1", "work", json!({}))
            } else {
                text(&format!("reply {n}"))
            })
        })
    })
}

fn send(id: &str) -> Command {
    Command::QueueSend { id: id.into() }
}

#[tokio::test]
async fn a_sent_message_goes_into_the_run_and_the_rest_after_it() {
    let (started, release) = (Gate::new(), Gate::new());
    let model = works_once();
    let chat = Chat::with(&model, vec![slow(&started, &release)], |_, _| {});
    let running = chat.start("initial");
    started.cancelled().await;
    chat.add("q1", "stay queued", None).await.unwrap();
    let added = chat.add("q2", "send right now", None).await.unwrap();
    assert_eq!(added["queue"].as_array().unwrap().len(), 2);
    let again = chat.add("q2", "another text", None).await.unwrap();
    assert_eq!(again["item"]["text"], "send right now");
    let sent = chat.send(send("q2")).await.unwrap();
    assert_eq!(sent["item"]["mode"], "steer");
    assert_eq!(model.requests().len(), 1, "the tool goes on undisturbed");
    release.cancel();
    ended(running.await);
    chat.heard("session.finished", 2).await;
    assert_eq!(
        model.last_messages(),
        ["initial", "send right now", "stay queued"]
    );
    assert_eq!(chat.prompts(), ["initial", "stay queued"]);
    assert_eq!(chat.count("steer.applied"), 1);
    until(|| chat.queued().is_empty()).await;
}

#[tokio::test]
async fn a_slash_command_sent_into_a_run_is_expanded() {
    let (started, release) = (Gate::new(), Gate::new());
    let model = works_once();
    let chat = Chat::with(&model, vec![slow(&started, &release)], |options, _| {
        options.expand_prompt = Some(Arc::new(|prompt| {
            Box::pin(async move { Ok(prompt.replace("/ship", "the ship template")) })
        }));
    });
    let running = chat.start("initial");
    started.cancelled().await;
    chat.add("q1", "/ship", Some(QueueItemMode::Steer))
        .await
        .unwrap();
    release.cancel();
    ended(running.await);
    assert_eq!(model.last_messages(), ["initial", "the ship template"]);
}

#[tokio::test]
async fn a_stopped_chat_keeps_its_queue_until_the_user_sends_something() {
    let (started, release) = (Gate::new(), Gate::new());
    let model = Model::held(&started, &release);
    let chat = Chat::new(&model);
    let running = chat.start("first");
    started.cancelled().await;
    chat.add("q1", "first queued", None).await.unwrap();
    chat.add("q2", "chosen queued", None).await.unwrap();
    chat.stop(StopMode::Graceful).await;
    release.cancel();
    assert_eq!(ended(running.await).stop_reason, RunStopReason::Stopped);
    assert_eq!(chat.queued(), ["first queued", "chosen queued"]);
    chat.send(send("q2")).await.unwrap();
    chat.heard("session.finished", 3).await;
    assert_eq!(
        model.last_messages(),
        ["first", "chosen queued", "first queued"]
    );
    assert!(chat.queued().is_empty());
}

#[tokio::test]
async fn a_stop_returns_a_message_that_was_not_delivered() {
    let started = Gate::new();
    let chat = Chat::new(&Model::held(&started, &Gate::new()));
    let running = chat.start("start");
    started.cancelled().await;
    chat.add("q1", "wait for me", None).await.unwrap();
    chat.send(send("q1")).await.unwrap();
    let dispatched = |chat: &Chat| {
        let state = chat.session.peek().state.unwrap();
        state.queue[0].dispatched_at.is_some()
    };
    assert!(dispatched(&chat));
    chat.stop(StopMode::Force).await;
    ended(running.await);
    assert_eq!(chat.queued(), ["wait for me"]);
    assert!(!dispatched(&chat));
}

#[tokio::test]
async fn a_message_on_its_way_cannot_be_taken_back() {
    let (preparing, release) = (Gate::new(), Gate::new());
    let model = Model::plain();
    let chat = Chat::with(&model, Vec::new(), |options, _| {
        let (preparing, release) = (preparing.clone(), release.clone());
        options.expand_prompt = Some(Arc::new(move |prompt| {
            let (preparing, release) = (preparing.clone(), release.clone());
            Box::pin(async move {
                if prompt == "queued" {
                    preparing.cancel();
                    release.cancelled().await;
                }
                Ok(prompt)
            })
        }));
    });
    chat.add("q1", "queued", None).await.unwrap();
    chat.add("q2", "pending", None).await.unwrap();
    let remove = |id: &str| Command::QueueRemove { id: id.into() };
    let removed = chat.send(remove("q2")).await.unwrap();
    assert_eq!(removed["item"]["state"], "cancelled");
    chat.run("first").await;
    preparing.cancelled().await;
    let error = chat.send(remove("q1")).await.unwrap_err();
    assert!(error.message.contains("state sending"), "{}", error.message);
    release.cancel();
    chat.heard("session.finished", 2).await;
    assert_eq!(model.last_messages(), ["first", "queued"]);
}

#[tokio::test]
async fn a_queued_message_that_cannot_run_is_told_and_leaves_the_queue() {
    let chat = Chat::with(&Model::plain(), Vec::new(), |options, _| {
        options.expand_prompt = Some(Arc::new(|prompt| {
            Box::pin(async move {
                if prompt == "bad" {
                    Err(Error::internal("cannot read it"))
                } else {
                    Ok(prompt)
                }
            })
        }));
    });
    chat.add("q1", "bad", None).await.unwrap();
    chat.run("first").await;
    chat.heard("error", 1).await;
    until(|| chat.queued().is_empty()).await;
    assert!(!chat.session.is_running());
}

#[tokio::test]
async fn an_edited_message_goes_out_as_edited() {
    let model = Model::plain();
    let chat = Chat::new(&model);
    chat.add("q1", "draft", None).await.unwrap();
    let edit = Command::QueueEdit {
        id: "q1".into(),
        text: "final".into(),
    };
    assert_eq!(chat.send(edit).await.unwrap()["item"]["text"], "final");
    assert!(
        model.requests().is_empty(),
        "a message in an idle chat waits for a run"
    );
    chat.run("first").await;
    chat.heard("session.finished", 2).await;
    assert_eq!(model.last_messages(), ["first", "final"]);
}

#[tokio::test]
async fn a_message_being_rewritten_waits_for_the_new_words() {
    let (started, release) = (Gate::new(), Gate::new());
    let model = Model::held(&started, &release);
    let chat = Chat::new(&model);
    let running = chat.start("first");
    started.cancelled().await;
    chat.add("q1", "draft", None).await.unwrap();
    let hold = Command::QueueHold {
        id: "q1".into(),
        held: true,
    };
    chat.send(hold).await.unwrap();
    release.cancel();
    ended(running.await);
    assert_eq!(chat.queued(), ["draft"]);
    assert_eq!(model.requests().len(), 1);
    let edit = Command::QueueEdit {
        id: "q1".into(),
        text: "final".into(),
    };
    chat.send(edit).await.unwrap();
    chat.heard("session.finished", 2).await;
    assert_eq!(model.last_messages(), ["first", "final"]);
}

#[tokio::test]
async fn a_talker_answers_a_message_as_soon_as_it_can() {
    let model = Model::plain();
    let chat = Chat::with(&model, Vec::new(), |options, _| {
        options.role = Some(RunRole::Talker);
        options.session_id = Some("s-talk".into());
    });
    chat.add("q1", "hello", Some(QueueItemMode::Queue))
        .await
        .unwrap();
    chat.heard("session.finished", 1).await;
    assert_eq!(model.last_messages(), ["hello"]);
}

#[tokio::test]
async fn the_answer_to_a_command_comes_after_its_events() {
    let chat = Chat::new(&Model::plain());
    chat.run("one").await;
    let plan = Command::PlanSet {
        active: true,
        approved: None,
    };
    assert_eq!(chat.send(plan).await.unwrap(), json!({ "active": true }));
    assert_eq!(chat.count("plan.changed"), 1);
    let planning = chat
        .events()
        .into_iter()
        .rev()
        .find_map(|event| match event.kind {
            EventKind::SessionState { state } => state.planning,
            _ => None,
        });
    assert_eq!(planning, Some(true));
}

#[tokio::test]
async fn a_plan_needs_a_chat_that_began() {
    let chat = Chat::new(&Model::plain());
    let plan = Command::PlanSet {
        active: true,
        approved: None,
    };
    let error = chat.send(plan).await.unwrap_err();
    assert_eq!(error.message, "This chat has not started yet.");
}

/// The click in a summary is answered without tools, takes nothing in and leaves the chat as it was.
#[tokio::test]
async fn a_click_in_a_summary_gets_no_tools_and_a_message_waits_for_its_end() {
    let (started, release) = (Gate::new(), Gate::new());
    let model = Model::held(&started, &release);
    let look = Arc::new(FakeTool::new("look", ""));
    let chat = Chat::with(&model, vec![look], |options, _| {
        options.role = Some(RunRole::Talker);
        options.session_id = Some("s-wake".into());
    });
    let wake = Command::Run(Box::new(RunCommand {
        prompt: "Background summary interaction".into(),
        session_id: Some("s-wake".into()),
        internal: true,
        summary_wake: true,
        ..RunCommand::default()
    }));
    let running = chat.session.send(wake);
    started.cancelled().await;
    chat.add("q1", "  A question.\n", Some(QueueItemMode::Steer))
        .await
        .unwrap();
    assert_eq!(model.requests().len(), 1);
    release.cancel();
    ended(running.await);
    chat.heard("session.finished", 2).await;
    assert_eq!((chat.count("steer.applied"), chat.prompts().len()), (0, 2));
    assert_eq!(chat.prompts()[1], "  A question.\n");
    let offered =
        |request: &ModelRequest| request.tools.iter().map(|tool| tool.name.clone()).collect();
    let offered: Vec<Vec<String>> = model.requests().iter().map(offered).collect();
    assert_eq!(offered, [vec![], vec!["look".to_owned()]]);
    until(|| chat.queued().is_empty()).await;
}
