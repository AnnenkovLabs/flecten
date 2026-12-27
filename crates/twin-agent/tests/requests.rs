//! One learning request: its answer format, its tools and its bill.

use std::sync::{Arc, Mutex};

use fl_base::{Abort, Error, Result};
use fl_events::provider::{ModelEvent, ProviderResponse, StopReason};
use fl_ports::{Twin, TwinFailure, TwinLesson};
use fl_proto_services::twin::{TwinEpisode, TwinTrainingState};
use fl_provider_wire::{Origin, ProviderError, TransportReason};
use serde_json::json;

use crate::support::{Fixture, Model, call, from_flecten, say, say_text, sent, settled, usage};

/// Asks once about some words of the user.
async fn learn(model: &Arc<Model>, signal: Option<Abort>) -> Result<Option<TwinLesson>> {
    let f = Fixture::new();
    let twin = f.twin(model).await;
    twin.configure(json!({ "enabled": true })).await.unwrap();
    let episode = TwinEpisode {
        session_id: "live".to_owned(),
        text: "Keep the checkout on one screen".to_owned(),
        before: None,
        after: None,
        preceding_assistant: None,
        reference: None,
    };
    twin.observe(episode, signal).await
}

fn bill(error: &Error) -> &TwinFailure {
    error
        .detail()
        .expect("the error tells what the request cost")
}

fn refused(status: u16) -> Error {
    ProviderError {
        status: Some(status),
        ..ProviderError::new(Origin::Transport(TransportReason::Http))
    }
    .error("The service refused the request.")
}

#[tokio::test]
async fn asks_again_without_the_answer_format_where_it_is_unknown() {
    for status in [400, 422] {
        let model = Model::new("test", move |request| match request.response_format {
            Some(_) => vec![Err(refused(status))],
            None => say(&json!({ "candidates": [] })),
        });
        let lesson = learn(&model, None).await.unwrap().unwrap();
        assert_eq!(model.count(), 2);
        assert_eq!(lesson.usage.cost_usd, Some(0.01));
        assert_eq!(lesson.usage.missing_requests, Some(0));
    }
    let model = Model::new("test", |_| vec![Err(refused(401))]);
    let error = learn(&model, None).await.unwrap_err();
    assert_eq!(model.count(), 1);
    assert_eq!(bill(&error).usage.missing_requests, Some(1));
}

#[tokio::test]
async fn a_cut_or_broken_answer_is_an_error_with_its_cost() {
    let cut = vec![
        usage(50, 30),
        Ok(ModelEvent::Text {
            delta: r#"{"candidates": []}"#.to_owned(),
        }),
        Ok(ModelEvent::Done {
            reason: StopReason::MaxTokens,
            response: None,
        }),
    ];
    let mut cut = Some(cut);
    let model = Model::new("test", move |_| cut.take().unwrap());
    let error = learn(&model, None).await.unwrap_err();
    assert_eq!(
        error.message,
        "Twin response was incomplete. No candidates were saved."
    );
    let failure = bill(&error);
    assert_eq!((failure.usage.input, failure.usage.output), (50.0, 30.0));
    assert_eq!(
        (failure.provider.as_str(), failure.repetition),
        ("test", false)
    );

    let model = Model::new("test", |_| {
        say_text("I changed my mind.\n{\"candidates\": []}")
    });
    let error = learn(&model, None).await.unwrap_err();
    assert!(error.message.starts_with("Twin returned invalid JSON."));

    let model = Model::new("test", |_| call("read", json!({ "path": "a" })));
    let error = learn(&model, None).await.unwrap_err();
    assert_eq!(error.message, "Twin extraction cannot execute tools");
}

#[tokio::test]
async fn an_answer_in_circles_is_cut_and_named() {
    let model = Model::new("test", |_| {
        say_text(&"The same line again and again.\n".repeat(400))
    });
    let error = learn(&model, None).await.unwrap_err();
    assert!(bill(&error).repetition, "{error:?}");
}

#[tokio::test]
async fn a_stopped_signal_asks_nothing() {
    let model = Model::new("test", |_| say(&json!({ "candidates": [] })));
    let signal = Abort::new();
    signal.abort(Error::invalid("Stopped by the user."));
    let error = learn(&model, Some(signal)).await.unwrap_err();
    assert_eq!(error.message, "Stopped by the user.");
    assert_eq!(bill(&error).usage.requested, Some(false));
    assert_eq!(model.count(), 0);
}

