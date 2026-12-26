//! When a run ends and why it goes on.

use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_events::provider::{ModelEvent, StopReason};
use fl_events::{EventKind, ToolResult};
use fl_ports::testing::FakeTool;
use fl_ports::{LoopStop, ResponseFormat};
use fl_prompt::goal::GoalStatus;
use serde_json::json;

use crate::support::{answered, answering, call, calls, chat, done, reasoning, says, text};

#[tokio::test]
async fn a_summary_ends_the_run_and_markdown_ends_a_conversation() {
    for (answer, stop, summary) in [
        (
            "<summary><p>Verified</p></summary>",
            LoopStop::Done,
            "<p>Verified</p>",
        ),
        ("Running the checks.", LoopStop::End, "Running the checks."),
    ] {
        let mut chat = chat(vec![says(answer)], vec![]);
        chat.run.options.response_format = Some(ResponseFormat::Conversation);
        let result = chat.go().await.unwrap();
        assert_eq!((result.stop_reason, result.turns), (stop, 1));
        assert_eq!(result.summary, summary);
        let last = chat.events().into_iter().rev();
        let finished = last.into_iter().find_map(|event| match event {
            EventKind::MessageFinished(message) => Some(message),
            _ => None,
        });
        let finished = finished.unwrap();
        assert_eq!(finished.text, summary);
        assert_eq!(finished.complete, (stop == LoopStop::Done).then_some(true));
    }
}

#[tokio::test]
async fn a_summary_cannot_override_open_criteria() {
    let turns = vec![
        says("Progress\n<summary>Finished</summary>"),
        says("Need the check"),
    ];
    let mut chat = chat(turns, vec![]);
    chat.run.options.max_turns = 2;
    let goal = chat.with_goal(&["Run the required check"]);
    let result = chat.go().await.unwrap();
    assert_eq!(result.stop_reason, LoopStop::MaxTurns);
    assert!(result.done.is_none());
    let reminder = result.messages[2].content();
    assert!(
        reminder.ends_with("\n1. Run the required check"),
        "{reminder}"
    );
    assert_eq!(chat.reasons(), ["continue_goal", "continue_goal"]);
    let goal = goal.lock().unwrap();
    assert_eq!(goal.blocked_reason.as_deref(), Some("turn limit reached"));
}

#[tokio::test]
async fn a_goal_without_progress_ends_after_three_turns() {
    let mut chat = chat(vec![says("a"), says("b"), says("c"), says("d")], vec![]);
    let goal = chat.with_goal(&["Check"]);
    let result = chat.go().await.unwrap();
    assert_eq!((result.stop_reason, result.turns), (LoopStop::End, 3));
    assert_eq!(chat.reasons().last().unwrap(), "goal_no_progress");
    assert_eq!(goal.lock().unwrap().status, GoalStatus::Blocked);
}

#[tokio::test]
async fn a_finished_checklist_meets_the_goal() {
    let list = |status: &str| json!({"kind": "todo", "op": "write", "items": [{"content": "Check", "status": status}]});
    let first = answering("open", "", list("pending"));
    let last = answering("close", "", list("completed"));
    let turns = vec![
        calls(vec![call("1", "open", json!({}))]),
        calls(vec![call("2", "close", json!({}))]),
        says("All good"),
    ];
    let mut chat = chat(turns, vec![first, last]);
    chat.with_goal(&[]);
    let result = chat.go().await.unwrap();
    assert_eq!(chat.reasons(), ["continue_goal", "tool_use", "goal_met"]);
    let report = result.done.unwrap();
    assert_eq!(report.summary, "All good");
    assert!(
        report
            .evidence
            .contains(&"Completed todo: Check".to_owned())
    );
}

