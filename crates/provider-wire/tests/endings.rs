//! How an answer can go wrong: errors inside the stream, missing ends, unusable output.

use std::time::Duration;

use fl_base::Error;
use fl_base::error::{LimitKind, codes};
use fl_events::provider::{ProviderResponse, ReportedUsage, ResponseStatus, response_of_error};
use fl_provider_wire::{
    FailureKind, Origin, OutputIssue, ProviderError, QuotaScope, Refusal, StreamFailure,
    TransportReason, failure_kind, output_error, output_issue, provider_failure, rate_limit_delay,
    read_stream_failure, response_error, response_label, stream_blocked, stream_error,
    stream_failed, stream_incomplete, stream_interrupted, stream_refused, tool_argument_object,
};
use serde_json::{Value, json};

use crate::support::detail;

fn read(payload: Value) -> StreamFailure {
    let scope = QuotaScope {
        provider_id: "endings".into(),
        ..Default::default()
    };
    read_stream_failure(&payload, "provider stream error", &scope)
}

pub fn receipt(status: ResponseStatus, outcome: &str) -> ProviderResponse {
    ProviderResponse {
        protocol: "openai-chat".into(),
        provider: None,
        model: None,
        attempt_id: None,
        requested: None,
        status,
        outcome: outcome.into(),
        request_id: None,
        original_finish_reason: None,
        frames: 3,
        invalid_frames: 0,
        unsupported_frames: 0,
        text_bytes: 4,
        reasoning_bytes: 0,
        tool_calls: 0,
        usage: ReportedUsage::Missing,
        terminal: false,
        duration_ms: 1.0,
    }
}

#[test]
fn errors_of_a_stream_are_sorted_by_their_codes() {
    let sorted = |error: Value| {
        let failure = read(json!({ "error": error }));
        (
            failure.kind,
            failure.status,
            failure.provider_code.unwrap_or_default(),
            failure.message,
        )
    };
    for (error, kind, status, code, message) in [
        (
            json!({ "code": 429, "status": "RESOURCE_EXHAUSTED", "message": "slow down" }),
            FailureKind::RateLimit,
            Some(429),
            "resource_exhausted",
            "resource_exhausted: slow down",
        ),
        (
            json!({ "code": 403, "status": "PERMISSION_DENIED", "message": "denied" }),
            FailureKind::Unknown,
            Some(403),
            "permission_denied",
            "permission_denied: denied",
        ),
        (
            json!({ "code": 402, "message": "No credits" }),
            FailureKind::Unknown,
            Some(402),
            "payment_required",
            "No credits",
        ),
        (
            json!({ "type": "billing_error", "code": "card", "message": "Declined" }),
            FailureKind::Unknown,
            None,
            "billing_error",
            "billing_error (card): Declined",
        ),
        (
            json!({ "code": "usage_limit_reached" }),
            FailureKind::RateLimit,
            None,
            "usage_limit_reached",
            "provider stream error (error (usage_limit_reached))",
        ),
        (
            json!({ "type": "overloaded_error", "message": "Overloaded" }),
            FailureKind::Server,
            None,
            "overloaded_error",
            "overloaded_error: Overloaded",
        ),
        (
            json!({ "type": "invalid_request_error", "message": "maximum context length exceeded" }),
            FailureKind::Unknown,
            None,
            "context_length_exceeded",
            "invalid_request_error: maximum context length exceeded",
        ),
        (
            json!({}),
            FailureKind::Server,
            None,
            "",
            "provider stream error",
        ),
        (json!(" gone "), FailureKind::Server, None, "", "gone"),
    ] {
        let expected = (kind, status, code.to_owned(), message.to_owned());
        assert_eq!(sorted(error.clone()), expected, "{error}");
    }
    assert_eq!(read(json!("plain")).message, "plain");
}

