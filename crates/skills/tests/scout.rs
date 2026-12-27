//! When a choice of skills is made, for whom, and what reaches the agent.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::{TempDir, temp_dir};
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_events::usage::Usage;
use fl_events::{Event, Message, ToolMessage};
use fl_ports::testing::{ScriptedProvider, text_turn, tool_context};
use fl_ports::{ModelProvider, ModelStream, OnRateLimit, SkillDelivery, SkillSessionPort};
use fl_proto::skills::SkillCard;
use fl_skills::{ScoutDeps, Skill, SkillActivations, SkillModel, SkillScout, create_skill_tool};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};

use crate::{project_skills, write_skill};

/// Never answers its first request, and says when that one is stopped.
struct Model {
    script: Arc<ScriptedProvider>,
    hangs: AtomicBool,
    stopped: Arc<AtomicBool>,
}

impl ModelProvider for Model {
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
        if !self.hangs.swap(false, SeqCst) {
            return self.script.stream(request, signal, limit);
        }
        let stopped = Arc::clone(&self.stopped);
        let wait = async move {
            let error: Error = signal.cancelled().await;
            stopped.store(true, SeqCst);
            Err::<ModelEvent, _>(error)
        };
        stream::once(wait).boxed()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Setting {
    Usual,
    Disabled,
    NeedsApproval,
    FirstHangs,
}

struct Deps {
    setting: Setting,
    skills: Arc<Vec<Skill>>,
    model: Arc<Model>,
    charged: Arc<Mutex<Vec<String>>>,
}

impl ScoutDeps for Deps {
    fn enabled(&self) -> bool {
        self.setting != Setting::Disabled
    }
    fn skills(&self) -> Arc<Vec<Skill>> {
        self.skills.clone()
    }
    fn cards<'a>(&'a self, _: &'a [Skill]) -> BoxFuture<'a, HashMap<String, SkillCard>> {
        let card = json!({ "situations": ["выкатить релиз"], "changes": "Adds a canary.",
            "notFor": [], "closest": [] });
        let card = serde_json::from_value(card).expect("a card");
        Box::pin(async { HashMap::from([("deploy".to_owned(), card)]) })
    }
    fn target(&self, _: &str) -> Option<SkillModel> {
        Some(SkillModel {
            provider: self.model.clone(),
            provider_id: "scripted".into(),
            model: "scripted-model".into(),
            reasoning: None,
            variant: None,
            max_output_tokens: 4000,
            price: None,
        })
    }
    fn permitted(&self, _: &Skill, _: &str) -> bool {
        self.setting != Setting::NeedsApproval
    }
    fn events<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<Event>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn account(&self, session_id: &str, _: &SkillModel, _: Usage, _: f64) {
        self.charged
            .lock()
            .expect("lock")
            .push(session_id.to_owned());
    }
    fn secrets(&self) -> Vec<String> {
        Vec::new()
    }
}

struct Fixture {
    scout: SkillScout,
    model: Arc<Model>,
    charged: Arc<Mutex<Vec<String>>>,
    activations: SkillActivations,
    _dir: TempDir,
}

impl Fixture {
    async fn new(setting: Setting, answers: &[&str]) -> Self {
        let dir = temp_dir();
        write_skill(&dir, "deploy", "", "Deploy body.");
        write_skill(&dir, "tests", "", "Tests body.");
        write_skill(&dir, "huge", "", &"word ".repeat(20_000));
        let model = Arc::new(Model {
            script: ScriptedProvider::new(answers.iter().map(|answer| text_turn(answer)).collect()),
            hangs: AtomicBool::new(setting == Setting::FirstHangs),
            stopped: Arc::default(),
        });
        let charged = Arc::<Mutex<Vec<String>>>::default();
        let deps = Deps {
            setting,
            skills: project_skills(&dir).await,
            model: Arc::clone(&model),
            charged: Arc::clone(&charged),
        };
        let activations = SkillActivations::default();
        let scout = SkillScout::new(Arc::new(deps), activations.clone());
        Self {
            scout,
            model,
            charged,
            activations,
            _dir: dir,
        }
    }

    fn message(&self, prompt: &str, more: Value) {
        let mut event = json!({ "type": "session.started", "sessionId": "s", "provider": "p",
            "model": "m", "prompt": prompt });
        event
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        self.scout
            .note(&serde_json::from_value(event).expect("an event"));
    }

    async fn turn(&self, id: &str) -> Option<SkillDelivery> {
        self.scout.before_turn(id, &[], 2000).await.expect("a turn")
    }

