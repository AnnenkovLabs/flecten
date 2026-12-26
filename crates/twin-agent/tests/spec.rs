//! What an import shows while it runs and what it leaves behind.

use std::fs;

use fl_base::Abort;
use fl_ports::Twin;
use fl_proto_services::twin::{TwinDelegateInput, TwinPhase, TwinTrainingState};
use serde_json::json;

use crate::support::{Fixture, Model, decision, eventually, first_text, say};

#[tokio::test]
async fn an_import_shows_a_bounded_preview_and_stores_none_of_it() {
    let f = Fixture::new();
    f.session("long", &"Keep this exact reaction. ".repeat(180));
    for index in 0..17 {
        f.session(
            &format!("s-{index}"),
            &format!("Real user decision {index}."),
        );
    }
    let model = Model::gated(|_| say(&json!({ "candidates": [] })));
    let twin = f.twin(&model).await;
    twin.train(json!({ "sourceIds": ["flecten"] }))
        .await
        .unwrap();
    model.reached(1).await;
    eventually(|| model.count() == 1).await;
    let running = twin.get().await.unwrap().training;
    assert_eq!(running.messages, 18);
    let samples = running.samples.unwrap();
    assert_eq!(samples.len(), 16);
    assert!(samples.iter().all(|sample| sample.quote.len() <= 4000));
    twin.cancel().await.unwrap();
    let saved = fs::read_to_string(f.cwd.join(".flecten/twin.json")).unwrap();
    assert!(!saved.contains("\"samples\""));
    twin.dispose().await;
}

#[tokio::test]
async fn an_import_cut_off_by_a_crash_reopens_as_cancelled() {
    let f = Fixture::new();
    let model = Model::new("test", |_| decision("Ok."));
    let twin = f.twin(&model).await;
    twin.configure(json!({ "enabled": true })).await.unwrap();
    twin.dispose().await;
    let path = f.cwd.join(".flecten/twin.json");
    let mut state: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    state["training"]["state"] = "learning".into();
    fs::write(&path, state.to_string()).unwrap();
    let training = f.twin(&model).await.get().await.unwrap().training;
    assert_eq!(training.state, TwinTrainingState::Cancelled);
    assert!(training.message.contains("interrupted"));
}

#[tokio::test]
async fn a_message_past_every_limit_still_reaches_twin() {
    let f = Fixture::new();
    let model = Model::new("test", |_| decision("Ok."));
    let twin = f.twin(&model).await;
    twin.configure(json!({ "enabled": true })).await.unwrap();
    let long = format!("{} the end", "x".repeat(15_990));
    let input = TwinDelegateInput {
        phase: TwinPhase::Final,
        user_messages: vec![long.clone(), "short".to_owned()],
        task: long,
        directive: String::new(),
        result: None,
        chat_id: None,
        since: None,
        areas: None,
    };
    twin.delegate(input, Abort::new()).await.unwrap();
    assert!(first_text(&model.requests()[0]).contains("short"));
    twin.dispose().await;
}