/// The interface shows a card for each of these codes, and asking again would only repeat them.
#[test]
fn a_final_code_survives_every_wrapper() {
    use FailureKind::{Auth, Context, Invalid, Quota};
    for (codes, kind) in [
        (
            "invalid_request invalid_request_error invalid_argument failed_precondition \
             bad_request not_found not_found_error \
             content_policy_violation",
            Invalid,
        ),
        (
            "authentication_error unauthenticated permission_error permission_denied",
            Auth,
        ),
        (
            "context_length_exceeded context_window_exceeded token_limit_exceeded request_too_large \
             max_tokens_exceeded string_above_max_length",
            Context,
        ),
        (
            "insufficient_quota insufficient_credits billing_error billing_hard_limit_reached \
             billing_not_active payment_required",
            Quota,
        ),
    ] {
        for code in codes.split_whitespace() {
            let failure = read(json!({ "error": { "code": code, "message": "boom" } }));
            assert_eq!(failure.kind, FailureKind::Unknown, "{code}");
            assert!(failure.message.contains(code));
            let error = failure.error("boom");
            let receipt = receipt(ResponseStatus::Failed, "provider_error");
            let error = provider_failure(response_error(receipt, Some(error)));
            assert_eq!(detail(&error).provider_code.as_deref(), Some(code));
            assert_eq!(failure_kind(&error), kind, "{code}");
            assert!(!error.retry().allowed, "{code}");
        }
    }
    let gemini = json!({ "error": {
        "code": 400, "status": "INVALID_ARGUMENT",
        "message": "The input token count (1200000) exceeds the maximum number of tokens allowed",
    } });
    let error = read(gemini).error("too long");
    assert_eq!(error.code, codes::CONTEXT_OVERFLOW);
}

#[test]
fn a_limit_inside_a_stream_is_remembered() {
    let scope = QuotaScope {
        provider_id: "endings-limit".into(),
        ..Default::default()
    };
    let payload = json!({ "error": {
        "code": 429, "status": "RESOURCE_EXHAUSTED", "message": "Rate limited",
        "details": [{ "retryDelay": "12s" }],
    } });
    let failure = read_stream_failure(&payload, "x", &scope);
    assert_eq!(failure.limit_kind, Some(LimitKind::Rate));
    assert_eq!(failure.retry_after, Some(Duration::from_secs(12)));
    assert!(rate_limit_delay(&scope) > Duration::from_secs(10));
    let error = stream_failed(&failure);
    assert_eq!(
        error.message,
        "provider stream failed: stream error: rate_limit: resource_exhausted: Rate limited"
    );
    assert_eq!(
        (error.status(), error.retry().after),
        (Some(429), failure.retry_after)
    );
    assert!(error.retry().allowed);
    assert_eq!(
        detail(&error).origin,
        Origin::Stream(FailureKind::RateLimit)
    );
}

#[test]
fn unfinished_answers_say_what_is_missing() {
    let error = stream_incomplete("message_stop");
    let text = "provider stream incomplete: stream error: network; missing message_stop";
    assert_eq!(
        (error.message.as_str(), error.retry().allowed),
        (text, true)
    );

    let lost = ProviderError::new(Origin::Transport(TransportReason::Network)).error("reset");
    let error = stream_interrupted(lost, "[DONE]");
    let text = "provider stream incomplete: stream error: network; interrupted before [DONE]";
    assert_eq!(
        (error.message.as_str(), error.retry().allowed),
        (text, true)
    );
    let stall = stream_error(FailureKind::Timeout, "stalled");
    assert_eq!(stream_interrupted(stall, "[DONE]").message, "stalled");

    let error = stream_refused(Refusal::ContentFilter);
    assert_eq!(
        error.message,
        "provider stream stopped: finish reason: content_filter"
    );
    assert!(!error.retry().allowed);
    let error = stream_blocked("Gemini blocked the request: OTHER");
    let text = "provider stream failed: stream error: safety: Gemini blocked the request: OTHER";
    assert_eq!(error.message, text);
    assert_eq!(
        detail(&error).provider_code.as_deref(),
        Some("content_policy_violation")
    );
}

