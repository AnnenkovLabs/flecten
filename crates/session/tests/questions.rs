//! Questions of the model to the user.

use fl_events::Command;
use fl_events::ToolResult;
use fl_ports::testing::FakeTool;
use fl_proto::question::{QuestionAnswer, QuestionItem, QuestionPrompt};
use serde_json::json;
use std::sync::Arc;

use crate::support::{Chat, Model, call, ended, said, text};

fn item() -> QuestionItem {
    serde_json::from_value(json!({
        "id": "color", "header": "Color", "question": "Which color?",
        "options": [
            { "label": "Red", "description": "Warm" },
            { "label": "Blue", "description": "Cold" }
        ]
    }))
    .unwrap()
}

fn answer(id: &str) -> Command {
    Command::QuestionRespond {
        id: id.into(),
        answers: vec![QuestionAnswer {
            id: "color".into(),
            values: vec!["Blue".into()],
            custom_text: None,
            plan: None,
        }],
        note: None,
        actor: None,
        orchestrator: None,
    }
}

/// A tool that asks, in the background or not.
fn ask(background: bool) -> Arc<FakeTool> {
    Arc::new(FakeTool {
        answer: Arc::new(move |_, context| {
            Box::pin(async move {
                let questions = context.questions.expect("questions");
                let prompt = QuestionPrompt {
                    id: "q1".into(),
                    call_id: context.call_id.as_deref().map(str::to_owned),
                    actor: None,
                    background: background.then_some(true),
                    questions: vec![item()],
                };
                if background {
                    let asked = questions.ask_background(prompt).expect("a question");
                    return Ok(ToolResult::ok(format!("asked {}", asked.id)));
                }
                let resolution = questions.ask(prompt, context.signal).await?;
                Ok(ToolResult::ok(resolution.answers[0].values.join(", ")))
            })
        }),
        ..FakeTool::new("ask", "")
    })
}

fn asking() -> Arc<Model> {
    Model::new(|n, _, _| {
        Box::pin(async move {
            Ok(match n {
                1 => call("c1", "ask", json!({})),
                _ => text(&format!("reply {n}")),
            })
        })
    })
}

fn waiting(chat: &Chat) -> Option<String> {
    let state = chat.session.peek().state?;
    Some(state.questions?.first()?.id.clone())
}

#[tokio::test]
async fn a_call_waits_for_the_answer_of_the_user() {
    let model = asking();
    let chat = Chat::with(&model, vec![ask(false)], |_, _| {});
    let running = chat.start("paint it");
    chat.heard("question.requested", 1).await;
    let id = waiting(&chat).unwrap();
    assert!(chat.session.waits_for(&id));
    assert_eq!(chat.session.peek().approvals, 1);
    let resolution = chat.send(answer(&id)).await.unwrap();
    assert_eq!(resolution["status"], "answered");
    ended(running.await);
    assert_eq!(said(&model.requests()[1].messages[2]), "Blue");
    assert!(waiting(&chat).is_none());
    // The question is closed, so a second answer changes nothing.
    assert!(chat.send(answer(&id)).await.unwrap().is_null());
}

#[tokio::test]
async fn an_answer_after_the_run_starts_the_next_one() {
    let model = asking();
    let chat = Chat::with(&model, vec![ask(true)], |_, _| {});
    chat.run("paint it").await;
    let id = waiting(&chat).unwrap();
    assert_eq!(chat.session.peek().approvals, 0);
    chat.send(answer(&id)).await.unwrap();
    chat.heard("session.finished", 2).await;
    let told = &model.last_messages()[2];
    assert!(told.starts_with("Background question answered:"), "{told}");
    assert!(told.contains("Blue"), "{told}");
}

#[tokio::test]
async fn an_answer_during_the_run_goes_into_it() {
    let started = crate::support::Gate::new();
    let release = crate::support::Gate::new();
    let model = {
        let (started, release) = (started.clone(), release.clone());
        Model::new(move |n, _, _| {
            let (started, release) = (started.clone(), release.clone());
            Box::pin(async move {
                if n == 2 {
                    started.cancel();
                    release.cancelled().await;
                }
                Ok(if n == 1 {
                    call("c1", "ask", json!({}))
                } else {
                    text("reply")
                })
            })
        })
    };
    let chat = Chat::with(&model, vec![ask(true)], |_, _| {});
    let running = chat.start("paint it");
    started.cancelled().await;
    chat.send(answer(&waiting(&chat).unwrap())).await.unwrap();
    release.cancel();
    ended(running.await);
    assert_eq!(chat.count("session.started"), 1);
    assert_eq!(chat.count("steer.applied"), 1);
    assert!(model.last_messages()[2].contains("Blue"));
}

#[tokio::test]
async fn a_dismissed_question_starts_nothing_in_an_idle_chat() {
    let model = asking();
    let chat = Chat::with(&model, vec![ask(true)], |_, _| {});
    chat.run("paint it").await;
    let id = waiting(&chat).unwrap();
    let dismiss = Command::QuestionDismiss { id, note: None };
    assert_eq!(chat.send(dismiss).await.unwrap()["status"], "dismissed");
    assert!(chat.queued().is_empty());
    assert_eq!(chat.count("session.started"), 1);
}
