use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::Abort;
use fl_base::error::{Error, LimitKind, codes};
use fl_events::provider::{ModelRequest, RequestPurpose};
use fl_ports::ModelProvider;
use fl_provider_wire::{
    FailureKind, Origin, OutputIssue, ProviderError, output_error, stream_error,
};
use tokio::time::{Instant, sleep};

use crate::lab::{ask, config, failing, failover, refusal, request, saying};
use crate::support::{Turns, collect, detail, text};

#[tokio::test(start_paused = true)]
async fn some_failures_are_not_for_another_model() {
    let overflow = ProviderError {
        provider_code: Some("context_length_exceeded".into()),
        ..refusal(400)
    };
    let failures = [
        (
            refusal(401).error("key"),
            FailureKind::Auth,
            codes::PROVIDER_FAILED,
        ),
        (
            refusal(404).error("model"),
            FailureKind::Invalid,
            codes::INVALID_INPUT,
        ),
        (
            overflow.error("long"),
            FailureKind::Context,
            codes::CONTEXT_OVERFLOW,
        ),
        (Error::cancelled(), FailureKind::Aborted, codes::CANCELLED),
    ];
    for (failure, kind, code) in failures {
        let (primary, backup) = (
            Turns::new("primary", [vec![Err(failure)]]),
            Turns::new("backup", []),
        );
        let provider = failover(config(2, 1), &primary, &backup);
        // Only a wrong key makes the target rest; the others are wrong with the request.
        for calls in 1..=if kind == FailureKind::Auth { 1 } else { 2 } {
            let error = ask(&provider, request())
                .await
                .pop()
                .expect("an end")
                .expect_err("failure");
            assert_eq!(
                (detail(&error).origin, error.code),
                (Origin::Failover(kind), code)
            );
            assert_eq!([primary.calls(), backup.calls()], [calls, 0]);
        }
    }
    // The model corrects its own output, and what was shown already is not said again.
    let cut = || stream_error(FailureKind::Network, "cut");
    for turn in [
        vec![Err(output_error(OutputIssue::EmptyCompletion, None))],
        vec![Ok(text("half")), Err(cut())],
    ] {
        let (primary, backup) = (Turns::new("primary", [turn]), Turns::new("backup", []));
        let last = ask(&failover(config(2, 3), &primary, &backup), request())
            .await
            .pop();
        assert!(last.expect("an end").is_err());
        assert_eq!([primary.calls(), backup.calls()], [1, 0]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_long_limit_moves_on_without_waiting() {
    let limit = |seconds| {
        let detail = ProviderError {
            limit_kind: Some(LimitKind::Rate),
            retry_after: Some(Duration::from_secs(seconds)),
            ..refusal(429)
        };
        vec![Err(detail.error("limited"))]
    };
    let told = Arc::new(Mutex::new(Vec::new()));
    for (seconds, waited) in [(3600, 0), (4, 4)] {
        let (primary, backup) = (
            Turns::new("primary", [limit(seconds)]),
            Turns::new("backup", [saying("ok")]),
        );
        let log = Arc::clone(&told);
        let started = Instant::now();
        let provider = failover(config(1, 3), &primary, &backup);
        let on_rate_limit = Arc::new(move |attempt: u32, delay: Duration| {
            log.lock().expect("log").push((attempt, delay.as_secs()));
        });
        collect(provider.stream(request(), Abort::new(), Some(on_rate_limit))).await;
        assert_eq!((started.elapsed().as_secs(), backup.calls()), (waited, 1));
    }
    assert_eq!(*told.lock().expect("told"), [(1, 4)]);
}

#[tokio::test(start_paused = true)]
async fn a_stop_during_a_wait_ends_with_its_reason() {
    let (primary, backup) = (
        Turns::new("primary", [failing(500)]),
        Turns::new("backup", []),
    );
    let provider = failover(config(2, 3), &primary, &backup);
    let signal = Abort::new();
    let (mut events, ()) = tokio::join!(
        collect(provider.stream(request(), signal.clone(), None)),
        async {
            sleep(Duration::from_millis(100)).await;
            signal.abort(Error::new(codes::TIMEOUT, "enough"));
        }
    );
    assert_eq!(
        events.pop().expect("an end").expect_err("a stop").message,
        "enough"
    );
    assert_eq!((events.len(), primary.calls(), backup.calls()), (0, 1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_progress_request_never_leaves_the_primary_model() {
    let (primary, backup) = (
        Turns::new("primary", [failing(500)]),
        Turns::new("backup", []),
    );
    let provider = failover(config(2, 1), &primary, &backup);
    let request = ModelRequest {
        purpose: Some(RequestPurpose::Progress),
        ..request()
    };
    let events = ask(&provider, request.clone()).await;
    assert_eq!((events.len(), primary.calls(), backup.calls()), (1, 1, 0));
    ask(&provider, request).await;
    assert_eq!(primary.calls(), 2);
}
