use fl_base::error::codes;
use fl_base::{Abort, Error, Result};
use fl_events::Usage;
use fl_events::provider::{
    ModelEvent, ProviderResponse, ReportedUsage, ResponseStatus, StopReason,
};
use fl_provider_wire::{
    AttemptTarget, Origin, OutputIssue, ProviderError, TransportReason, output_error,
    provider_attempt, response_error, stream_incomplete,
};
use futures_util::{StreamExt, stream};

use crate::endings::receipt;
use crate::support::{collect, text};

fn usage() -> ModelEvent {
    let usage = Usage {
        input: 20,
        output: 10,
        ..Default::default()
    };
    ModelEvent::Usage {
        provider: None,
        model: Some("other".into()),
        attempt_id: None,
        usage,
    }
}

async fn attempt(events: Vec<Result<ModelEvent>>, signal: &Abort) -> Vec<Result<ModelEvent>> {
    let target = AttemptTarget {
        provider: "lab".into(),
        model: "big".into(),
        protocol: "openai-chat".into(),
    };
    collect(provider_attempt(
        stream::iter(events).boxed(),
        target,
        signal.clone(),
    ))
    .await
}

fn response(event: &Result<ModelEvent>) -> &ProviderResponse {
    match event.as_ref().expect("an event") {
        ModelEvent::Response { response }
        | ModelEvent::Done {
            response: Some(response),
            ..
        } => {
            assert_eq!(response.provider.as_deref(), Some("lab"));
            assert_eq!(response.model.as_deref(), Some("big"));
            response
        }
        event => panic!("{event:?} has no receipt"),
    }
}

#[tokio::test]
async fn a_finished_attempt_is_stamped_with_its_route() {
    let done = ModelEvent::Done {
        reason: StopReason::End,
        response: None,
    };
    let reasoning = ModelEvent::Reasoning { delta: "hm".into() };
    let events = vec![Ok(text("да")), Ok(reasoning), Ok(usage()), Ok(done)];
    let events = attempt(events, &Abort::new()).await;
    assert_eq!(events.len(), 4);
    let receipt = response(&events[3]);
    assert_eq!(
        (receipt.status, receipt.outcome.as_str()),
        (ResponseStatus::Complete, "end")
    );
    assert_eq!(
        (receipt.frames, receipt.text_bytes, receipt.reasoning_bytes),
        (3, 4, 2)
    );
    assert_eq!(
        (receipt.usage, receipt.terminal),
        (ReportedUsage::Reported, true)
    );
    assert_eq!(receipt.requested, Some(true));
    match events[2].as_ref().expect("an event") {
        ModelEvent::Usage {
            provider,
            model,
            attempt_id,
            ..
        } => {
            assert_eq!(
                (provider.as_deref(), model.as_deref()),
                (Some("lab"), Some("big"))
            );
            assert_eq!(attempt_id, &receipt.attempt_id);
        }
        event => panic!("{event:?} is not the usage"),
    }
}

#[tokio::test]
async fn a_failed_attempt_leaves_one_receipt_before_its_error() {
    let outcome = async |error: Error, signal: &Abort| {
        let events = attempt(vec![Ok(text("a")), Err(error)], signal).await;
        assert_eq!(events.len(), 3);
        assert!(events[2].is_err());
        let receipt = response(&events[1]);
        assert_eq!(receipt.status, ResponseStatus::Failed);
        (receipt.outcome.clone(), receipt.requested)
    };
    let running = Abort::new();
    let is = |name: &str| (name.to_owned(), Some(true));
    assert_eq!(
        outcome(stream_incomplete("[DONE]"), &running).await,
        is("provider_failure")
    );
    let error = output_error(OutputIssue::MissingToolCall, None);
    assert_eq!(outcome(error, &running).await, is("missing_tool_call"));
    assert_eq!(outcome(Error::cancelled(), &running).await, is("aborted"));
    let stopped = Abort::new();
    stopped.abort(Error::new(codes::TIMEOUT, "enough"));
    assert_eq!(
        outcome(stopped.reason().expect("a reason"), &stopped).await,
        is("aborted")
    );

    let unsent = ProviderError {
        requested: false,
        ..ProviderError::new(Origin::Transport(TransportReason::Http))
    };
    let expected = ("http".to_owned(), Some(false));
    assert_eq!(outcome(unsent.error("limited"), &running).await, expected);
    let known = response_error(receipt(ResponseStatus::Failed, "invalid_chunk"), None);
    assert_eq!(outcome(known, &running).await, is("invalid_chunk"));
}

#[tokio::test]
async fn an_adapter_that_sent_a_receipt_gets_no_second_one() {
    let sent = ModelEvent::Response {
        response: Box::new(receipt(ResponseStatus::Failed, "incomplete")),
    };
    let events = attempt(vec![Ok(sent), Err(Error::internal("x"))], &Abort::new()).await;
    assert_eq!(events.len(), 2);
    assert_eq!(response(&events[0]).outcome, "incomplete");
}
