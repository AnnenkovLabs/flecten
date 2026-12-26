//! Answers the model has to correct.

use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_events::provider::StopReason;
use fl_events::{EventKind, Message, ToolResult, Usage};
use fl_ports::testing::{FakeTool, Turn};
use fl_ports::{LoopStop, ResponseFormat, SteeringMessage};
use fl_prompt::goal::{RetryPolicy, RetryPolicyOptions};
use fl_provider_wire::{Origin, ProviderError, TransportReason};
use serde_json::{Value, json};

use crate::support::{Chat, answered, breaks, call, calls, chat, done, receipt, roles, says, text};

pub fn policy() -> Option<Arc<Mutex<RetryPolicy>>> {
    let options = RetryPolicyOptions {
        base_delay_ms: 0,
        ..RetryPolicyOptions::default()
    };
    Some(Arc::new(Mutex::new(RetryPolicy::new(options))))
}

fn bad(id: &str) -> Turn {
    calls(vec![call(id, "record", json!({"broken": true}))])
}

/// `record` keeps the values that were really written.
fn fixture(turns: Vec<Turn>) -> (Chat, Arc<Mutex<Vec<String>>>) {
    let writes = Arc::<Mutex<Vec<String>>>::default();
    let log = writes.clone();
    let mut record = FakeTool::new("record", "");
    record.spec.mutating = true;
    record.answer = Arc::new(move |args: Value, _| {
        let value = args["value"].as_str().unwrap_or_default().to_owned();
        log.lock().unwrap().push(value.clone());
        Box::pin(async move {
            if value == "uncertain" {
                return Ok(ToolResult {
                    error: Some("Uncertain".to_owned()),
                    data: Some(json!({"errorKind": "invalid_args"})),
                    ..ToolResult::default()
                });
            }
            Ok(ToolResult::ok("confirmed".to_owned()))
        })
    });
    let mut chat = chat(turns, vec![record]);
    chat.run.options.response_format = Some(ResponseFormat::Plain);
    chat.run.retry = policy();
    (chat, writes)
}

fn write(id: &str, value: &str) -> fl_base::Result<fl_events::provider::ModelEvent> {
    call(id, "record", json!({ "value": value }))
}

