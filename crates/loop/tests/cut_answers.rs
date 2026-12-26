//! Answers that the output limit cut.

use std::sync::{Arc, Mutex};

use fl_events::EventKind;
use fl_events::provider::StopReason;
use fl_ports::testing::FakeTool;
use fl_ports::{LoopStop, ResponseFormat};
use serde_json::{Value, json};

use crate::support::{answered, answering, call, chat, cut, done, says, text};

fn counting(name: &str) -> (FakeTool, Arc<Mutex<Vec<Value>>>) {
    let seen = Arc::<Mutex<Vec<Value>>>::default();
    let log = seen.clone();
    let mut tool = FakeTool::new(name, "");
    tool.answer = Arc::new(move |args, _| {
        log.lock().unwrap().push(args);
        Box::pin(async { Ok(fl_events::ToolResult::ok("ran".to_owned())) })
    });
    (tool, seen)
}

#[tokio::test]
async fn whole_calls_run_and_the_cut_one_gets_an_error() {
    let (look, seen) = counting("look");
    let turns = vec![
        cut(vec![
            call("1", "look", json!({"n": 1})),
            call("2", "look", json!({})),
        ]),
        says("<summary>ok</summary>"),
    ];
    let chat = chat(turns, vec![look]);
    let result = chat.go().await.unwrap();
    assert_eq!(*seen.lock().unwrap(), [json!({"n": 1})]);
    assert_eq!(answered(&result.messages), ["1", "2"]);
    let last = result.messages[3].content();
    assert_eq!(
        last,
        format!(
            "Error: {}",
            fl_base::prompt!("loop/truncated-call.md", trim)
        )
    );
    assert_eq!(chat.reasons(), ["tool_use", "done"]);
    let finished = |event: &EventKind| matches!(event, EventKind::ToolFinished { .. });
    assert_eq!(
        chat.events().iter().filter(|event| finished(event)).count(),
        2
    );
}

#[tokio::test]
async fn the_checklist_of_a_cut_answer_counts() {
    let list = json!({"kind": "todo", "op": "write", "items": [{"content": "Check it", "status": "pending"}]});
    let turns = vec![
        cut(vec![
            call("1", "todo", json!({})),
            call("2", "todo", json!({})),
        ]),
        says("<summary>Done</summary>"),
    ];
    let mut chat = chat(turns, vec![answering("todo", "", list)]);
    chat.run.options.max_turns = 2;
    let goal = chat.with_goal(&[]);
    let result = chat.go().await.unwrap();
    assert!(result.done.is_none());
    assert_eq!(goal.lock().unwrap().criteria, ["Check it"]);
}

#[tokio::test]
async fn an_answer_with_one_cut_call_is_asked_for_again_as_often_as_allowed() {
    let (look, seen) = counting("look");
    let turn = || cut(vec![call("1", "look", json!({}))]);
    let mut chat = chat(vec![turn(), turn()], vec![look]);
    chat.run.options.continuations = 1;
    let result = chat.go().await.unwrap();
    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(result.stop_reason, LoopStop::End);
    assert_eq!(chat.reasons(), ["continue_length", "end"]);
}

#[tokio::test]
async fn a_cut_text_goes_on() {
    let turns = vec![
        vec![text("Half"), done(StopReason::MaxTokens)],
        says("and half"),
    ];
    let mut chat = chat(turns, vec![]);
    chat.run.options.continuations = 1;
    chat.run.options.response_format = Some(ResponseFormat::Conversation);
    let result = chat.go().await.unwrap();
    assert_eq!(chat.reasons(), ["continue_length", "end"]);
    let notice = result.messages[2].content();
    assert_eq!(notice, &*fl_base::prompt!("loop/continue-length.md", trim));
}
