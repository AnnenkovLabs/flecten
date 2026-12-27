//! Answers that end or continue in an odd way.

use fl_base::Abort;
use fl_events::provider::response_of_error;
use fl_provider_wire::{FailureKind, failure_kind};
use futures_util::StreamExt;
use serde_json::{Value, json};

use crate::support::{Answer, Outcome, Script, adapter, read, request, setup, silent, sse};

const HOST: &str = "https://x.example/v1";

/// The events of one type.
fn of_type<'a>(outcome: &'a Outcome, kind: &str) -> Vec<&'a Value> {
    outcome
        .events
        .iter()
        .filter(|event| event["type"] == kind)
        .collect()
}

fn tools() -> Value {
    json!({ "tools": [
        { "name": "read", "description": "", "parameters": { "type": "object" } },
    ] })
}

#[tokio::test]
async fn a_call_cut_by_the_limit_ends_the_turn_and_does_not_run() {
    let anthropic = |reason: &str| {
        let block = json!({ "type": "tool_use", "id": "t", "name": "read", "input": {} });
        let piece = json!({ "type": "input_json_delta", "partial_json": "{\"path\":" });
        sse(&[
            json!({ "type": "content_block_start", "index": 0, "content_block": block }),
            json!({ "type": "content_block_delta", "index": 0, "delta": piece }),
            json!({ "type": "content_block_stop", "index": 0 }),
            json!({ "type": "message_delta", "delta": { "stop_reason": reason } }),
            json!({ "type": "message_stop" }),
        ])
    };
    let item = json!({
        "type": "function_call", "id": "fc", "call_id": "c", "name": "read",
        "arguments": "{\"path\":", "status": "incomplete",
    });
    let responses = sse(&[
        json!({ "type": "response.output_item.added", "output_index": 0, "item": item }),
        json!({ "type": "response.output_item.done", "output_index": 0, "item": item }),
        json!({ "type": "response.incomplete", "response": {
            "output": [item],
            "incomplete_details": { "reason": "max_output_tokens" },
        } }),
    ]);
    for (protocol, answer) in [
        ("anthropic-messages", anthropic("max_tokens")),
        (
            "anthropic-messages",
            anthropic("model_context_window_exceeded"),
        ),
        ("openai-responses", responses),
    ] {
        let outcome = read(&setup(protocol, HOST), &answer, tools()).await;
        assert_eq!(outcome.error, None, "{protocol}");
        assert!(of_type(&outcome, "tool_call").is_empty());
        assert!(of_type(&outcome, "provider_data").is_empty());
        assert_eq!(of_type(&outcome, "done")[0]["reason"], "max_tokens");
    }
    let broken = read(
        &setup("anthropic-messages", HOST),
        &anthropic("tool_use"),
        tools(),
    )
    .await;
    assert!(broken.error.is_some());
    assert!(of_type(&broken, "done").is_empty());
}

/// Whether the loop asks again is decided by these facts and not by the text.
#[tokio::test]
async fn only_an_answer_that_was_cut_off_is_worth_the_same_request_again() {
    let delta = |delta: Value| sse(&[json!({ "choices": [{ "delta": delta }] })]);
    let done = "data: [DONE]\n\n";
    for (answer, outcome, again) in [
        (delta(json!({ "content": "partial" })), "incomplete", true),
        (
            delta(json!({ "reasoning_content": "private" })) + done,
            "reasoning_only",
            false,
        ),
        (
            delta(json!({ "native_text": "private" })) + done,
            "unsupported_delta",
            false,
        ),
        (format!("data: {{bad\n\n{done}"), "malformed_json", false),
    ] {
        let provider = adapter(
            &setup("openai-chat", HOST),
            Script::new([Answer::sse(&answer)]),
            silent(),
        );
        let events: Vec<_> = provider
            .stream(request(json!({})), Abort::new(), None)
            .collect()
            .await;
        let error = events.into_iter().find_map(Result::err).expect("an error");
        assert_eq!(error.retry().allowed, again, "{outcome}");
        let kind = if again {
            FailureKind::Network
        } else {
            FailureKind::Invalid
        };
        assert_eq!(failure_kind(&error), kind, "{outcome}");
        let receipt = response_of_error(&error).expect("a receipt");
        assert_eq!(receipt.outcome, outcome);
        assert!(!format!("{receipt:?}").contains("private"));
    }
}

#[tokio::test]
async fn an_answer_with_its_reason_is_whole_without_the_last_mark() {
    let answer = sse(&[json!({
        "choices": [{ "delta": { "content": "ok" }, "finish_reason": "stop" }],
    })]);
    let outcome = read(&setup("openai-chat", HOST), &answer, json!({})).await;
    assert_eq!(outcome.error, None);
    assert_eq!(of_type(&outcome, "done")[0]["reason"], "end");
}

#[tokio::test]
async fn an_empty_error_in_a_chunk_is_no_error() {
    let answer = sse(&[json!({
        "error": null,
        "choices": [{ "delta": { "content": "ok" }, "finish_reason": "stop" }],
    })]) + "data: [DONE]\n\n";
    let outcome = read(&setup("openai-chat", HOST), &answer, json!({})).await;
    assert_eq!(outcome.error, None);
    assert_eq!(of_type(&outcome, "text")[0]["delta"], "ok");
}

#[tokio::test]
async fn reasoning_details_of_two_types_stay_apart() {
    let details = |details: Value| json!({ "choices": [{ "delta": { "reasoning_details": details, "content": "x" } }] });
    let answer = sse(&[
        details(json!([{ "type": "reasoning.text", "index": 2, "text": "a" }])),
        details(json!([{ "type": "reasoning.text", "index": 2, "text": "b", "signature": "s" }])),
        details(json!([{ "type": "reasoning.encrypted", "index": 2, "data": "e" }])),
    ]) + "data: [DONE]\n\n";
    let outcome = read(
        &setup("openai-chat", "https://openrouter.ai/api/v1"),
        &answer,
        json!({}),
    )
    .await;
    let expected = json!([
        { "type": "reasoning.text", "index": 2, "text": "ab", "signature": "s" },
        { "type": "reasoning.encrypted", "index": 2, "data": "e" },
    ]);
    assert_eq!(
        of_type(&outcome, "provider_data")[0]["data"]["details"],
        expected
    );
}

#[tokio::test]
async fn frames_that_are_no_objects_do_not_end_a_gemini_answer() {
    let answer = sse(&[
        Value::Null,
        json!(1),
        json!({ "candidates": [{
            "content": { "parts": [null, { "text": "ok" }] },
            "finishReason": "STOP",
        }] }),
    ]);
    let outcome = read(&setup("gemini", HOST), &answer, json!({})).await;
    assert_eq!(outcome.error, None);
    assert_eq!(of_type(&outcome, "text")[0]["delta"], "ok");
}

#[tokio::test]
async fn a_gemini_answer_stopped_for_an_unclear_reason_is_not_complete() {
    for (reason, error) in [
        ("STOP", None),
        (
            "OTHER",
            Some("provider stream stopped: finish reason: OTHER"),
        ),
        (
            "LANGUAGE",
            Some("provider stream stopped: finish reason: LANGUAGE"),
        ),
    ] {
        let answer = sse(&[json!({ "candidates": [{
            "content": { "parts": [{ "text": "half" }] },
            "finishReason": reason,
        }] })]);
        let outcome = read(&setup("gemini", HOST), &answer, json!({})).await;
        assert_eq!(outcome.error.as_deref(), error, "{reason}");
    }
}