fn retries(chat: &Chat) -> Vec<String> {
    let events = chat.events().into_iter();
    events
        .filter_map(|event| match event {
            EventKind::ProviderRetry { reason, .. } => Some(reason),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn two_refused_batches_are_left_out_of_one_request_and_stay_in_the_history() {
    let (chat, writes) = fixture(vec![
        calls(vec![write("committed", "once")]),
        bad("bad1"),
        calls(vec![
            call("bad2", "record", json!({"broken": true})),
            call("bad3", "absent", json!({})),
        ]),
        calls(vec![write("fixed", "new")]),
        says("finished"),
    ]);
    let result = chat.go().await.unwrap();
    assert_eq!(result.stop_reason, LoopStop::End);
    assert_eq!(*writes.lock().unwrap(), ["once", "new"]);
    let requests = chat.provider.requests();
    assert!(answered(&requests[2].messages).contains(&"bad1"));
    assert_eq!(requests[3].parallel_tool_calls, Some(false));
    assert_eq!(
        roles(&requests[3].messages),
        ["user", "assistant", "tool", "user"]
    );
    assert_eq!(answered(&requests[3].messages), ["committed"]);
    assert_eq!(requests[4].parallel_tool_calls, Some(true));
    assert_eq!(
        answered(&result.messages),
        ["committed", "bad1", "bad2", "bad3", "fixed"]
    );
    // The correction itself was only in the request.
    assert_eq!(
        result
            .messages
            .iter()
            .filter(|m| m.as_user().is_some())
            .count(),
        1
    );
}

#[tokio::test]
async fn broken_answers_after_a_refusal_keep_their_usage() {
    let (chat, _) = fixture(vec![
        bad("bad"),
        vec![text("incomplete"), receipt(7, 2)],
        vec![receipt(7, 2), done(StopReason::ToolUse)],
        vec![receipt(7, 2), text("finished"), done(StopReason::End)],
    ]);
    let result = chat.go().await.unwrap();
    let expected = Usage {
        input: 21,
        output: 6,
        ..Usage::default()
    };
    assert_eq!(result.usage, expected);
    assert_eq!(
        roles(&chat.provider.requests()[3].messages),
        ["user", "user"]
    );
    assert_eq!(retries(&chat), ["missing_terminal", "missing_tool_call"]);
}

#[tokio::test]
async fn two_calls_with_one_id_do_nothing() {
    let turns = vec![
        calls(vec![write("dup", "one"), write("dup", "two")]),
        says("finished"),
    ];
    let (chat, writes) = fixture(turns);
    assert_eq!(chat.go().await.unwrap().summary, "finished");
    assert!(writes.lock().unwrap().is_empty());
    assert_eq!(retries(&chat), ["duplicate_tool_call_id"]);
}

#[tokio::test]
async fn a_call_that_ran_is_never_left_out() {
    let (chat, writes) = fixture(vec![
        calls(vec![
            write("ok", "one"),
            call("bad", "record", json!({"broken": true})),
        ]),
        calls(vec![write("ran", "uncertain")]),
        bad("bad2"),
        says("finished"),
    ]);
    chat.go().await.unwrap();
    assert_eq!(*writes.lock().unwrap(), ["one", "uncertain"]);
    let requests = chat.provider.requests();
    assert_eq!(
        answered(&requests[3].messages),
        ["ok", "bad", "ran", "bad2"]
    );
}

#[tokio::test]
async fn a_new_message_ends_the_row_of_refusals() {
    let (mut chat, _) = fixture(vec![bad("bad"), bad("bad2"), says("finished")]);
    let count = Mutex::new(0);
    chat.run.options.take_steering = Some(Arc::new(move || {
        let mut count = count.lock().unwrap();
        *count += 1;
        let messages = (*count == 2).then(|| SteeringMessage {
            text: "New instruction".to_owned(),
            ..SteeringMessage::default()
        });
        Box::pin(async move { Ok(messages.into_iter().collect()) })
    }));
    chat.go().await.unwrap();
    let requests = chat.provider.requests();
    let messages = &requests[2].messages;
    assert!(
        messages
            .iter()
            .any(|message| message.content().starts_with("New instruction"))
    );
    assert_eq!(answered(messages), ["bad", "bad2"]);
}

#[tokio::test]
async fn input_that_stays_invalid_ends_a_run_without_limits() {
    let (mut chat, writes) = fixture(vec![bad("1"), bad("2"), bad("3")]);
    chat.run.options.max_turns = 0;
    let error = chat.go().await.unwrap_err();
    assert!(error.message.contains("three consecutive steps"));
    assert_eq!(chat.provider.requests().len(), 3);
    assert!(writes.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_lost_connection_does_not_reset_the_corrections() {
    let lost = ProviderError {
        retryable: true,
        ..ProviderError::new(Origin::Transport(TransportReason::Network))
    };
    let draft = || vec![text("incomplete")];
    let (chat, _) = fixture(vec![
        draft(),
        breaks(lost.error("disconnected")),
        draft(),
        draft(),
    ]);
    let error = chat.go().await.unwrap_err();
    assert!(
        error.message.contains("missing_terminal"),
        "{}",
        error.message
    );
    let requests = chat.provider.requests();
    assert_eq!(requests.len(), 4);
    assert!(
        requests[2]
            .messages
            .last()
            .unwrap()
            .as_user()
            .unwrap()
            .ephemeral
    );
    assert_eq!(requests[3].parallel_tool_calls, Some(false));
}

#[tokio::test]
async fn a_stop_during_a_correction_sends_no_other_request() {
    let (mut chat, _) = fixture(vec![vec![text("incomplete")], says("finished")]);
    let stop = Abort::new();
    chat.run.options.base.stop_signal = Some(stop.clone());
    chat.run.options.base.emit = Arc::new(move |event| {
        if matches!(event, EventKind::ProviderRetry { .. }) {
            stop.cancel();
        }
    });
    chat.go().await.unwrap_err();
    assert_eq!(chat.provider.requests().len(), 1);
}

#[tokio::test]
async fn a_correction_without_tools_or_with_a_thought_alone_says_so() {
    let empty = |name: &str| {
        fl_provider_wire::output_error(
            fl_provider_wire::OutputIssue::ALL
                .iter()
                .copied()
                .find(|issue| issue.as_str() == name)
                .unwrap(),
            None,
        )
    };
    let (chat, _) = fixture(vec![breaks(empty("reasoning_only")), says("finished")]);
    chat.go().await.unwrap();
    let last =
        |chat: &Chat| -> Message { chat.provider.requests()[1].messages.last().unwrap().clone() };
    let notice = last(&chat);
    assert!(
        notice
            .content()
            .contains(&*fl_base::prompt!("loop/repair-empty.md", trim))
    );
    assert!(notice.content().contains("record"));

    let mut plain = crate::support::chat(vec![vec![text("x")], says("finished")], vec![]);
    plain.run.retry = policy();
    plain.go().await.unwrap();
    assert!(
        last(&plain)
            .content()
            .contains(&*fl_base::prompt!("loop/repair-no-tools.md", trim))
    );
}
