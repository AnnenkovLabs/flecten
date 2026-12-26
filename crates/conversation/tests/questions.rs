//! The Worker asks about the conversation, and hands and gets files with their words.

use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_events::command::RunCommand;
use fl_events::event::RunRole;
use fl_events::provider::ModelRequest;
use fl_events::{Command, EventKind, Message, ToolResult};
use fl_ports::testing::FakeTool;
use fl_proto::question::{QuestionAnswer, QuestionPrompt};
use serde_json::json;

use crate::support::*;

fn ask(id: &str, args: serde_json::Value) -> Turn {
    call(id, "ask_talker", args)
}

#[tokio::test]
async fn the_worker_asks_about_the_chat_while_the_talker_answers() {
    let human = "Look at the layout. Keep the copper color.";
    let (streaming, release) = (Gate::new(), Gate::new());
    let questions = Arc::<Mutex<Vec<(ModelRequest, Abort)>>>::default();
    let (asked, begun, open) = (questions.clone(), streaming.clone(), release.clone());
    let ordinary = Arc::new(Mutex::new(0));
    let talker = Model::new(move |_, request, signal| {
        if request.system.starts_with(QUESTION) {
            let number = {
                let mut asked = lock(&asked);
                asked.push((request, signal.clone()));
                asked.len()
            };
            return Box::pin(async move {
                if number > 1 {
                    return Err(signal.cancelled().await);
                }
                let mut turn = text("Keep the copper color.");
                turn.insert(0, usage(47.0, 6.0));
                Ok(turn)
            });
        }
        let number = {
            let mut count = lock(&ordinary);
            *count += 1;
            *count
        };
        let (begun, open) = (begun.clone(), open.clone());
        Box::pin(async move {
            Ok(match number {
                1 => start("Inspect the layout."),
                2 => {
                    begun.cancel();
                    open.cancelled().await;
                    text("I look at it.")
                }
                _ => text("I checked it."),
            })
        })
    });
    let worker = held_script(
        &streaming,
        vec![
            ask("peek", json!({ "peek": true })),
            ask("first", json!({ "question": "Which color stays?" })),
            ask(
                "second",
                json!({ "question": "Was there a preferred size?" }),
            ),
            call(
                "verify",
                "criterion",
                json!({ "operation": "report", "report": {
                    "criterionId": "result", "status": "met",
                    "evidence": { "kind": "tool_result", "callId": "first", "statement": "So." },
                } }),
            ),
            summary("I inspected the layout."),
        ],
    );
    let chat = Project::new(&talker, &worker, Vec::new()).open().await;
    let run = chat.start(RunCommand {
        prompt: human.into(),
        ..RunCommand::default()
    });
    until("the second question", || lock(&questions).len() == 2).await;
    assert!(chat.session.peek().running, "the Talker still answers");
    let first = lock(&questions)[0].0.clone();
    assert!(first.tools.is_empty());
    assert_eq!(said(&first.messages[0]), human);
    assert!(heard(&first).contains("Which color stays?"));
    let budget = chat.status().await["taskBudget"].clone();
    assert_eq!(budget["spent"]["tokens"], 53);
    let requests = worker.requests();
    assert!(heard(&requests[1]).contains(&format!("### User\n{human}")));
    assert!(heard(&requests[2]).ends_with("Keep the copper color."));
    assert!(!offered(&talker.requests()[0]).contains(&"ask_talker".to_owned()));

    let Some(EventKind::ToolStarted { call }) = chat.worker("tool.started").pop() else {
        panic!("no call");
    };
    let cancel = Command::ToolCancel { call_id: call.id };
    assert_eq!(
        chat.send(cancel).await.unwrap(),
        json!({ "cancelled": true })
    );
    assert!(lock(&questions)[1].1.is_aborted());
    assert!(chat.session.peek().running);
    release.cancel();
    run.await.unwrap();
    until("the end", || chat.phase() == "accepted").await;
    assert!(chat.texts().contains(&"I look at it.".to_owned()));
    assert!(!chat.texts().contains(&"Keep the copper color.".to_owned()));
    let report = &chat.results(chat.worker("tool.finished"), "criterion")[0];
    let refusal = "Evidence must reference a successful tool result from this assignment";
    assert_eq!(
        report.error.as_deref(),
        Some(refusal),
        "words of the Talker prove nothing"
    );
}

