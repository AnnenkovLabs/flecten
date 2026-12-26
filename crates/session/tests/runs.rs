//! Runs of a chat: their order, their history and what a client may send twice.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::Error;
use fl_events::command::RunCommand;
use fl_events::{Command, EventKind, Message, RunStopReason};
use fl_ports::testing::FakeTool;
use fl_ports::{CommandReply, ToolSource};
use fl_proto::mcp::McpProblemKind;
use fl_proto::session_state::SessionPhase;
use serde_json::json;

use crate::support::{Chat, Gate, Model, call, ended, lock, said, text};

fn client(id: &str, prompt: &str) -> Command {
    Command::Run(Box::new(RunCommand {
        client_id: Some(id.into()),
        prompt: prompt.into(),
        ..RunCommand::default()
    }))
}

#[tokio::test]
async fn a_chat_goes_on_with_its_history() {
    let model = Model::plain();
    let chat = Chat::new(&model);
    assert_eq!(chat.session.session_id(), None);
    let first = chat.run("one").await;
    assert_eq!(first.stop_reason, RunStopReason::End);
    assert_eq!(first.summary, "reply 1");
    assert!(!first.pass);
    let second = chat.run("two").await;
    assert_eq!(second.session_id, first.session_id);
    assert_eq!(chat.session.session_id(), Some(first.session_id));
    let last = &model.requests()[1];
    let said: Vec<_> = last.messages.iter().map(said).collect();
    assert_eq!(said, ["one", "reply 1", "two"]);
    let one = [
        "session.started",
        "turn.started",
        "message.finished",
        "session.finished",
    ];
    assert_eq!(chat.trail(), [one, one].concat());
}

#[tokio::test]
async fn a_reopened_chat_reads_its_history_once() {
    let model = Model::plain();
    let reads = Arc::new(Mutex::new(Vec::new()));
    let chat = Chat::with(&model, Vec::new(), |options, _| {
        let reads = reads.clone();
        options.session_id = Some("s-old".into());
        options.load_history = Some(Arc::new(move |id| {
            lock(&reads).push(id);
            Box::pin(async { Ok(vec![Message::user("before".into())]) })
        }));
    });
    assert_eq!(chat.run("now").await.session_id, "s-old");
    chat.run("again").await;
    assert_eq!(*lock(&reads), ["s-old"]);
    let first: Vec<_> = model.requests()[0].messages.iter().map(said).collect();
    assert_eq!(first, ["before", "now"]);
}

/// A provider would refuse the picture with a riddle, on every request from now on.
#[tokio::test]
async fn a_picture_of_the_past_stops_a_model_that_cannot_see() {
    let model = Model::plain();
    let chat = Chat::with(&model, Vec::new(), |options, _| {
        options.session_id = Some("s-seen".into());
        options.modalities = Some(Arc::new(vec!["text".into()]));
        options.load_history = Some(Arc::new(|_| {
            let image = json!({"mediaType": "image/png", "data": "AA==", "name": "a.png"});
            let message = json!({"role": "user", "content": "look", "images": [image]});
            Box::pin(async move { Ok(vec![serde_json::from_value(message).unwrap()]) })
        }));
    });
    let error = chat.start("go on").await.unwrap_err();
    let refusal = "The current model does not accept the saved image attachment a.png.";
    assert!(error.message.contains(refusal), "{error}");
    assert!(model.requests().is_empty());
}

#[tokio::test]
async fn only_one_run_at_a_time_and_none_without_words() {
    let (started, release) = (Gate::new(), Gate::new());
    let chat = Chat::new(&Model::held(&started, &release));
    let empty = chat.start("  ").await.unwrap_err();
    assert_eq!(empty.message, "prompt is required");
    let running = chat.start("one");
    // The chat is busy before its task took the command.
    assert!(chat.session.is_running() && chat.session.peek().running);
    let second = chat.start("two").await.unwrap_err();
    assert_eq!(second.message, "a run is already active");
    started.cancelled().await;
    release.cancel();
    ended(running.await);
    assert!(!chat.session.is_running());
    let bad = Command::Run(Box::new(RunCommand {
        prompt: "x".into(),
        session_id: Some("../x".into()),
        ..RunCommand::default()
    }));
    assert_eq!(
        chat.session.send(bad).await.unwrap_err().message,
        "sessionId is invalid"
    );
}