#[tokio::test]
async fn the_done_tool_ends_the_run_with_its_report() {
    let mut finish = answering(
        "done",
        "",
        json!({"kind": "done", "summary": "Fixed", "evidence": ["tests pass", 1]}),
    );
    let answer = finish.answer.clone();
    finish.answer = Arc::new(move |args, context| {
        let result = answer(args, context);
        Box::pin(async move {
            Ok(ToolResult {
                terminate: Some(true),
                ..result.await?
            })
        })
    });
    let mut chat = chat(
        vec![vec![
            text("On it."),
            call("1", "done", json!({})),
            done(StopReason::ToolUse),
        ]],
        vec![finish],
    );
    let goal = chat.with_goal(&[]);
    let result = chat.go().await.unwrap();
    assert_eq!(result.stop_reason, LoopStop::Done);
    assert_eq!(
        (result.summary.as_str(), result.last_text.as_str()),
        ("Fixed", "On it.")
    );
    assert_eq!(result.done.unwrap().evidence, ["tests pass"]);
    assert_eq!(goal.lock().unwrap().status, GoalStatus::Met);
    assert_eq!(chat.reasons(), ["done"]);
}

#[tokio::test]
async fn an_answer_of_thoughts_alone_is_asked_for_again() {
    let turns = vec![
        vec![reasoning("still thinking"), done(StopReason::End)],
        says("<summary>ignored tag</summary>"),
    ];
    let mut chat = chat(turns, vec![]);
    chat.run.options.continuations = 1;
    chat.run.options.response_format = Some(ResponseFormat::Plain);
    let result = chat.go().await.unwrap();
    assert_eq!(result.stop_reason, LoopStop::End);
    assert!(result.done.is_none());
    assert_eq!(chat.reasons(), ["continue_empty", "end"]);
}

#[tokio::test]
async fn an_empty_claim_does_not_end_a_later_turn() {
    let turns = vec![
        says("<summary></summary>"),
        calls(vec![call("1", "look", json!({}))]),
        says("<summary>Really done</summary>"),
    ];
    let mut chat = chat(turns, vec![FakeTool::new("look", "seen")]);
    chat.run.options.continuations = 1;
    let goal = chat.with_goal(&[]);
    let result = chat.go().await.unwrap();
    assert_eq!(chat.reasons(), ["continue_empty", "tool_use", "done"]);
    assert_eq!(result.summary, "Really done");
    assert_eq!(goal.lock().unwrap().evidence, ["Really done"]);
}

#[tokio::test]
async fn a_model_that_never_signals_is_reminded_and_then_ends() {
    let look = || calls(vec![call("1", "look", json!({}))]);
    let turns = vec![
        says("Hello"),
        look(),
        says("a"),
        says("b"),
        says("c"),
        says("d"),
    ];
    let mut plain = chat(turns, vec![FakeTool::new("look", "seen")]);
    let hello = plain.go().await.unwrap();
    // Text before any work needs no signal.
    assert_eq!((hello.summary.as_str(), hello.turns), ("Hello", 1));
    plain.run.prompt = "again".to_owned();
    let result = plain.go().await.unwrap();
    assert_eq!(result.summary, "d");
    let reasons = plain.reasons();
    assert_eq!(
        reasons[2..],
        [
            "continue_protocol",
            "continue_protocol",
            "continue_protocol",
            "completion_missing"
        ]
    );
}

#[tokio::test]
async fn a_refused_claim_sends_the_worker_back_and_ends_the_talker() {
    let refusals = Arc::new(Mutex::new(1));
    let turns = || {
        vec![
            says("<summary>Done</summary>"),
            says("<summary>Now done</summary>"),
        ]
    };
    for role in [
        fl_events::event::RunRole::Worker,
        fl_events::event::RunRole::Talker,
    ] {
        *refusals.lock().unwrap() = 1;
        let mut chat = chat(turns(), vec![]);
        chat.run.options.base.role = Some(role);
        let left = refusals.clone();
        chat.run.options.completion_guard = Some(Arc::new(move || {
            let mut left = left.lock().unwrap();
            let refused = *left > 0;
            *left -= i32::from(refused);
            refused.then(|| "The worker is still busy".to_owned())
        }));
        let result = chat.go().await.unwrap();
        if role == fl_events::event::RunRole::Worker {
            assert_eq!(chat.reasons(), ["completion_deferred", "done"]);
            assert_eq!(result.messages[2].content(), "The worker is still busy");
            assert_eq!(result.summary, "Now done");
        } else {
            assert_eq!(chat.reasons(), ["completion_deferred"]);
            assert_eq!(result.messages[1].content(), "The worker is still busy");
            assert_eq!(result.summary, "");
        }
    }
}

