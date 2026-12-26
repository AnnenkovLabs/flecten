//! `context.compact` and what waits for it.

use std::sync::Arc;

use fl_events::command::StopMode;
use fl_events::queue::QueueItemMode;
use fl_events::{Command, EventKind};
use fl_ports::PromptTextPart;
use fl_proto::compaction::CompactAction;
use fl_proto::reasoning_effort::ReasoningEffort;
use serde_json::json;

use crate::support::{Chat, Gate, Model, ended, said, text, until};

const SUMMARY: &str = r#"{"progress":"Did the earlier work","locations":"a.ts","instructions":"none","nextSteps":"continue","risks":"none"}"#;

fn words(tag: &str) -> String {
    let words: Vec<_> = (0..700).map(|index| format!("{tag}{index}")).collect();
    words.join(" ")
}

/// A model with long answers. Summaries, and answers to `slow` messages, wait for the gate.
fn model(release: &Gate) -> Arc<Model> {
    let release = release.clone();
    Model::new(move |_, request, signal| {
        let release = release.clone();
        let last = said(request.messages.last().expect("a message"));
        Box::pin(async move {
            let page = request.response_format.is_some() || request.tool_choice.is_some();
            if page || last.starts_with("slow") {
                tokio::select! {
                    () = async { drop(release.cancelled().await) } => {}
                    reason = signal.cancelled() => return Err(reason),
                }
            }
            Ok(text(&if page {
                SUMMARY.to_owned()
            } else {
                words("reply")
            }))
        })
    })
}

/// A chat long enough to be compacted.
async fn long(model: &Arc<Model>) -> Chat {
    let chat = Chat::with(model, Vec::new(), |options, _| {
        options.context.window = 100_000;
        options.context.reserve = 1000;
        options.max_output_tokens = 500;
        options.variant = Some("deep".to_owned());
        options.reasoning = Some(ReasoningEffort::High);
        options.system = "Fixed\n\nToday".into();
        let part = |text: &str, dynamic| PromptTextPart {
            text: text.to_owned(),
            english: true,
            dynamic,
            session_frozen: false,
        };
        options.system_parts = Some(Arc::new(vec![part("Fixed", false), part("Today", true)]));
    });
    chat.run(&format!("first {}", words("a"))).await;
    chat.run(&format!("second {}", words("b"))).await;
    chat
}

fn compact(action: Option<CompactAction>) -> Command {
    Command::ContextCompact {
        focus: None,
        action,
    }
}

fn trail(chat: &Chat) -> Vec<String> {
    let told = |event: fl_events::Event| match event.kind {
        EventKind::ContextCompaction(progress) => {
            let progress = serde_json::to_value(progress).unwrap();
            Some(progress["status"].as_str().unwrap().to_owned())
        }
        EventKind::ContextCompacted(_) => Some("compacted".to_owned()),
        _ => None,
    };
    chat.events().into_iter().filter_map(told).collect()
}

