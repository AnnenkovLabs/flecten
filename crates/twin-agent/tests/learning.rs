//! Imports from the histories of the user.

use std::fs;
use std::sync::{Arc, Mutex};

use fl_base::Error;
use fl_ports::testing::Turn;
use fl_proto_services::twin::{TwinSourceId, TwinSourceStatus, TwinTrainingState};
use fl_twin_agent::ProjectTwin;
use serde_json::{Value, json};

use crate::support::{
    Fixture, Model, eventually, first_text, from_flecten, lesson, say, settled, source_ids,
};

const QUOTE: &str = "Опять пять шагов? Чекаут в один экран, без регистрации.";

/// Learns one lesson from the first message of every request.
fn learner() -> impl FnMut(&fl_events::provider::ModelRequest) -> Turn + Send {
    |request| {
        let id = &source_ids(request)[0];
        say(
            &json!({ "candidates": [lesson(id, QUOTE, "One screen"), lesson(id, QUOTE, "One screen")] }),
        )
    }
}

fn nothing(_: &fl_events::provider::ModelRequest) -> Turn {
    say(&json!({ "candidates": [] }))
}

#[tokio::test]
async fn learns_a_reaction_once_with_the_work_before_it() {
    let f = Fixture::new();
    f.session("one", QUOTE);
    let model = Model::new("test", learner());
    let twin = f.twin(&model).await;
    let scanned = twin.scan().await.unwrap();
    let flecten = |id| scanned.sources.iter().find(move |source| source.id == id);
    let source = flecten(TwinSourceId::Flecten).unwrap();
    assert_eq!(
        (source.sessions, source.status),
        (1, TwinSourceStatus::Ready)
    );
    let idle = &scanned.training;
    assert_eq!(
        (idle.state, idle.model.as_str()),
        (TwinTrainingState::Idle, "test")
    );

    let started = twin.train(from_flecten()).await.unwrap();
    let state = started.training.state;
    assert!(matches!(
        state,
        TwinTrainingState::Reading | TwinTrainingState::Learning
    ));
    let trained = settled(&twin).await;
    assert_eq!(trained.training.state, TwinTrainingState::Ready);
    assert_eq!(
        (trained.training.sessions, trained.training.messages),
        (1, 1)
    );
    assert_eq!(trained.training.usage.cost_usd, Some(0.01));
    assert!(trained.enabled, "the first case switches Twin on");
    // The model proposed it twice.
    assert_eq!(trained.entries.len(), 1);
    let evidence = &trained.entries[0].candidate.evidence[0];
    assert_eq!(
        evidence.preceding_assistant.as_deref(),
        Some("I built five steps.")
    );
    let request = first_text(&model.requests()[0]);
    assert!(request.contains("## What I was told before I wrote"));

    // Known messages cost nothing, also after a restart.
    twin.train(from_flecten()).await.unwrap();
    let again = settled(&twin).await.training;
    assert_eq!(
        again.message,
        "No new supported user messages were found. No model request was made."
    );
    twin.dispose().await;
    let reopened = f.twin(&model).await;
    assert_eq!(reopened.get().await.unwrap().entries.len(), 1);
    reopened.train(from_flecten()).await.unwrap();
    settled(&reopened).await;
    assert_eq!(model.count(), 1);
}

#[tokio::test]
async fn reads_every_message_in_batches() {
    let f = Fixture::new();
    for index in 0..125 {
        f.session(&format!("s-{index}"), &format!("Decision number {index}"));
    }
    let model = Model::new("test", nothing);
    let twin = f.twin(&model).await;
    twin.train(from_flecten()).await.unwrap();
    let first = settled(&twin).await.training;
    assert_eq!((first.messages, model.count()), (125, 2));
    let usage = first.usage;
    assert_eq!((usage.input, usage.cost_usd), (40.0, Some(0.02)));
    twin.train(from_flecten()).await.unwrap();
    assert_eq!(settled(&twin).await.training.messages, 0);
    assert_eq!(model.count(), 2);
}

#[tokio::test]
async fn a_batch_that_fails_is_read_again_later() {
    let f = Fixture::new();
    for index in 0..125 {
        f.session(&format!("s-{index}"), &format!("Decision number {index}"));
    }
    let mut turn = 0;
    let model = Model::new("test", move |request| {
        turn += 1;
        if turn <= 2 {
            vec![crate::support::usage(20, 10)]
        } else {
            nothing(request)
        }
    });
    let twin = f.twin(&model).await;
    twin.train(from_flecten()).await.unwrap();
    let failed = settled(&twin).await.training;
    // Nothing was learned, so it must not look finished; both requests are paid for.
    assert_eq!(failed.state, TwinTrainingState::Error);
    assert_eq!(
        failed.message,
        "Twin response was incomplete. No candidates were saved."
    );
    assert_eq!(failed.usage.input, 40.0);
    twin.train(from_flecten()).await.unwrap();
    let retried = settled(&twin).await.training;
    assert_eq!(
        (retried.state, retried.messages),
        (TwinTrainingState::Ready, 125)
    );
}

