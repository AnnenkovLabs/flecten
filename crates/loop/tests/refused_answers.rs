//! Answers that a provider refuses as a whole, before any call in them can run.

use std::sync::Arc;
use std::time::Duration;

use fl_base::Error;
use fl_base::error::{Limit, LimitKind};
use fl_base::time::now_ms;
use fl_events::provider::StopReason;
use fl_events::{EventKind, Usage};
use fl_ports::LoopStop;
use fl_ports::testing::{FakeTool, Turn};
use fl_provider_wire::{
    Origin, OutputIssue, ProviderError, Refusal, TransportReason, output_error, stream_refused,
};
use serde_json::to_string;

use crate::recovery::policy;
use crate::support::{Chat, breaks, chat, done, receipt, says, text};

fn fixture(turns: Vec<Turn>) -> Chat {
    let mut chat = chat(turns, vec![FakeTool::new("read", "")]);
    chat.run.retry = policy();
    chat.run.options.response_format = Some(fl_ports::ResponseFormat::Plain);
    chat
}

fn refused(issue: OutputIssue, shown: &str) -> Turn {
    let mut turn = vec![receipt(10, 4), Err(output_error(issue, None))];
    if !shown.is_empty() {
        turn.insert(0, text(shown));
    }
    turn
}

fn announced(chat: &Chat, of: fn(&EventKind) -> Option<&str>) -> Vec<String> {
    let events = chat.events();
    events
        .iter()
        .filter_map(of)
        .map(ToOwned::to_owned)
        .collect()
}

fn retry(event: &EventKind) -> Option<&str> {
    match event {
        EventKind::ProviderRetry { reason, .. } => Some(reason),
        _ => None,
    }
}

#[tokio::test]
async fn two_refusals_are_corrected_without_a_trace_in_the_history() {
    let chat = fixture(vec![
        refused(OutputIssue::UnknownToolCall, "discard this draft"),
        refused(OutputIssue::MalformedJson, ""),
        vec![receipt(10, 4), text("Recovered"), done(StopReason::End)],
    ]);
    let result = chat.go().await.unwrap();
    assert_eq!((result.stop_reason, result.turns), (LoopStop::End, 1));
    let spent = Usage {
        input: 30,
        output: 12,
        ..Usage::default()
    };
    assert_eq!(result.usage, spent);
    let requests = chat.provider.requests();
    let notice = |at: usize| requests[at].messages.last().unwrap().as_user().unwrap();
    assert!(notice(1).ephemeral && notice(1).synthetic);
    let tools = "Available tools for this request: read.";
    assert!(notice(1).content.contains(tools), "{}", notice(1).content);
    assert!(notice(2).content.contains("at most one"));
    assert_eq!(requests[2].parallel_tool_calls, Some(false));
    assert_eq!(requests[2].messages.len(), requests[1].messages.len());
    let sent: String = requests
        .iter()
        .map(|request| to_string(&*request.messages).unwrap())
        .collect();
    let kept = to_string(&*result.messages).unwrap();
    assert!(!sent.contains("discard this draft") && !kept.contains("discard this draft"));
    assert_eq!(result.messages.len(), 2);
    assert_eq!(
        announced(&chat, retry),
        ["unknown_tool_call", "malformed_json"]
    );
    let resets = announced(&chat, |event| match event {
        EventKind::MessageReset { reason } => Some(reason),
        _ => None,
    });
    assert_eq!(resets, ["unknown_tool_call"]);
}

#[tokio::test]
async fn a_refused_answer_that_used_up_the_budget_is_not_corrected() {
    let mut chat = fixture(vec![
        refused(OutputIssue::UnknownToolCall, ""),
        says("never asked for"),
    ]);
    let provider = chat.provider.clone();
    chat.run.options.budget_exhausted = Some(Arc::new(move || {
        (!provider.requests().is_empty()).then(|| "Token budget reached".to_owned())
    }));
    assert_eq!(chat.go().await.unwrap().stop_reason, LoopStop::Budget);
    assert_eq!(chat.provider.requests().len(), 1);
    assert!(announced(&chat, retry).is_empty());
}

#[tokio::test]
async fn another_kind_of_refusal_does_not_start_the_count_again() {
    let chat = fixture(vec![
        refused(OutputIssue::UnknownToolCall, ""),
        refused(OutputIssue::ReasoningOnly, ""),
        refused(OutputIssue::MissingToolCall, ""),
        says("never asked for"),
    ]);
    let error = chat.go().await.unwrap_err();
    assert!(error.message.contains("missing_tool_call"), "{error}");
    assert_eq!(chat.provider.requests().len(), 3);
    assert_eq!(announced(&chat, retry).len(), 2);
}

#[tokio::test]
async fn a_filter_is_not_asked_a_second_time() {
    let filtered = stream_refused(Refusal::ContentFilter);
    let chat = fixture(vec![breaks(filtered), says("never asked for")]);
    chat.go().await.unwrap_err();
    assert_eq!(chat.provider.requests().len(), 1);
}

#[tokio::test]
async fn a_weekly_limit_ends_the_run_with_its_kind_and_its_reset() {
    let wait = Duration::from_secs(3 * 86_400);
    let reset = now_ms() + wait.as_millis() as i64;
    let limited: Error = ProviderError {
        status: Some(429),
        limit_kind: Some(LimitKind::Weekly),
        reset_at: Some(reset),
        retry_after: Some(wait),
        retryable: true,
        ..ProviderError::new(Origin::Transport(TransportReason::Http))
    }
    .error("provider returned 429");
    let chat = fixture(vec![breaks(limited), says("never asked for")]);
    let error = chat.go().await.unwrap_err();
    let limit = error.detail::<Limit>().expect("a limit");
    assert_eq!(limit.kind, LimitKind::Weekly);
    assert!((limit.reset_at.expect("a reset") - reset).abs() < 5_000);
    assert_eq!(chat.provider.requests().len(), 1);
}
