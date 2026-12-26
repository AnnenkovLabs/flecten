//! The two ways to stop, and what they leave behind.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use fl_base::Abort;
use fl_events::approval::{ApprovalChoice, ApprovalPrompt};
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRequest, PermissionRule};
use fl_events::command::StopMode;
use fl_events::{RunStopReason, ToolResult};
use fl_policy::{RuleEngine, RuleEngineOptions};
use fl_ports::testing::FakeTool;
use serde_json::json;

use crate::support::{Chat, Gate, Model, call, ended, said, text};

#[tokio::test]
async fn a_graceful_stop_lets_the_running_command_finish_and_skips_the_next() {
    let (started, release) = (Gate::new(), Gate::new());
    let ran = Arc::new(AtomicUsize::new(0));
    let work = {
        let (started, release, ran) = (started.clone(), release.clone(), ran.clone());
        Arc::new(FakeTool {
            answer: Arc::new(move |_, context| {
                let (started, release) = (started.clone(), release.clone());
                ran.fetch_add(1, Ordering::Relaxed);
                Box::pin(async move {
                    started.cancel();
                    release.cancelled().await;
                    context.signal.check()?;
                    Ok(ToolResult::ok("complete output".into()))
                })
            }),
            ..FakeTool::new("work", "")
        })
    };
    let model = Model::new(|n, _, _| {
        Box::pin(async move {
            let mut turn = call("c1", "work", json!({}));
            turn.insert(1, call("c2", "work", json!({})).remove(0));
            Ok(if n == 1 { turn } else { text("resumed") })
        })
    });
    let chat = Chat::with(&model, vec![work], |_, _| {});
    let running = chat.start("first");
    started.cancelled().await;
    let stopped = chat.stop(StopMode::Graceful).await;
    assert_eq!(stopped, json!({ "stopped": true, "mode": "graceful" }));
    let state = chat.session.peek().state.unwrap();
    assert!(state.running);
    assert_eq!(state.stop_requested, Some(true));
    release.cancel();
    assert_eq!(ended(running.await).stop_reason, RunStopReason::Stopped);
    assert_eq!(ran.load(Ordering::Relaxed), 1);
    let results: Vec<_> = chat.session.history()[2..].iter().map(said).collect();
    assert_eq!(results, ["complete output", "The run was stopped."]);
    assert_eq!(
        chat.session.peek().state.unwrap().stop_requested,
        Some(false)
    );
    assert_eq!(chat.run("next").await.summary, "resumed");
}

#[tokio::test]
async fn a_forced_stop_ends_a_request_after_a_graceful_one_did_not() {
    let started = Gate::new();
    let chat = Chat::new(&Model::held(&started, &Gate::new()));
    let running = chat.start("first");
    started.cancelled().await;
    chat.stop(StopMode::Graceful).await;
    assert_eq!(chat.stop(StopMode::Force).await["mode"], "force");
    let result = ended(running.await);
    assert_eq!(result.stop_reason, RunStopReason::Stopped);
    assert_eq!(chat.count("error"), 0);
    assert_eq!(
        chat.stop(StopMode::Force).await,
        json!({ "stopped": false })
    );
}

#[tokio::test]
async fn a_run_that_still_prepares_can_be_stopped() {
    let (preparing, release) = (Gate::new(), Gate::new());
    let model = Model::plain();
    let chat = Chat::with(&model, Vec::new(), |options, _| {
        let (preparing, release) = (preparing.clone(), release.clone());
        options.expand_prompt = Some(Arc::new(move |prompt| {
            let (preparing, release) = (preparing.clone(), release.clone());
            Box::pin(async move {
                preparing.cancel();
                release.cancelled().await;
                Ok(prompt)
            })
        }));
    });
    let running = chat.start("first");
    preparing.cancelled().await;
    chat.stop(StopMode::Force).await;
    release.cancel();
    assert_eq!(ended(running.await).stop_reason, RunStopReason::Stopped);
    assert!(model.requests().is_empty());
}

fn asks_first() -> (Arc<FakeTool>, RuleEngine) {
    let ask = PermissionRule::new(PermissionAction::Shell, PermissionPolicy::Ask);
    let engine = RuleEngine::new(
        RuleEngineOptions {
            rules: vec![ask],
            ..RuleEngineOptions::default()
        },
        None,
        None,
    );
    let tool = FakeTool {
        answer: Arc::new(move |_, context| {
            let permissions = context.permissions.clone().expect("rules");
            let request = PermissionRequest {
                session_id: Some(context.session_id.to_string()),
                ..PermissionRequest::new(PermissionAction::Shell, "work", "/work")
            };
            let prompt = ApprovalPrompt {
                id: permissions.decide(&request).approval_id.expect("it waits"),
                request,
                reason: "test".into(),
                call_id: context.call_id.as_deref().map(str::to_owned),
                human_only: false,
            };
            Box::pin(async move {
                let gate = context.approvals.expect("a gate");
                let stop = context.wait_signal.expect("a way to stop waiting");
                let signal = Abort::any(&[context.signal, stop]);
                let outcome = gate.wait(prompt, signal, Some(permissions)).await?;
                Ok(ToolResult::ok(outcome.choice.as_str().into()))
            })
        }),
        ..FakeTool::new("work", "")
    };
    (Arc::new(tool), engine)
}

async fn asking() -> (
    Chat,
    fl_base::BoxFuture<'static, fl_base::Result<fl_ports::CommandReply>>,
) {
    let model = Model::new(|n, _, _| {
        Box::pin(async move {
            Ok(if n == 1 {
                call("c1", "work", json!({}))
            } else {
                text("ok")
            })
        })
    });
    let (tool, engine) = asks_first();
    let chat = Chat::with(&model, vec![tool], |options, _| {
        options.permissions = Some(Arc::new(engine));
    });
    let running = chat.start("go");
    chat.heard("approval.requested", 1).await;
    (chat, running)
}

fn waiting(chat: &Chat) -> String {
    chat.session.peek().state.unwrap().approvals[0].id.clone()
}

#[tokio::test]
async fn the_user_decides_a_waiting_call() {
    let (chat, running) = asking().await;
    let id = waiting(&chat);
    assert!(chat.session.waits_for(&id));
    let respond = fl_events::Command::ApprovalAllowAll {
        ids: vec!["gone".into(), id.clone()],
    };
    let decisions = chat.send(respond).await.unwrap();
    assert_eq!(decisions.as_array().unwrap().len(), 1);
    ended(running.await);
    assert_eq!(
        said(&chat.session.history()[2]),
        ApprovalChoice::AllowOnce.as_str()
    );
    assert!(!chat.session.waits_for(&id));
    assert_eq!(chat.count("approval.resolved"), 1);
}

#[tokio::test]
async fn any_stop_releases_a_waiting_call_without_running_it() {
    for mode in [StopMode::Graceful, StopMode::Force] {
        let (chat, running) = asking().await;
        chat.stop(mode).await;
        assert_eq!(ended(running.await).stop_reason, RunStopReason::Stopped);
        assert!(chat.session.peek().state.unwrap().approvals.is_empty());
        assert_eq!(chat.count("approval.resolved"), 1);
    }
}