#[tokio::test]
async fn a_case_forgotten_during_an_import_stays_forgotten() {
    let f = Fixture::new();
    for index in 0..125 {
        f.session(&format!("s-{index}"), &format!("{QUOTE} {index}"));
    }
    let mut turn = 0;
    let model = Model::gated(move |request| {
        turn += 1;
        if turn == 1 {
            learner()(request)
        } else {
            nothing(request)
        }
    });
    let twin = f.twin(&model).await;
    twin.train(from_flecten()).await.unwrap();
    model.open(1);
    model.reached(2).await;
    let entry = twin.get().await.unwrap().entries.remove(0);
    let input = json!({ "id": entry.candidate.id, "expectedRevision": 1 });
    twin.forget(input).await.unwrap();
    model.open(1);
    let done = settled(&twin).await;
    assert_eq!(done.training.state, TwinTrainingState::Ready);
    assert!(done.entries.is_empty());
}

#[tokio::test]
async fn a_missing_model_does_not_lock_the_import() {
    let f = Fixture::new();
    f.session("one", QUOTE);
    let model = Model::new("test", learner());
    let is_missing = Arc::new(Mutex::new(true));
    let mut options = f.options(&model);
    let (target, missing) = (model.target(), is_missing.clone());
    options.target = Arc::new(move |_| match *missing.lock().unwrap() {
        true => Err(Error::invalid("Choose a provider before learning.")),
        false => Ok(target.clone()),
    });
    let twin = ProjectTwin::open(options).await;
    let error = twin.train(from_flecten()).await.unwrap_err();
    assert!(error.message.contains("Choose a provider"));
    assert_eq!(settled(&twin).await.training.state, TwinTrainingState::Idle);
    *is_missing.lock().unwrap() = false;
    twin.train(from_flecten()).await.unwrap();
    assert_eq!(
        settled(&twin).await.training.state,
        TwinTrainingState::Ready
    );
}

#[tokio::test]
async fn a_failed_save_publishes_nothing_and_keeps_the_cost() {
    let f = Fixture::new();
    f.session("one", QUOTE);
    let model = Model::gated(learner());
    let twin = f.twin(&model).await;
    twin.train(from_flecten()).await.unwrap();
    model.reached(1).await;
    let path = f.cwd.join(".flecten/twin.json");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    model.open(2);
    let failed = settled(&twin).await;
    assert_eq!(failed.training.state, TwinTrainingState::Error);
    assert!(
        failed
            .training
            .message
            .contains("Training status could not be saved: ")
    );
    assert!(failed.entries.is_empty());
    assert_eq!(failed.training.usage.cost_usd, Some(0.01));
    fs::remove_dir(&path).unwrap();
    twin.train(from_flecten()).await.unwrap();
    let retried = settled(&twin).await;
    assert_eq!((retried.training.messages, retried.entries.len()), (1, 1));
}

#[tokio::test]
async fn cancel_stops_the_request_and_the_import_can_run_again() {
    let f = Fixture::new();
    f.session("one", QUOTE);
    let model = Model::gated(learner());
    let twin = f.twin(&model).await;
    let old = json!({ "summary": "Old", "content": "Plain labels.", "appliesWhen": "Writing UI" });
    twin.teach(old).await.unwrap();
    twin.train(from_flecten()).await.unwrap();
    model.reached(1).await;
    // The usage arrives before the answer waits at the gate.
    eventually(|| model.count() == 1).await;
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let running = twin.get().await.unwrap().training;
    let samples = running.samples.unwrap();
    assert_eq!(samples[0].quote, QUOTE);
    let trace = running.trace.unwrap();
    assert_eq!(trace[0].label, "Sources loaded");
    assert_eq!(trace[0].detail.as_deref(), Some("1 sessions · 1 messages"));
    let busy = twin.train(from_flecten()).await.unwrap_err();
    assert!(busy.message.contains("already learning"));
    let busy = twin.scan().await.unwrap_err();
    assert!(busy.message.contains("finish or cancel"));

    let disabled = twin.configure(json!({ "enabled": false })).await.unwrap();
    assert!(!disabled.enabled);
    let training = &disabled.training;
    assert_eq!(training.state, TwinTrainingState::Cancelled);
    assert_eq!(training.message, "Twin disabled by the user.");
    assert_eq!(training.usage.input, 20.0);
    assert!(training.samples.is_none() && training.trace.is_none());
    let saved: Value =
        serde_json::from_slice(&fs::read(f.cwd.join(".flecten/twin.json")).unwrap()).unwrap();
    assert!(saved["training"].get("samples").is_none());

    model.open(1);
    twin.train(from_flecten()).await.unwrap();
    let retried = settled(&twin).await;
    assert_eq!((retried.training.messages, retried.entries.len()), (1, 2));
}

#[tokio::test]
async fn a_made_up_quote_saves_nothing() {
    let f = Fixture::new();
    f.session("one", QUOTE);
    let model = Model::new("test", |request| {
        let id = &source_ids(request)[0];
        say(&json!({ "candidates": [lesson(id, "Invented", "Invented")] }))
    });
    let twin = f.twin(&model).await;
    twin.train(from_flecten()).await.unwrap();
    let failed = settled(&twin).await;
    assert_eq!(failed.training.state, TwinTrainingState::Error);
    assert!(failed.training.message.contains("quote"));
    assert!(failed.entries.is_empty() && !failed.enabled);
    assert!(
        twin.train(json!({ "sourceIds": ["unknown"] }))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn dispose_waits_for_the_end_of_an_import() {
    let f = Fixture::new();
    f.session("one", QUOTE);
    let model = Model::gated(learner());
    let twin = f.twin(&model).await;
    twin.train(from_flecten()).await.unwrap();
    model.reached(1).await;
    twin.dispose().await;
    let ended = twin.get().await.unwrap();
    assert_eq!(ended.training.state, TwinTrainingState::Cancelled);
}