fn history(chat: &Chat) -> String {
    chat.session
        .history()
        .iter()
        .map(said)
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn an_idle_chat_is_compacted_once_and_reads_as_busy() {
    let release = Gate::new();
    let model = model(&release);
    let chat = long(&model).await;
    let requests = model.requests().len();
    let compacting = chat.session.send(compact(None));
    until(|| model.requests().len() > requests).await;
    assert!(chat.session.is_running());
    let again = chat.send(compact(None)).await.unwrap();
    assert_eq!(again, json!({ "compacted": false, "running": true }));
    release.cancel();
    let fl_ports::CommandReply::Json(reply) = compacting.await.unwrap() else {
        panic!("a record");
    };
    assert_eq!(reply["compacted"], true);
    assert_eq!(trail(&chat), ["started", "compacted"]);
    let asked = &model.requests()[requests];
    assert_eq!(
        (asked.variant.as_deref(), asked.reasoning),
        (Some("deep"), Some(ReasoningEffort::High))
    );
    assert_eq!(
        (asked.system.as_str(), asked.system_dynamic.as_deref()),
        ("Fixed", Some("Today"))
    );
    assert!(!chat.session.is_running());
    let summarized = history(&chat);
    assert!(summarized.contains("Did the earlier work"));
    assert_eq!(chat.send(compact(None)).await.unwrap()["compacted"], false);
    assert_eq!(history(&chat), summarized);
}

#[tokio::test]
async fn a_stop_cancels_a_compaction_and_leaves_the_history() {
    let model = model(&Gate::new());
    let chat = long(&model).await;
    let before = history(&chat);
    let requests = model.requests().len();
    let compacting = chat.session.send(compact(None));
    until(|| model.requests().len() > requests).await;
    assert_eq!(chat.stop(StopMode::Force).await["stopped"], true);
    let fl_ports::CommandReply::Json(reply) = compacting.await.unwrap() else {
        panic!("a record");
    };
    assert_eq!(
        (&reply["compacted"], &reply["reason"]),
        (&json!(false), &json!("aborted"))
    );
    assert_eq!(trail(&chat), ["started", "cancelled"]);
    assert_eq!(history(&chat), before);
}

#[tokio::test]
async fn a_message_sent_during_a_compaction_goes_out_after_it() {
    for mode in [QueueItemMode::Queue, QueueItemMode::Steer] {
        let release = Gate::new();
        let model = model(&release);
        let chat = long(&model).await;
        let requests = model.requests().len();
        let compacting = chat.session.send(compact(None));
        until(|| model.requests().len() > requests).await;
        chat.add("q1", "queued question", Some(mode)).await.unwrap();
        release.cancel();
        compacting.await.unwrap();
        chat.heard("session.finished", 3).await;
        assert_eq!(chat.prompts()[2], "queued question");
    }
}

#[tokio::test]
async fn a_request_during_a_run_is_carried_out_after_it() {
    let release = Gate::new();
    let model = model(&release);
    let chat = long(&model).await;
    let requests = model.requests().len();
    let running = chat.start("slow third");
    until(|| model.requests().len() > requests).await;
    assert_eq!(
        chat.send(compact(None)).await.unwrap(),
        json!({ "scheduled": true })
    );
    chat.send(compact(None)).await.unwrap();
    release.cancel();
    ended(running.await);
    until(|| trail(&chat).last().is_some_and(|last| last == "compacted")).await;
    assert_eq!(trail(&chat), ["scheduled", "started", "compacted"]);
    until(|| !chat.session.is_running()).await;
}

#[tokio::test]
async fn a_scheduled_compaction_can_be_cancelled() {
    let release = Gate::new();
    let model = model(&release);
    let chat = long(&model).await;
    let requests = model.requests().len();
    let running = chat.start("slow third");
    until(|| model.requests().len() > requests).await;
    chat.send(compact(None)).await.unwrap();
    let cancelled = chat
        .send(compact(Some(CompactAction::Cancel)))
        .await
        .unwrap();
    assert_eq!(cancelled, json!({ "cancelled": true }));
    release.cancel();
    ended(running.await);
    assert_eq!(trail(&chat), ["scheduled", "cancelled"]);
}

#[tokio::test]
async fn a_reopened_chat_can_be_compacted_without_a_run() {
    let release = Gate::new();
    release.cancel();
    let model = model(&release);
    let saved = long(&model).await.session.history();
    let chat = Chat::with(&model, Vec::new(), |options, _| {
        options.context.window = 100_000;
        options.context.reserve = 1000;
        options.session_id = Some("s-old".into());
        options.load_history = Some(Arc::new(move |_| {
            let saved = saved.clone();
            Box::pin(async move { Ok(saved) })
        }));
    });
    let check = chat
        .send(compact(Some(CompactAction::Check)))
        .await
        .unwrap();
    assert_eq!(check["compactable"], true);
    assert_eq!(chat.send(compact(None)).await.unwrap()["compacted"], true);
}