#[tokio::test]
async fn a_loop_is_cut_once_and_ends_the_run_the_second_time() {
    let turn = || {
        let mut turn = vec![text("Here is the answer: ")];
        turn.extend((0..60).map(|_| text("the same words again and again. ")));
        turn.push(done(StopReason::End));
        turn
    };
    let mut chat = chat(vec![turn(), turn()], vec![]);
    let goal = chat.with_goal(&["Check"]);
    let result = chat.go().await.unwrap();
    assert_eq!(chat.reasons(), ["repetition_loop", "repetition_loop"]);
    assert_eq!(result.stop_reason, LoopStop::End);
    // Neither answer stays in the history, and the model hears why.
    assert_eq!(crate::support::roles(&result.messages), ["user", "user"]);
    assert!(result.messages[1].content().starts_with(&result.summary));
    assert_eq!(
        goal.lock().unwrap().blocked_reason.as_deref(),
        Some(&*result.summary)
    );
}

#[tokio::test]
async fn a_graceful_stop_lets_the_answer_finish_and_runs_none_of_its_calls() {
    let signed =
        json!({ "kind": "anthropic", "blocks": [{ "type": "thinking", "signature": "s" }] });
    let turn = vec![
        reasoning("first "),
        reasoning("complete"),
        Ok(ModelEvent::ProviderData {
            data: signed.clone(),
        }),
        call("1", "look", json!({})),
        done(StopReason::ToolUse),
    ];
    let ran = Arc::new(Mutex::new(0));
    let count = ran.clone();
    let mut look = FakeTool::new("look", "");
    look.answer = Arc::new(move |_, _| {
        *count.lock().unwrap() += 1;
        Box::pin(async { Ok(ToolResult::default()) })
    });
    let mut chat = chat(vec![turn, says("resumed")], vec![look]);
    let stop = Abort::new();
    let emit = chat.run.options.base.emit.clone();
    chat.run.options.base.stop_signal = Some(stop.clone());
    chat.run.options.base.emit = Arc::new(move |event| {
        if event.name() == "reasoning.delta" {
            stop.cancel();
        }
        emit(event);
    });
    let result = chat.go().await.unwrap();
    assert_eq!(result.stop_reason, LoopStop::Stopped);
    assert_eq!(
        (chat.provider.requests().len(), *ran.lock().unwrap()),
        (1, 0)
    );
    let answer = result.messages[1].as_assistant().unwrap();
    assert_eq!(answer.reasoning, "first complete");
    assert_eq!(answer.provider_data, Some(signed));
    let closed = result.messages[2].as_tool().unwrap();
    assert_eq!(
        (closed.tool_call_id.as_str(), closed.is_error),
        ("1", Some(true))
    );
}

#[tokio::test]
async fn a_cancelled_run_leaves_every_call_answered() {
    let mut chat = chat(
        vec![calls(vec![call("1", "look", json!({}))])],
        vec![FakeTool::new("look", "")],
    );
    let signal = chat.run.options.base.signal.clone();
    let emit = chat.run.options.base.emit.clone();
    chat.run.options.base.emit = Arc::new(move |event| {
        if matches!(event, EventKind::MessageFinished(_)) {
            signal.cancel();
        }
        emit(event);
    });
    let result = chat.go().await.unwrap();
    assert_eq!(result.stop_reason, LoopStop::Stopped);
    assert_eq!(answered(&result.messages), ["1"]);
    let last = result.messages.last().unwrap();
    assert_eq!(
        last.content(),
        "Error: Tool call was interrupted before completion."
    );
}
