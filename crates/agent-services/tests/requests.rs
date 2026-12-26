//! Small tasks, image descriptions and what a chat costs.

use std::sync::{Arc, Mutex};

use fl_agent_services::{RunSpend, SmallTasks, Vision, clean_small_task_output, vision_target};
use fl_base::Abort;
use fl_config::{parse_provider_config, small_tasks_target};
use fl_events::provider::{ModelEvent, StopReason};
use fl_events::{Event, ImagePart};
use fl_ports::testing::{ScriptedProvider, text_turn};
use fl_ports::{SessionLogs, TextGenerator, VisionDescriber};
use serde_json::{Value, json};

use crate::support::{Logs, config, make, source};

fn event(value: Value) -> Event {
    Event::parse(value).unwrap()
}

#[test]
fn small_task_output_and_target() {
    assert_eq!(
        clean_small_task_output("\"Check git status.\"\nExtra", 80),
        "Check git status"
    );
    assert_eq!(
        clean_small_task_output("`Run unit tests`", 80),
        "Run unit tests"
    );
    assert_eq!(
        clean_small_task_output("  Fix login loop... ", 72),
        "Fix login loop"
    );
    let mut config = config();
    assert!(small_tasks_target(&config).is_none());
    config.small_tasks = serde_json::from_value(json!({"provider": "", "model": "cheap"})).unwrap();
    assert_eq!(small_tasks_target(&config).unwrap().provider, "local");
    config.small_tasks = serde_json::from_value(json!({"provider": "", "model": "gone"})).unwrap();
    assert!(small_tasks_target(&config).is_none());
}

#[tokio::test]
async fn explains_a_command_once_inside_a_worker() {
    let mut config = config();
    config.small_tasks = serde_json::from_value(json!({"provider": "", "model": "cheap"})).unwrap();
    let provider = ScriptedProvider::new(vec![text_turn("Shows the status.")]);
    let logs = Arc::new(Logs::default());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let publish = {
        let seen = seen.clone();
        Arc::new(move |event: Event| {
            seen.lock()
                .unwrap()
                .push(serde_json::to_value(event).unwrap())
        })
    };
    let tasks = SmallTasks::new(source(config), make(&provider), logs, publish);
    let call = event(json!({
        "type": "worker.event", "sessionId": "s1",
        "event": {"type": "tool.started", "sessionId": "s1",
                  "call": {"id": "c1", "name": "terminal", "args": {"operation": "run", "command": "git status"}}},
    }));
    tasks.note(&call);
    tasks.note(&call);
    for _ in 0..200 {
        if seen.lock().unwrap().len() >= 2 {
            break;
        }
        tokio::task::yield_now().await;
    }
    tasks.dispose().await;
    let seen = seen.lock().unwrap();
    assert_eq!(provider.requests().len(), 1);
    assert_eq!(seen[0]["purpose"], "small_tasks");
    assert_eq!(seen[1]["type"], "worker.event");
    assert_eq!(seen[1]["event"]["type"], "tool.explained");
    assert_eq!(seen[1]["event"]["explanation"], "Shows the status");
}

/// The first message and the fifth name a chat, unless the person named it in between.
#[tokio::test]
async fn a_chat_is_named_twice_but_never_over_the_name_of_the_person() {
    for named in [false, true] {
        let mut config = config();
        config.small_tasks =
            serde_json::from_value(json!({"provider": "", "model": "cheap"})).unwrap();
        let answers = ["Initial auth setup", "OAuth login flow"].map(text_turn);
        let provider = ScriptedProvider::new(answers.into());
        let logs = Arc::new(Logs::default());
        let titles = Arc::new(Mutex::new(Vec::new()));
        let publish = {
            let titles = titles.clone();
            Arc::new(move |event: Event| {
                let event = serde_json::to_value(event).unwrap();
                if event["type"] == "session.titled" {
                    titles.lock().unwrap().push(event["title"].clone());
                }
            })
        };
        let tasks = SmallTasks::new(source(config), make(&provider), logs.clone(), publish);
        for step in 1..=5 {
            let started = event(
                json!({"type": "session.started", "sessionId": "s", "provider": "local",
                "model": "m", "prompt": format!("Prompt {step}")}),
            );
            logs.persist(started.clone()).await.unwrap();
            tasks.note(&started);
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            let done = json!({"type": "message.finished", "sessionId": "s", "text": "ok", "reasoning": "",
                "toolCalls": [], "summary": format!("Did step {step}")});
            logs.persist(event(done)).await.unwrap();
            if named && step == 2 {
                let title = json!({"type": "session.titled", "sessionId": "s", "title": "Mine", "source": "user"});
                logs.persist(event(title)).await.unwrap();
            }
        }
        tasks.dispose().await;
        let titles = titles.lock().unwrap();
        if named {
            assert_eq!(*titles, ["Initial auth setup"]);
            continue;
        }
        assert_eq!(*titles, ["Initial auth setup", "OAuth login flow"]);
        let asked = provider.requests()[1].messages[0].content().to_owned();
        for text in ["Agent summaries:", "Did step 4", "Prompt 5"] {
            assert!(asked.contains(text), "{asked}");
        }
    }
}