#[tokio::test]
async fn an_import_opens_the_original_history_with_general_tools() {
    let f = Fixture::new();
    f.session("one", "Keep the checkout on one screen");
    let path = f.cwd.join(".flecten/sessions/one/events.jsonl");
    let mut turn = 0;
    let model = Model::new("test", move |_| {
        turn += 1;
        match turn {
            1 => call("read", json!({ "path": path })),
            2 => call("read", json!({ "path": "/etc/hostname" })),
            _ => say(&json!({ "candidates": [] })),
        }
    });
    let twin = f.twin(&model).await;
    twin.train(from_flecten()).await.unwrap();
    let done = settled(&twin).await.training;
    assert_eq!(done.state, TwinTrainingState::Ready, "{}", done.message);
    assert_eq!(done.usage.input, 60.0);
    let requests = model.requests();
    let names: Vec<&str> = requests[0]
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect();
    assert!(
        names == ["bash", "read", "media_read"] || names == ["read", "media_read", "grep", "glob"],
        "{names:?}"
    );
    assert!(sent(&requests[1]).contains("message.finished"));
    // The result of the second call says no: only the project and its histories are open.
    assert!(
        sent(&requests[2]).contains("outside"),
        "{}",
        sent(&requests[2])
    );
}

#[tokio::test]
async fn what_the_service_signed_goes_back_with_the_result_of_the_tool() {
    let signed =
        json!({ "kind": "anthropic", "blocks": [{ "type": "thinking", "signature": "s" }] });
    let (first, data) = (Mutex::new(true), signed.clone());
    let model = Model::new("test", move |_| {
        if !std::mem::take(&mut *first.lock().unwrap()) {
            return say(&json!({ "candidates": [] }));
        }
        let mut turn = call("grep", json!({ "pattern": "checkout" }));
        turn.insert(0, Ok(ModelEvent::ProviderData { data: data.clone() }));
        turn
    });
    let f = Fixture::new();
    f.session("one", "Keep the checkout on one screen");
    let twin = f.twin(&model).await;
    twin.train(from_flecten()).await.unwrap();
    settled(&twin).await;
    let requests = model.requests();
    let answer = requests[1]
        .messages
        .iter()
        .find_map(|message| message.as_assistant())
        .unwrap();
    assert_eq!(answer.provider_data, Some(signed));
}

#[tokio::test]
async fn a_model_that_repeats_a_call_has_to_answer() {
    let f = Fixture::new();
    f.session("one", "Keep the checkout on one screen");
    let model = Model::new("test", |request| match request.tools.is_empty() {
        true => say(&json!({ "candidates": [] })),
        false => call("read", json!({ "path": "missing.txt" })),
    });
    let twin = f.twin(&model).await;
    twin.train(from_flecten()).await.unwrap();
    assert_eq!(
        settled(&twin).await.training.state,
        TwinTrainingState::Ready
    );
    let requests = model.requests();
    assert!((3..12).contains(&requests.len()), "{}", requests.len());
    assert!(requests.last().unwrap().tool_choice.is_none());
}

#[tokio::test]
async fn a_later_request_without_a_bill_leaves_the_price_open() {
    let f = Fixture::new();
    f.session("one", "Keep the checkout on one screen");
    let turn = Mutex::new(0);
    let model = Model::new("test", move |_| {
        let mut turn = turn.lock().unwrap();
        *turn += 1;
        if *turn > 1 {
            return vec![Err(Error::internal("The connection broke."))];
        }
        let mut events = call("read", json!({ "path": "missing.txt" }));
        let response = ProviderResponse::parse(json!({
            "protocol": "openai-chat", "attemptId": "a1", "requested": true,
            "status": "complete", "outcome": "tool_use", "frames": 3, "invalidFrames": 0,
            "unsupportedFrames": 0, "textBytes": 0, "reasoningBytes": 0, "toolCalls": 1,
            "usage": "reported", "terminal": true, "durationMs": 1,
        }));
        events.insert(
            1,
            Ok(ModelEvent::Response {
                response: Box::new(response.unwrap()),
            }),
        );
        events
    });
    let twin = f.twin(&model).await;
    twin.train(from_flecten()).await.unwrap();
    let failed = settled(&twin).await.training;
    assert_eq!(failed.state, TwinTrainingState::Error);
    assert_eq!(failed.usage.missing_requests, Some(1));
    assert_eq!((failed.usage.input, failed.usage.cost_usd), (20.0, None));
}
