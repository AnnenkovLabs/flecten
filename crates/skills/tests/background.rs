use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_base::{Abort, BoxFuture, Error, Result, codes};
use fl_events::event::{EventKind, SessionStarted};
use fl_events::provider::ModelRequest;
use fl_events::usage::Usage;
use fl_events::{Event, Message, UserMessage};
use fl_ports::testing::{ScriptedProvider, text_turn};
use fl_ports::{
    ModelProvider, ModelStream, OnRateLimit, SavedSkillCards, SkillCardStorage, SkillSessionPort,
};
use fl_proto::model_choice::ModelChoice;
use fl_proto::skills::{SkillCard, SkillCardsState};
use fl_skills::{
    CardTarget, CardsDeps, ScoutDeps, Skill, SkillActivations, SkillCards, SkillModel, SkillScout,
};
use futures_util::{StreamExt, stream};
use serde_json::json;

use crate::{project_skills, write_skill};

fn model(provider: Arc<ScriptedProvider>) -> SkillModel {
    SkillModel {
        provider,
        provider_id: "scripted".into(),
        model: "scripted-model".into(),
        reasoning: None,
        variant: None,
        max_output_tokens: 1000,
        price: None,
    }
}

struct Deps {
    skills: Arc<Vec<Skill>>,
    provider: Arc<ScriptedProvider>,
}

impl ScoutDeps for Deps {
    fn enabled(&self) -> bool {
        true
    }
    fn skills(&self) -> Arc<Vec<Skill>> {
        self.skills.clone()
    }
    fn cards<'a>(&'a self, _: &'a [Skill]) -> BoxFuture<'a, HashMap<String, SkillCard>> {
        Box::pin(async { HashMap::new() })
    }
    fn target(&self, _: &str) -> Option<SkillModel> {
        Some(model(self.provider.clone()))
    }
    fn permitted(&self, _: &Skill, _: &str) -> bool {
        true
    }
    fn events<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<Event>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn account(&self, _: &str, _: &SkillModel, _: Usage, _: f64) {}
    fn secrets(&self) -> Vec<String> {
        Vec::new()
    }
}

#[tokio::test]
async fn delivers_a_chosen_skill_and_restores_it_after_compaction() {
    let cwd = temp_dir();
    write_skill(&cwd, "deploy", "", "Deploy body.");
    let answer = json!({ "candidates": [
        { "skill": "deploy", "reason": "needs deploy", "apply": true },
        { "skill": "unknown", "reason": "x", "apply": true },
    ] });
    let provider =
        ScriptedProvider::new(vec![text_turn("not json"), text_turn(&answer.to_string())]);
    let deps = Deps {
        skills: project_skills(&cwd).await,
        provider: provider.clone(),
    };
    let scout = SkillScout::new(Arc::new(deps), SkillActivations::default());
    let started = SessionStarted {
        prompt: "ship it".into(),
        ..SessionStarted::default()
    };
    scout.note(&Event::new(
        "s",
        EventKind::SessionStarted(Box::new(started)),
    ));

    let mut delivery = None;
    for _ in 0..400 {
        delivery = scout.before_turn("s", &[], 2000).await.expect("delivery");
        if delivery.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let delivery = delivery.expect("chosen");
    assert!(delivery.text.contains("Deploy body.") && delivery.text.contains("needs deploy"));
    assert_eq!(provider.requests().len(), 2);
    assert!(provider.requests()[0].system.contains("### `deploy`"));

    let message = UserMessage {
        content: delivery.text.clone(),
        skill_references: Some(delivery.references),
        ..UserMessage::default()
    };
    let history = [Message::from(message)];
    let kept = scout.before_turn("s", &history, 2000).await.expect("turn");
    assert!(kept.is_none());
    let restored = scout.before_turn("s", &[], 2000).await.expect("turn");
    assert!(restored.expect("restored").text.contains("Deploy body."));
    scout.dispose().await;
}

#[derive(Default)]
struct MemoryCards(Arc<Mutex<SavedSkillCards>>);

impl SkillCardStorage for MemoryCards {
    fn read(&self) -> BoxFuture<'static, Result<SavedSkillCards>> {
        let saved = self.0.lock().expect("lock").clone();
        Box::pin(async move { Ok(saved) })
    }
    fn save_model(&self, model: ModelChoice) -> BoxFuture<'static, Result<()>> {
        self.0.lock().expect("lock").model = Some(model);
        Box::pin(async { Ok(()) })
    }
    fn save_card(&self, revision: &str, card: SkillCard) -> BoxFuture<'static, Result<()>> {
        let mut saved = self.0.lock().expect("lock");
        saved.cards.insert(revision.to_owned(), card);
        Box::pin(async { Ok(()) })
    }
}

impl CardsDeps for Deps {
    fn enabled(&self) -> bool {
        true
    }
    fn skills(&self) -> Arc<Vec<Skill>> {
        self.skills.clone()
    }
    fn target(&self, _: &ModelChoice) -> Result<CardTarget> {
        Ok(model(self.provider.clone()))
    }
}