#[tokio::test]
async fn a_cut_text_is_refused() {
    let turn = vec![
        Ok(ModelEvent::Text {
            delta: "half".into(),
        }),
        Ok(ModelEvent::Done {
            reason: StopReason::MaxTokens,
            response: None,
        }),
    ];
    let provider = ScriptedProvider::new(vec![turn]);
    let logs = Arc::new(Logs::default());
    let tasks = SmallTasks::new(source(config()), make(&provider), logs, Arc::new(|_| {}));
    let error = tasks
        .generate("s", "c", None, Abort::new())
        .await
        .unwrap_err();
    assert_eq!(
        error.message,
        "The model's reply was cut off before its end."
    );
}

#[tokio::test]
async fn images_are_described_by_the_cheapest_model_and_cached() {
    let config = config();
    assert_eq!(vision_target(&config).unwrap().1, "cheap");
    let provider = ScriptedProvider::new(vec![text_turn("A cat.")]);
    let vision = Vision::new(Arc::new(config), make(&provider));
    let image: ImagePart =
        serde_json::from_value(json!({"mediaType": "image/png", "data": "AAAA"})).unwrap();
    let costs = Arc::new(Mutex::new(Vec::new()));
    for _ in 0..2 {
        let seen = costs.clone();
        let on_usage = Arc::new(move |told: fl_events::vision::VisionUsage| {
            seen.lock().unwrap().push((told.price)(&told.usage));
        });
        let text = vision
            .describe(image.clone(), None, Abort::new(), on_usage)
            .await
            .unwrap();
        assert_eq!(text, "A cat.");
    }
    assert_eq!(provider.requests().len(), 1);
    assert_eq!(costs.lock().unwrap().len(), 1);
    let cancelled = Abort::new();
    cancelled.cancel();
    let refused = vision
        .describe(image, Some("x".into()), cancelled, Arc::new(|_| {}))
        .await;
    assert!(refused.is_err());
    assert_eq!(provider.requests().len(), 1);
}

#[test]
fn only_a_priced_model_that_reads_images_describes_them() {
    let mut config = config();
    let models = json!({
        "generator": { "vision": true, "modalities": { "output": ["image"] }, "cost": { "input": 0, "output": 0 } },
        "off": { "vision": true, "disabled": true, "cost": { "input": 0, "output": 0 } },
        "unpriced": { "vision": true },
        "denied": { "vision": false, "modalities": { "input": ["image"] }, "cost": { "input": 0, "output": 0 } },
        "cheap": { "vision": true, "tools": false, "cost": { "input": 0.1, "output": 0.2 } },
    });
    let provider = |models: Value| {
        parse_provider_config(json!({ "protocol": "openai-chat", "baseUrl": "http://127.0.0.1:1/v1", "models": models })).unwrap()
    };
    config.providers.insert("local".into(), provider(models));
    config.providers.insert(
        "other".into(),
        provider(json!({ "eyes": { "vision": true } })),
    );
    let mut target = |provider: &str, model: &str| {
        config.vision =
            Some(serde_json::from_value(json!({ "provider": provider, "model": model })).unwrap());
        vision_target(&config).map_err(|error| error.message)
    };
    assert_eq!(target("", "").unwrap(), ("local".into(), "cheap".into()));
    assert_eq!(
        target("other", "eyes").unwrap(),
        ("other".into(), "eyes".into())
    );
    assert!(
        target("other", "")
            .unwrap_err()
            .starts_with("No priced vision model")
    );
    assert!(target("local", "denied").is_err());
}