#[tokio::test]
async fn the_same_send_twice_is_one_run_but_a_refused_one_may_be_repeated() {
    let model = Model::plain();
    let broken = Arc::new(Mutex::new(true));
    let chat = Chat::with(&model, Vec::new(), |options, _| {
        let broken = broken.clone();
        options.expand_prompt = Some(Arc::new(move |prompt| {
            let failing = std::mem::take(&mut *lock(&broken));
            Box::pin(async move {
                if failing {
                    Err(Error::internal("cannot read it"))
                } else {
                    Ok(prompt)
                }
            })
        }));
    });
    let refused = chat.session.send(client("a", "hello")).await.unwrap_err();
    assert_eq!(refused.message, "cannot read it");
    assert_eq!(
        chat.session.peek().state.unwrap().phase,
        SessionPhase::Failed
    );
    ended(chat.session.send(client("a", "hello")).await);
    let twice = chat.session.send(client("a", "hello")).await.unwrap();
    assert_eq!(twice, CommandReply::Duplicate);
    assert_eq!(model.requests().len(), 1);
}

#[tokio::test]
async fn a_failed_request_is_an_error_event_and_the_chat_goes_on() {
    let model = Model::new(|n, _, _| {
        Box::pin(async move {
            if n == 1 {
                Err(Error::internal("no answer"))
            } else {
                Ok(text("fine"))
            }
        })
    });
    let chat = Chat::new(&model);
    let failed = chat.run("one").await;
    assert_eq!(failed.stop_reason, RunStopReason::Error);
    assert_eq!(failed.summary, "no answer");
    let trail = chat.trail();
    assert_eq!(trail[trail.len() - 2..], ["error", "session.finished"]);
    assert_eq!(chat.run("two").await.summary, "fine");
}

#[tokio::test]
async fn a_loop_that_panics_fails_its_run_and_not_the_chat() {
    let model = Model::new(|n, _, _| {
        Box::pin(async move {
            assert!(n > 1, "a defect");
            Ok(text("fine"))
        })
    });
    let chat = Chat::new(&model);
    assert_eq!(chat.run("one").await.stop_reason, RunStopReason::Error);
    assert_eq!(chat.run("two").await.summary, "fine");
}

#[tokio::test]
async fn a_defect_around_the_loop_does_not_lock_the_chat() {
    let first = Arc::new(Mutex::new(true));
    let model = Model::plain();
    let chat = Chat::with(&model, Vec::new(), |options, _| {
        let first = first.clone();
        options.connector_trouble = Some(Arc::new(move || {
            assert!(!std::mem::take(&mut *lock(&first)), "a defect");
            Default::default()
        }));
    });
    assert!(chat.start("one").await.is_err());
    assert!(!chat.session.is_running());
    assert_eq!(chat.run("two").await.summary, "reply 1");
}

#[tokio::test]
async fn changed_options_count_after_the_run() {
    let (started, release) = (Gate::new(), Gate::new());
    let model = Model::held(&started, &release);
    let chat = Chat::new(&model);
    let running = chat.start("one");
    started.cancelled().await;
    let system = |text: &'static str| -> fl_ports::SessionUpdate {
        Box::new(move |options| options.system = text.into())
    };
    chat.session.update(system("Second"));
    chat.session.update(system("Third"));
    release.cancel();
    ended(running.await);
    chat.run("two").await;
    let systems: Vec<_> = model
        .requests()
        .into_iter()
        .map(|request| request.system)
        .collect();
    assert_eq!(systems, ["Test", "Third"]);
}