#[tokio::test]
async fn writes_cards_and_reports_the_ones_that_fail() {
    let cwd = temp_dir();
    write_skill(&cwd, "alpha", "", "Alpha");
    write_skill(&cwd, "beta", "", "Beta");
    let card = json!({
        "situations": ["s"], "changes": "c", "notFor": [], "when": "Use when needed.",
        "closest": [{ "skill": "beta", "difference": "d" }, { "skill": "ghost", "difference": "d" }],
    });
    let provider = ScriptedProvider::new(vec![
        text_turn(&card.to_string()),
        text_turn("not json"),
        text_turn("still not"),
    ]);
    let deps = Deps {
        skills: project_skills(&cwd).await,
        provider,
    };
    let cards = SkillCards::new(Arc::new(deps), Arc::new(MemoryCards::default()));
    let choice = json!({ "provider": "scripted", "model": "scripted-model" });
    cards.write(choice, false).await.expect("start");
    let mut snapshot = cards.snapshot().await.expect("snapshot");
    for _ in 0..400 {
        if snapshot.state != SkillCardsState::Writing {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
        snapshot = cards.snapshot().await.expect("snapshot");
    }
    assert_eq!(snapshot.state, SkillCardsState::Error);
    assert_eq!(snapshot.progress.done, 1);
    assert_eq!((snapshot.ready.len(), snapshot.failed.len()), (1, 1));
    assert!(
        snapshot.ready[0]
            .card
            .closest
            .iter()
            .all(|c| c.skill != "ghost")
    );
    // An edited skill needs a new card.
    let written = snapshot.ready[0].name.clone();
    write_skill(&cwd, &written, "", "Edited");
    let edited = cards.snapshot().await.expect("snapshot");
    assert!(edited.ready.is_empty() && edited.missing.contains(&written));
    cards.dispose().await;
}

/// Answers slowly at first and refuses one request for a moment; notes when each request came.
struct Busy {
    script: Arc<ScriptedProvider>,
    asked: AtomicUsize,
    answering: Arc<AtomicBool>,
    warm: Arc<Mutex<Vec<bool>>>,
}

impl ModelProvider for Busy {
    fn id(&self) -> &str {
        self.script.id()
    }

    fn model(&self) -> &str {
        self.script.model()
    }

    fn stream(
        &self,
        request: ModelRequest,
        signal: Abort,
        limit: Option<OnRateLimit>,
    ) -> ModelStream {
        let number = self.asked.fetch_add(1, SeqCst);
        self.warm.lock().unwrap().push(self.answering.load(SeqCst));
        if number == 1 {
            let error = Error::new(codes::PROVIDER_LIMIT, "slow down").with_status(429);
            return stream::iter([Err(error)]).boxed();
        }
        let answering = Arc::clone(&self.answering);
        let events = self.script.stream(request, signal, limit);
        let slow = async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            answering.store(true, SeqCst);
            events
        };
        stream::once(slow).flatten().boxed()
    }
}

struct BusyDeps(Arc<Vec<Skill>>, Arc<Busy>);

impl CardsDeps for BusyDeps {
    fn enabled(&self) -> bool {
        true
    }
    fn skills(&self) -> Arc<Vec<Skill>> {
        self.0.clone()
    }
    fn target(&self, _: &ModelChoice) -> Result<CardTarget> {
        Ok(CardTarget {
            provider: self.1.clone(),
            ..model(self.1.script.clone())
        })
    }
}

#[tokio::test]
async fn other_cards_wait_for_the_first_answer_and_a_request_limit_is_waited_out() {
    let cwd = temp_dir();
    write_skill(&cwd, "alpha", "", "Alpha");
    write_skill(&cwd, "beta", "", "Beta");
    let card = json!({ "situations": ["s"], "changes": "c", "notFor": [], "closest": [],
        "when": "Use when needed." })
    .to_string();
    let warm = Arc::<Mutex<Vec<bool>>>::default();
    let busy = Arc::new(Busy {
        script: ScriptedProvider::new(vec![text_turn(&card), text_turn(&card)]),
        asked: AtomicUsize::new(0),
        answering: Arc::default(),
        warm: warm.clone(),
    });
    let deps = BusyDeps(project_skills(&cwd).await, busy);
    let cards = SkillCards::new(Arc::new(deps), Arc::new(MemoryCards::default()));
    let choice = json!({ "provider": "scripted", "model": "scripted-model" });
    cards.write(choice, false).await.expect("start");
    let mut snapshot = cards.snapshot().await.expect("snapshot");
    for _ in 0..800 {
        if snapshot.state != SkillCardsState::Writing {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        snapshot = cards.snapshot().await.expect("snapshot");
    }
    assert_eq!(
        snapshot.state,
        SkillCardsState::Idle,
        "{:?}",
        snapshot.failed
    );
    assert_eq!(snapshot.ready.len(), 2);
    assert_eq!(*warm.lock().unwrap(), [false, true, true]);
    cards.dispose().await;
}