    async fn delivered(&self, id: &str) -> SkillDelivery {
        for _ in 0..400 {
            if let Some(delivery) = self.turn(id).await {
                return delivery;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("nothing was chosen");
    }

    fn asked(&self) -> Vec<ModelRequest> {
        self.model.script.requests()
    }
}

fn names(delivery: &SkillDelivery) -> Vec<&str> {
    delivery
        .references
        .iter()
        .map(|reference| reference.name.as_str())
        .collect()
}

fn pick(names: &[&str]) -> String {
    let one =
        |name: &&str| json!({ "skill": name, "reason": format!("needs {name}"), "apply": true });
    json!({ "candidates": names.iter().map(one).collect::<Vec<_>>() }).to_string()
}

#[tokio::test]
async fn a_skill_that_does_not_fit_is_named_instead_of_being_cut() {
    let f = Fixture::new(Setting::Usual, &[&pick(&["huge", "tests"])]).await;
    f.message("test it", json!({}));
    let delivery = f.delivered("s").await;
    assert_eq!(names(&delivery), ["tests"]);
    assert!(delivery.text.contains("- `huge`: needs huge") && !delivery.text.contains("word word"));
    let asked = &f.asked()[0];
    assert!(asked.system.contains("выкатить релиз") && asked.tools.is_empty());
    assert!(asked.tool_choice.is_none());
    assert_eq!(*f.charged.lock().unwrap(), ["s"]);
    f.scout.dispose().await;
}

#[tokio::test]
async fn a_newer_message_replaces_the_choice_and_sees_what_was_said() {
    let f = Fixture::new(Setting::FirstHangs, &[&pick(&["tests"])]).await;
    f.message("deploy the service", json!({ "role": "talker" }));
    for _ in 0..400 {
        if !f.model.hangs.load(SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let said = json!({ "type": "message.finished", "sessionId": "s",
        "text": "Should I write tests first?", "reasoning": "", "toolCalls": [] });
    f.scout.note(&serde_json::from_value(said).unwrap());
    f.message("yes", json!({ "role": "talker" }));
    // The task goes to the Worker, so the skill does too.
    assert_eq!(names(&f.delivered("s_worker").await), ["tests"]);
    assert!(f.model.stopped.load(SeqCst));
    let situation = f.asked()[0].messages[0].content().to_owned();
    for text in ["deploy the service", "Should I write tests first?", "yes"] {
        assert!(situation.contains(text), "{situation}");
    }
    assert!(f.turn("s").await.is_none());
    f.scout.dispose().await;
}

#[tokio::test]
async fn nothing_is_chosen_without_a_message_a_permission_or_an_answer() {
    let answer = pick(&["tests"]);
    let cases = [
        (Setting::Usual, json!({ "internal": true }), 0),
        (Setting::Usual, json!({ "continuation": true }), 0),
        (Setting::Disabled, json!({}), 0),
        (Setting::NeedsApproval, json!({}), 0),
        // One answer is repaired, a second one is not.
        (Setting::Usual, json!({}), 2),
    ];
    for (setting, more, requests) in cases {
        let bad = ["not json", "still not json", &answer];
        let f = Fixture::new(setting, if requests == 0 { &bad[2..] } else { &bad }).await;
        f.message("test it", more.clone());
        for _ in 0..400 {
            if f.asked().len() >= requests {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(f.turn("s").await.is_none(), "{more}");
        assert_eq!(f.asked().len(), requests, "{more}");
        f.scout.dispose().await;
    }
}

#[tokio::test]
async fn a_chosen_skill_is_delivered_once_and_again_only_when_its_message_is_gone() {
    // The first answer is broken and gets repaired.
    let f = Fixture::new(Setting::Usual, &["not json", &pick(&["deploy", "unknown"])]).await;
    f.message("ship it", json!({}));
    let delivery = f.delivered("s").await;
    assert_eq!((names(&delivery), f.asked().len()), (vec!["deploy"], 2));
    assert!(delivery.text.contains("Deploy body.") && delivery.text.contains("needs deploy"));
    let kept = json!({ "role": "user", "content": delivery.text,
        "skillReferences": delivery.references });
    let kept = [serde_json::from_value(kept).expect("a message")];
    let again = f.scout.before_turn("s", &kept, 2000).await.expect("a turn");
    assert!(again.is_none());
    assert!(
        f.turn("s")
            .await
            .expect("restored")
            .text
            .contains("Deploy body.")
    );
    f.activations.clear("s");
    assert!(f.turn("s").await.is_none());
    f.scout.dispose().await;
}

#[tokio::test]
async fn a_skill_the_model_loaded_is_given_again_once_compaction_removed_it() {
    let fixture = Fixture::new(Setting::Usual, &[]).await;
    let cwd = &fixture._dir;
    let skills = project_skills(cwd).await;
    let tool = create_skill_tool(skills, fixture.activations.clone(), None).expect("tool");
    let ask = async || {
        let mut context = tool_context(cwd);
        context.call_id = Some("c1".into());
        let args = tool.refine(json!({ "name": "deploy" })).expect("arguments");
        tool.execute(args, context).await.expect("result").output
    };
    assert!(ask().await.contains("Deploy body."));
    let kept = Message::Tool(ToolMessage {
        tool_call_id: "c1".into(),
        name: "skill".into(),
        ..ToolMessage::default()
    });
    let history = [kept];
    let turn = fixture.scout.before_turn("test", &history, 4000);
    turn.await.expect("turn");
    assert!(ask().await.contains("already active"));
    let turn = fixture.scout.before_turn("test", &[], 4000);
    turn.await.expect("turn");
    assert!(ask().await.contains("Deploy body."));
}