#[tokio::test]
async fn a_tool_works_with_what_the_session_gives_it() {
    let model = Model::new(|n, _, _| {
        Box::pin(async move {
            Ok(if n == 1 {
                call("c1", "work", json!({}))
            } else {
                text("ok")
            })
        })
    });
    let seen = Arc::new(Mutex::new(None));
    let work = FakeTool {
        answer: {
            let seen = seen.clone();
            Arc::new(move |_, context| {
                *lock(&seen) = Some((
                    context.session_id.to_string(),
                    context.terminals.is_some(),
                    context.subagents.is_some(),
                    context.approvals.is_some(),
                    context
                        .boundary
                        .os_sandbox
                        .as_ref()
                        .map(|sandbox| sandbox.isolated),
                ));
                Box::pin(async { Ok(fl_events::ToolResult::ok("done".into())) })
            })
        },
        ..FakeTool::new("work", "")
    };
    let chat = Chat::with(&model, vec![Arc::new(work)], |options, _| {
        let sandbox = fl_ports::OsSandbox {
            isolated: true,
            ..Default::default()
        };
        options.boundary.os_sandbox = Some(Arc::new(sandbox));
    });
    let id = chat.run("go").await.session_id;
    assert_eq!(*lock(&seen), Some((id, true, true, true, Some(true))));
}

#[tokio::test]
async fn a_broken_connector_is_told_to_the_model_once() {
    let model = Model::plain();
    let tool = |name: &str, source| {
        let mut tool = FakeTool::new(name, "");
        tool.spec.source = source;
        Arc::new(tool) as Arc<dyn fl_ports::Tool>
    };
    let tools = vec![
        tool("tool_search", ToolSource::Builtin),
        tool("mcp_docs_find", ToolSource::Mcp),
    ];
    let chat = Chat::with(&model, tools, |options, _| {
        options.connector_trouble = Some(Arc::new(|| {
            [("linear".to_owned(), McpProblemKind::SignIn)].into()
        }));
    });
    chat.run("one").await;
    chat.run("two").await;
    let messages = model.last_messages();
    assert!(messages[0].contains("linear"), "{}", messages[0]);
    assert_eq!(messages[1], "two");
}

#[tokio::test]
async fn a_closed_chat_stops_its_run_and_its_commands() {
    let started = Gate::new();
    let chat = Chat::new(&Model::held(&started, &Gate::new()));
    let running = chat.start("one");
    started.cancelled().await;
    chat.jobs.begin("job-1", "sleep 1");
    chat.heard("job.started", 1).await;
    let closing = tokio::time::timeout(Duration::from_secs(3), chat.session.dispose());
    closing.await.expect("it closes at once");
    let result = ended(running.await);
    assert_eq!(result.stop_reason, RunStopReason::Stopped);
    assert!(chat.jobs.is_closed());
    assert_eq!(chat.count("session.finished"), 1);
    let state = |event: fl_events::Event| match event.kind {
        EventKind::SessionState { state } => Some(state.jobs.len()),
        _ => None,
    };
    assert_eq!(
        chat.events().into_iter().filter_map(state).next_back(),
        Some(0)
    );
}

#[tokio::test]
async fn the_status_counts_what_goes_on() {
    let (started, release) = (Gate::new(), Gate::new());
    let chat = Chat::new(&Model::held(&started, &release));
    let running = chat.start("one");
    started.cancelled().await;
    chat.add("q1", "later", None).await.unwrap();
    let status = chat.send(Command::Status).await.unwrap();
    assert_eq!(status["running"], true);
    assert_eq!(status["activeSubagents"], 0);
    let peek = chat.session.peek();
    assert_eq!((peek.running, peek.queue), (true, 1));
    release.cancel();
    ended(running.await);
}