#[tokio::test]
async fn an_image_is_described_with_the_settings_of_its_own_model() {
    let mut config = config();
    config.reasoning = Some(serde_json::from_value(json!("max")).unwrap());
    config.variant = Some("parent".into());
    let mut model = json!({ "vision": true, "output": 16_000, "cost": { "input": 1, "output": 2 }, "reasoning": true });
    model["variants"] =
        json!({ "careful": { "maxOutputTokens": 512 }, "quick": { "maxOutputTokens": 256 } });
    let provider = json!({ "protocol": "openai-chat", "baseUrl": "http://127.0.0.1:1/v1", "models": { "eyes": model } });
    config
        .providers
        .insert("local".into(), parse_provider_config(provider).unwrap());
    let image: ImagePart =
        serde_json::from_value(json!({ "mediaType": "image/png", "data": "AA==" })).unwrap();
    for (settings, reasoning, variant) in [
        (
            json!({ "reasoning": "high", "variant": "careful" }),
            "high",
            Some("careful"),
        ),
        (
            json!({ "reasoning": "low", "variant": "quick" }),
            "low",
            Some("quick"),
        ),
        (json!({}), "none", None),
    ] {
        let mut vision = json!({ "provider": "", "model": "" });
        vision
            .as_object_mut()
            .unwrap()
            .extend(settings.as_object().unwrap().clone());
        config.vision = Some(serde_json::from_value(vision).unwrap());
        let provider = ScriptedProvider::new(vec![text_turn("A chart.")]);
        let vision = Vision::new(Arc::new(config.clone()), make(&provider));
        vision
            .describe(image.clone(), None, Abort::new(), Arc::new(|_| {}))
            .await
            .unwrap();
        let request = &provider.requests()[0];
        assert_eq!(
            (request.model.as_str(), request.variant.as_deref()),
            ("eyes", variant)
        );
        assert_eq!(
            (json!(request.reasoning), request.max_tokens),
            (json!(reasoning), 16_000)
        );
    }
    config.vision = Some(
        serde_json::from_value(json!({ "provider": "", "model": "", "variant": "gone" })).unwrap(),
    );
    let provider = ScriptedProvider::new(Vec::new());
    let vision = Vision::new(Arc::new(config), make(&provider));
    let refused = vision
        .describe(image, None, Abort::new(), Arc::new(|_| {}))
        .await
        .unwrap_err();
    assert!(
        refused.message.starts_with("Choose a variant"),
        "{}",
        refused.message
    );
    assert!(provider.requests().is_empty());
}

#[test]
fn spend_adds_twin_reviews_and_forgets_at_a_new_message() {
    let mut spend = RunSpend::default();
    let started = json!({"type": "session.started", "sessionId": "s", "provider": "p", "model": "m", "prompt": "go"});
    let budget = |cost: f64| {
        json!({"type": "budget", "sessionId": "s", "budget": {
            "limits": {}, "spent": {"tokens": 1, "costUsd": cost, "wallClockMs": 1},
        }})
    };
    spend.note(&event(started.clone()));
    spend.note(&event(budget(1.0)));
    assert_eq!(spend.get("s").unwrap().cost, Some(1.0));
    spend.note(&event(
        json!({"type": "twin.activity", "sessionId": "s", "activity": {
            "taskId": "t", "phase": "final", "state": "running", "emotion": "calm", "voice": "",
            "instructions": "", "entryIds": [], "corrections": 0, "provider": "p", "model": "m",
            "usage": {"input": 1, "output": 1, "cached": 0, "costUsd": 0.5},
        }}),
    ));
    assert_eq!(spend.get("s").unwrap().cost, Some(1.5));
    spend.note(&event(started));
    spend.note(&event(budget(2.0)));
    assert_eq!(spend.get("s").unwrap().cost, Some(2.0));
}
