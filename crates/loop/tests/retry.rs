//! Requests and calls that fail.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::Abort;
use fl_base::error::{LimitKind, codes};
use fl_events::provider::ModelRequest;
use fl_events::{EventKind, ToolResult};
use fl_loop::OpenModelStream;
use fl_ports::testing::FakeTool;
use fl_ports::{LoopStop, ModelProvider, ModelStream, OnRateLimit};
use fl_provider_wire::{FailureKind, Origin, ProviderError, TransportReason};
use futures_util::StreamExt;
use serde_json::json;

use crate::recovery::policy;
use crate::support::{breaks, call, calls, chat, direct_stream, says, text};

fn lost() -> fl_base::Error {
    let error = ProviderError {
        retryable: true,
        ..ProviderError::new(Origin::Transport(TransportReason::Network))
    };
    error.error("disconnected")
}

#[tokio::test]
async fn a_lost_connection_is_tried_again_and_the_draft_is_thrown_away() {
    let mut first = vec![text("half an ans")];
    first.extend(breaks(lost()));
    let mut chat = chat(vec![first, says("<summary>whole</summary>")], vec![]);
    chat.run.retry = policy();
    let result = chat.go().await.unwrap();
    assert_eq!(result.summary, "whole");
    assert_eq!(result.messages.len(), 2);
    let events = chat.events();
    let kinds: Vec<&str> = events
        .iter()
        .filter_map(|event| match event {
            EventKind::MessageStarted => Some("started"),
            EventKind::ProviderRetry { .. } => Some("retry"),
            EventKind::MessageReset { .. } => Some("reset"),
            EventKind::MessageFinished(_) => Some("finished"),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, ["started", "reset", "retry", "started", "finished"]);
}

#[tokio::test]
async fn what_was_on_screen_when_a_run_fails_stays_in_the_chat() {
    let mut turn = vec![text("half an ans")];
    turn.extend(breaks(lost()));
    let chat = chat(vec![turn], vec![]);
    chat.go().await.unwrap_err();
    let kept = chat.events().into_iter().find_map(|event| match event {
        EventKind::MessageFinished(message) => Some(message.text),
        _ => None,
    });
    assert_eq!(kept.as_deref(), Some("half an ans"));
    let history = chat.run.options.history.messages();
    assert_eq!(history.last().unwrap().content(), "half an ans");
}

#[tokio::test]
async fn an_error_that_cannot_pass_ends_the_run_at_once() {
    let error = ProviderError {
        status: Some(401),
        ..ProviderError::new(Origin::Transport(TransportReason::Http))
    };
    let mut chat = chat(vec![breaks(error.error("no key")), says("x")], vec![]);
    chat.run.retry = policy();
    let goal = chat.with_goal(&["Check"]);
    chat.go().await.unwrap_err();
    assert_eq!(chat.provider.requests().len(), 1);
    assert!(goal.lock().unwrap().blocked_reason.is_some());
}

#[tokio::test]
async fn no_request_goes_out_after_the_budget() {
    let mut chat = chat(
        vec![calls(vec![call("1", "look", json!({}))]), says("x")],
        vec![FakeTool::new("look", "")],
    );
    let history = chat.run.options.history.clone();
    let budget = move || (history.len() > 1).then(|| "The budget is used up".to_owned());
    chat.run.options.budget_exhausted = Some(Arc::new(budget));
    let result = chat.go().await.unwrap();
    assert_eq!(result.stop_reason, LoopStop::Budget);
    assert_eq!(chat.provider.requests().len(), 1);
}

/// A provider that never answers.
struct Silent;

impl ModelProvider for Silent {
    fn id(&self) -> &str {
        "silent"
    }
    fn model(&self) -> &str {
        "silent"
    }
    fn stream(&self, _: ModelRequest, _: Abort, _: Option<OnRateLimit>) -> ModelStream {
        futures_util::stream::pending().boxed()
    }
}

#[tokio::test(start_paused = true)]
async fn a_provider_that_falls_silent_is_given_up() {
    let mut chat = chat(vec![], vec![]);
    chat.run.options.base.provider = Arc::new(Silent);
    let started = tokio::time::Instant::now();
    let error = chat.go().await.unwrap_err();
    assert_ne!(error.code, codes::CANCELLED);
    assert!(
        started.elapsed() >= Duration::from_secs(60),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn the_request_goes_through_the_model_service() {
    let mut chat = chat(vec![says("<summary>x</summary>")], vec![]);
    let asked = Arc::new(Mutex::new(0));
    let (count, direct) = (asked.clone(), direct_stream());
    let open: OpenModelStream = Arc::new(move |provider, request, signal, services, limit| {
        *count.lock().unwrap() += 1;
        direct(provider, request, signal, services, limit)
    });
    chat.run.parts.model_stream = open;
    chat.go().await.unwrap();
    assert_eq!(*asked.lock().unwrap(), 1);
}

#[tokio::test]
async fn each_failure_is_answered_by_its_own_rule() {
    let failed = |origin, change: fn(&mut ProviderError)| {
        let mut error = ProviderError::new(origin);
        change(&mut error);
        error.error("failed")
    };
    let http = Origin::Transport(TransportReason::Http);
    let cases = [
        (
            failed(Origin::Stream(FailureKind::Server), |_| {}),
            Some("server"),
        ),
        (
            failed(Origin::Failover(FailureKind::Timeout), |_| {}),
            Some("network"),
        ),
        (
            failed(http, |error| error.status = Some(503)),
            Some("server"),
        ),
        (
            failed(http, |error| {
                error.status = Some(429);
                error.limit_kind = Some(LimitKind::FiveHour);
                error.retry_after = Some(Duration::ZERO);
            }),
            Some("quota_5h"),
        ),
        (
            failed(http, |error| {
                error.status = Some(400);
                error.provider_code = Some("context_length_exceeded".to_owned());
            }),
            Some("context"),
        ),
        (failed(http, |error| error.status = Some(401)), None),
        (failed(http, |error| error.status = Some(402)), None),
        (
            failed(Origin::Transport(TransportReason::Proxy), |_| {}),
            None,
        ),
    ];
    for (error, kind) in cases {
        let mut chat = chat(vec![breaks(error), says("<summary>x</summary>")], vec![]);
        chat.run.retry = policy();
        assert_eq!(chat.go().await.is_ok(), kind.is_some());
        let announced = chat.events().into_iter().find_map(|event| match event {
            EventKind::ProviderRetry { kind, .. } => Some(kind.as_str()),
            _ => None,
        });
        assert_eq!(announced, kind);
    }
}

#[tokio::test]
async fn a_call_that_fails_the_same_way_for_long_ends_a_run_without_a_turn_limit() {
    let failing = FakeTool {
        answer: Arc::new(|_, _| {
            let error = Some("no such file".to_owned());
            Box::pin(async {
                Ok(ToolResult {
                    ok: false,
                    error,
                    ..ToolResult::ok(String::new())
                })
            })
        }),
        ..FakeTool::new("read", "")
    };
    let turn = |at: i32| {
        calls(vec![call(
            &format!("c{at}"),
            "read",
            json!({ "path": "gone" }),
        )])
    };
    let mut chat = chat((0..40).map(turn).collect(), vec![failing]);
    chat.run.options.max_turns = 0;
    let result = chat.go().await.unwrap();
    assert_eq!((result.stop_reason, result.turns), (LoopStop::End, 12));
    let told = "Stopped repeated failing read loop after repeated identical errors.";
    assert_eq!(result.summary, told);
    assert_eq!(chat.reasons().last().unwrap(), "tool_error_loop");
}