#[test]
fn an_error_with_a_receipt_keeps_the_facts_of_its_cause() {
    let failed =
        |outcome: &str, cause| response_error(receipt(ResponseStatus::Failed, outcome), cause);
    let error = failed("incomplete", None);
    assert_eq!(
        error.message,
        "provider stream contract failed: incomplete; missing [DONE]"
    );
    assert!(!error.retry().allowed);
    assert_eq!(response_of_error(&error).expect("a receipt").frames, 3);
    assert_eq!(
        detail(&error).origin,
        Origin::Response(FailureKind::BadRequest)
    );

    let cause = read(json!({ "error": { "code": 429, "message": "slow" } }));
    let error = failed("provider_error", Some(cause.error("slow")));
    assert_eq!(
        (error.message.as_str(), error.status()),
        ("slow", Some(429))
    );
    assert_eq!(
        detail(&error).origin,
        Origin::Response(FailureKind::RateLimit)
    );
    assert!(error.retry().allowed);

    // A stall is worth another try, whoever noticed it.
    let stall = ProviderError {
        retryable: true,
        ..ProviderError::new(Origin::Transport(TransportReason::Timeout))
    };
    let error = failed(
        "incomplete",
        Some(stall.error("Provider stream stalled for 60000 ms.")),
    );
    assert_eq!(
        detail(&error).origin,
        Origin::Response(FailureKind::Timeout)
    );
    assert!(error.retry().allowed);

    let overflow = read(json!({ "error": { "code": "context_length_exceeded" } }));
    let error = failed("provider_error", Some(overflow.error("too long")));
    assert_eq!(error.code, codes::CONTEXT_OVERFLOW);
}

#[test]
fn receipts_take_only_plain_names() {
    assert_eq!(response_label("req_01:AB-c.d"), "req_01:AB-c.d");
    for bad in ["", "two words", "naïve", &"x".repeat(129)] {
        assert_eq!(response_label(bad), "[invalid]", "{bad}");
    }
}

#[test]
fn only_failures_of_the_output_are_output_issues() {
    let error = output_error(OutputIssue::UnknownToolCall, None);
    assert_eq!(error.message, "Invalid model response: unknown_tool_call");
    assert_eq!(output_issue(&error), Some(OutputIssue::UnknownToolCall));

    let failed = |outcome| response_error(receipt(ResponseStatus::Failed, outcome), None);
    assert_eq!(
        output_issue(&failed("reasoning_only")),
        Some(OutputIssue::ReasoningOnly)
    );
    assert_eq!(
        output_issue(&provider_failure(failed("malformed_json"))),
        Some(OutputIssue::MalformedJson)
    );
    for outcome in [
        "unsupported_chunk",
        "content_filter",
        "refusal",
        "unknown_finish_reason",
    ] {
        assert_eq!(output_issue(&failed(outcome)), None, "{outcome}");
    }
    let unsent = ProviderResponse {
        requested: Some(false),
        ..receipt(ResponseStatus::Failed, "empty_body")
    };
    assert_eq!(output_issue(&response_error(unsent, None)), None);
    let refused = read(json!({ "error": { "code": 400 } })).error("no");
    let error = response_error(receipt(ResponseStatus::Failed, "empty_body"), Some(refused));
    assert_eq!(output_issue(&error), None);
    assert_eq!(output_issue(&Error::internal("x")), None);

    let object = tool_argument_object(json!("{\"path\":\"a\"}")).expect("arguments");
    assert_eq!(object["path"], "a");
    let error = tool_argument_object(json!("{\"path\":\"a")).expect_err("half of a call");
    assert_eq!(
        output_issue(&error),
        Some(OutputIssue::IncompleteToolArguments)
    );
}