#[tokio::test]
async fn files_go_to_the_worker_with_the_words_about_them() {
    let release = Gate::new();
    let talker = script(vec![
        call(
            "start",
            "worker",
            json!({ "operation": "start", "task": "Implement the layout.", "attachments": [
                { "path": "spec.md", "comment": "Follow the exact header height." },
            ] }),
        ),
        text("I started."),
        call(
            "steer",
            "worker",
            json!({ "operation": "steer", "message": "Also the sidebar.", "attachments": [
                { "path": "side.md", "comment": "Keep it 240px wide." },
            ] }),
        ),
        text("I passed it on."),
        summary("Ready."),
    ]);
    let worker = work(vec![call("w", "wait", json!({})), summary("Implemented.")]);
    let tools = vec![gated_tool("wait", &release, RunRole::Worker)];
    let project = Project::new(&talker, &worker, tools);
    std::fs::write(project.dir.join("spec.md"), "Header is 56px tall.").unwrap();
    std::fs::write(project.dir.join("side.md"), "Sidebar on the left.").unwrap();
    let chat = project.open().await;
    let run = |prompt: &str, file: &str| {
        chat.start(RunCommand {
            prompt: prompt.into(),
            attachments: Some(vec![file.into()]),
            ..RunCommand::default()
        })
    };
    run("Make the layout", "spec.md").await.unwrap();
    until("the work", || !chat.worker("tool.started").is_empty()).await;
    run("And the sidebar", "side.md").await.unwrap();
    release.cancel();
    until("the end", || chat.phase() == "accepted").await;
    let texts = |request: &ModelRequest| -> String {
        let messages = request.messages.iter();
        let own = messages.filter(|message| matches!(message, Message::User(_)));
        own.map(said).collect::<Vec<_>>().join("\n---\n")
    };
    let first = texts(&worker.requests()[0]);
    assert!(first.contains("# Attached files"), "{first}");
    assert!(first.contains("Follow the exact header height."));
    let last = texts(worker.requests().last().unwrap());
    assert!(last.contains("Also the sidebar."));
    assert!(last.contains("Keep it 240px wide."), "{last}");
}

#[tokio::test]
async fn a_late_answer_reaches_the_talker_when_the_worker_is_done() {
    let mut ask = FakeTool::new("ask", "");
    ask.answer = Arc::new(|_, context| {
        Box::pin(async move {
            let item = json!({
                "id": "color", "header": "Color", "question": "Which color?",
                "options": [
                    { "label": "Red", "description": "Warm" },
                    { "label": "Blue", "description": "Cold" },
                ],
            });
            let prompt = QuestionPrompt {
                id: "q1".into(),
                call_id: context.call_id.as_deref().map(str::to_owned),
                actor: None,
                background: Some(true),
                questions: vec![serde_json::from_value(item)?],
            };
            let questions = context.questions.expect("questions");
            let asked = questions.ask_background(prompt).expect("a question");
            Ok(ToolResult::ok(asked.id))
        })
    });
    let talker = script(vec![
        start("Paint it."),
        text("I started."),
        summary("Painted red for now."),
        text("I pass the color on."),
    ]);
    let worker = work(vec![call("ask", "ask", json!({})), summary("Painted.")]);
    let chat = Project::new(&talker, &worker, vec![Arc::new(ask)]);
    let chat = chat.open().await;
    chat.run("Paint it").await;
    until("the final answer", || chat.is_complete()).await;
    until("the chat rests", || !chat.session.is_running()).await;
    let answer = Command::QuestionRespond {
        id: "q1".into(),
        answers: vec![QuestionAnswer {
            id: "color".into(),
            values: vec!["Blue".into()],
            custom_text: None,
            plan: None,
        }],
        note: None,
        actor: None,
        orchestrator: None,
    };
    let reply = chat.send(answer).await.unwrap();
    assert!(!reply.is_null());
    until("the Talker hears", || talker.requests().len() == 4).await;
    let last = heard(&talker.requests()[3]);
    assert!(last.contains("Background question answered:"), "{last}");
    assert!(last.contains("Blue"));
}
