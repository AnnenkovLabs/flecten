//! What Twin learns while the user works, and what the user changes by hand.

use std::fs;

use fl_ports::Twin;
use fl_proto_services::twin::{TwinEpisode, TwinReaction, TwinTrainingState};
use fl_twin_data::{TWIN_MAX_PROFILE_ENTRIES, TwinStateStore, empty_twin_state};
use serde_json::{Value, json};

use crate::support::{Fixture, Model, first_text, from_flecten, lesson, say, settled, source_ids};

const WORDS: &str = "Опять пять шагов? Чекаут в один экран.";

fn episode(text: &str, work: Option<&str>) -> TwinEpisode {
    TwinEpisode {
        session_id: "live".to_owned(),
        text: text.to_owned(),
        before: work.map(str::to_owned),
        after: None,
        preceding_assistant: None,
        reference: None,
    }
}

fn learner() -> std::sync::Arc<Model> {
    Model::new("test", learn)
}

fn learn(request: &fl_events::provider::ModelRequest) -> fl_ports::testing::Turn {
    let id = &source_ids(request)[0];
    let quote = if first_text(request).contains(WORDS) {
        WORDS
    } else {
        "no"
    };
    say(&json!({ "candidates": [lesson(id, quote, "One screen")] }))
}

#[tokio::test]
async fn learns_from_words_that_answer_work() {
    let f = Fixture::new();
    let model = learner();
    let twin = f.twin(&model).await;
    assert!(
        twin.observe(episode(WORDS, None), None)
            .await
            .unwrap()
            .is_none()
    );
    twin.configure(json!({ "enabled": true })).await.unwrap();
    // Short words mean something only after work.
    assert!(
        twin.observe(episode("no", None), None)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(model.count(), 0);
    let short = twin
        .observe(episode("no", Some("- write five steps")), None)
        .await;
    assert_eq!(short.unwrap().unwrap().added.len(), 1);
    let learned = twin
        .observe(episode(WORDS, Some("- write a.ts")), None)
        .await;
    let learned = learned.unwrap().unwrap();
    assert_eq!(learned.usage.cost_usd, Some(0.01));
    assert_eq!(learned.added[0].evidence[0].reference, "session:live");
    // The same words after the same work teach nothing new.
    let again = twin
        .observe(episode(WORDS, Some("- write a.ts")), None)
        .await;
    assert!(again.unwrap().is_none());
    assert_eq!(twin.get().await.unwrap().entries.len(), 2);
    assert_eq!(model.count(), 2);
}

#[tokio::test]
async fn a_lesson_is_kept_when_an_import_starts_meanwhile() {
    let f = Fixture::new();
    f.session("one", "Decision number one");
    let mut turn = 0;
    let model = Model::gated(move |request| {
        turn += 1;
        if turn == 1 {
            learn(request)
        } else {
            say(&json!({ "candidates": [] }))
        }
    });
    let twin = f.twin(&model).await;
    twin.configure(json!({ "enabled": true })).await.unwrap();
    let lesson = tokio::spawn(twin.observe(episode(WORDS, Some("- write a.ts")), None));
    model.reached(1).await;
    twin.train(from_flecten()).await.unwrap();
    model.reached(2).await;
    model.open(2);
    let lesson = lesson.await.unwrap().unwrap().unwrap();
    assert_eq!((lesson.added.len(), lesson.usage.input), (1, 20.0));
    assert_eq!(settled(&twin).await.entries.len(), 1);
}

#[tokio::test]
async fn a_lesson_that_does_not_fit_waits_for_review() {
    let f = Fixture::new();
    let model = learner();
    let twin = f.twin(&model).await;
    let teach = |index: usize| json!({ "summary": "Rule", "content": format!("Rule {index}"), "appliesWhen": "Always" });
    let full = twin.teach(teach(0)).await.unwrap().entries.remove(0);
    let mut state = empty_twin_state();
    state.enabled = true;
    state.entries = (1..TWIN_MAX_PROFILE_ENTRIES)
        .map(|index| {
            let mut entry = full.clone();
            entry.candidate.id = format!("rule-{index}");
            entry
        })
        .collect();
    let store = TwinStateStore::new(&f.cwd, Some(&f.home));
    let saved = store
        .save(empty_twin_state(), state, fl_base::Abort::new())
        .await;
    assert_eq!(saved.unwrap().entries.len(), TWIN_MAX_PROFILE_ENTRIES);
    twin.dispose().await;

    let twin = f.twin(&model).await;
    let learned = twin
        .observe(episode(WORDS, Some("- write a.ts")), None)
        .await;
    assert!(learned.unwrap().unwrap().added.is_empty());
    let waiting = twin.get().await.unwrap().candidates;
    assert_eq!(waiting.len(), 1);
    let review = |action: &str| json!({ "candidateId": waiting[0].id, "action": action });
    let refused = twin.review(review("accept")).await.unwrap_err();
    assert_eq!(
        refused.message,
        "Twin profile is full. Forget an obsolete trait before adding another."
    );
    twin.forget(json!({ "id": "rule-1", "expectedRevision": 1 }))
        .await
        .unwrap();
    let mut accept = review("accept");
    accept["edits"] = json!({ "summary": "Mine", "content": "One screen", "appliesWhen": "Checkout", "strength": 3 });
    let accepted = twin.review(accept).await.unwrap();
    assert!(accepted.candidates.is_empty());
    let entry = &accepted.entries.last().unwrap().candidate;
    assert_eq!((entry.summary.as_str(), entry.strength), ("Mine", 3));
    assert!(
        twin.review(review("reject"))
            .await
            .unwrap_err()
            .message
            .contains("no longer exists")
    );
}

#[tokio::test]
async fn edits_check_the_revision_and_credentials() {
    let f = Fixture::new();
    let twin = f.twin(&learner()).await;
    let taught = json!({
        "summary": "No wall", "content": "Allow guests.", "appliesWhen": "Checkout",
        "reaction": "delight", "strength": 3, "voice": "Вот так", "path": "checkout.svelte",
    });
    let entry = twin.teach(taught.clone()).await.unwrap().entries.remove(0);
    assert_eq!(entry.candidate.reaction, TwinReaction::Delight);
    // The same rule again is still one rule.
    assert_eq!(twin.teach(taught.clone()).await.unwrap().entries.len(), 1);
    let id = &entry.candidate.id;
    let edits = |voice: &str| {
        json!({
            "summary": "No wall", "content": "Allow guests.", "appliesWhen": "Checkout",
            "reaction": "like", "strength": 1, "voice": voice,
        })
    };
    let update = |revision: u64, voice: &str| {
        twin.update(json!({ "id": id, "expectedRevision": revision, "edits": edits(voice) }))
    };
    let conflict = update(99, "").await.unwrap_err();
    assert_eq!(
        conflict.message,
        "Twin revision conflict. Reload before editing this trait."
    );
    let leak = update(1, "token=abcdefghijklmnopqrstu").await.unwrap_err();
    assert_eq!(leak.message, "Remove credentials before saving a trait.");
    let edited = update(1, "").await.unwrap().entries.remove(0);
    assert_eq!((edited.revision, edited.candidate.strength), (2, 1));
    let mut leak = taught;
    leak["content"] = "token=abcdefghijklmnopqrstu".into();
    assert!(
        twin.teach(leak)
            .await
            .unwrap_err()
            .message
            .contains("credentials")
    );
    let stale = twin
        .forget(json!({ "id": id, "expectedRevision": 1 }))
        .await;
    assert!(stale.unwrap_err().message.contains("revision conflict"));
    let empty = twin
        .forget(json!({ "id": id, "expectedRevision": 2 }))
        .await
        .unwrap();
    assert!(empty.entries.is_empty());
}

#[tokio::test]
async fn the_model_and_the_sources_are_settings() {
    let f = Fixture::new();
    let mut options = f.options(&learner());
    options.validate_choice = std::sync::Arc::new(|choice| match choice.model.as_str() {
        "gone" => Err(fl_base::Error::invalid("Unknown model")),
        _ => Ok(()),
    });
    let twin = fl_twin_agent::ProjectTwin::open(options).await;
    let choice = |model: &str| json!({ "trainingModel": { "provider": "test", "model": model } });
    assert!(twin.configure(choice("gone")).await.is_err());
    let set = twin.configure(choice("other")).await.unwrap();
    assert_eq!(set.training_model.unwrap().model, "other");
    let picked = json!({ "sourceIds": ["claude", "claude", "flecten"], "trainingModel": null });
    let cleared = twin.configure(picked).await.unwrap();
    assert!(cleared.training_model.is_none());
    let selected = cleared.sources.iter().filter(|source| source.selected);
    assert_eq!(selected.count(), 2);
}

#[tokio::test]
async fn a_broken_state_is_shown_and_never_replaced() {
    let f = Fixture::new();
    let path = f.cwd.join(".flecten/twin.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    // The reason names every unknown key, which can be longer than the window accepts.
    let broken = json!({ "version": 3, "x".repeat(5000): true }).to_string();
    fs::write(&path, &broken).unwrap();
    let twin = f.twin(&learner()).await;
    let shown = twin.get().await.unwrap();
    assert!(!shown.enabled);
    assert_eq!(shown.training.state, TwinTrainingState::Error);
    assert!(
        shown
            .training
            .message
            .starts_with("Twin state is unavailable")
    );
    assert!(shown.training.message.len() <= 2000);
    let refused = twin
        .configure(json!({ "enabled": true }))
        .await
        .unwrap_err();
    assert!(refused.message.contains("the original file was preserved"));
    assert!(twin.train(from_flecten()).await.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), broken);
}

#[tokio::test]
async fn cases_of_another_project_appear_without_a_restart() {
    let f = Fixture::new();
    let twin = f.twin(&learner()).await;
    let mut elsewhere = f.options(&learner());
    let other_cwd = fl_base::testing::temp_dir();
    elsewhere.cwd = other_cwd.to_path_buf();
    let other = fl_twin_agent::ProjectTwin::open(elsewhere).await;
    let rule: Value = json!({ "summary": "Rule", "content": "Be brief", "appliesWhen": "Always" });
    other.teach(rule).await.unwrap();
    assert_eq!(twin.get().await.unwrap().entries.len(), 1);
}
