//! What requests beside the work cost, and what the user is told a chat costs.

use std::sync::{Arc, Mutex};

use fl_agent_services::{ReportInput, RunSpend, Translation, format_subagent_report};
use fl_base::{Abort, BoxFuture, Result};
use fl_events::provider::{ModelEvent, StopReason};
use fl_events::subagent::{SubagentChildResult, SubagentUsage};
use fl_events::{Event, EventKind, UsagePrice};
use fl_ports::testing::{ScriptedProvider, Turn};
use fl_ports::{ModelProvider, RunBudget, TranslationUsage, Translator};
use fl_session::SessionBudget;
use serde_json::{Value, json};

use crate::children::request;
use crate::support::{config, make};

fn fixed(cost: f64) -> UsagePrice {
    Arc::new(move |_| Some(cost))
}

/// The end of an attempt that sent no usage.
fn failed(model: &str) -> ModelEvent {
    let response = json!({
        "protocol": "openai-chat", "provider": "local", "model": model, "attemptId": model,
        "requested": true, "status": "failed", "outcome": "quota", "frames": 0,
        "invalidFrames": 0, "unsupportedFrames": 0, "textBytes": 0, "reasoningBytes": 0,
        "toolCalls": 0, "usage": "missing", "terminal": true, "durationMs": 1,
    });
    ModelEvent::Response {
        response: Box::new(serde_json::from_value(response).unwrap()),
    }
}

fn used(model: &str) -> ModelEvent {
    ModelEvent::Usage {
        provider: Some("local".into()),
        model: Some(model.into()),
        attempt_id: None,
        usage: serde_json::from_value(json!({ "input": 20, "output": 10, "cached": 0 })).unwrap(),
    }
}

fn report() -> Vec<ModelEvent> {
    let args = json!({ "summary": "Verified", "findings": [], "files": [], "openQuestions": [] });
    vec![
        ModelEvent::ToolCall {
            id: "r".into(),
            name: "submit_report".into(),
            args,
            extra_content: None,
        },
        ModelEvent::Done {
            reason: StopReason::ToolUse,
            response: None,
        },
    ]
}

fn turn(parts: Vec<Vec<ModelEvent>>) -> Turn {
    parts.into_iter().flatten().map(Ok).collect()
}

#[tokio::test]
async fn a_report_counts_the_model_that_answered_and_the_one_that_sent_no_bill() {
    let provider = ScriptedProvider::new(vec![
        turn(vec![vec![failed("main"), used("backup")], report()]),
        turn(vec![vec![used("backup")], report()]),
        // A text in the shape of a report is none.
        turn(vec![vec![
            used("backup"),
            ModelEvent::Text {
                delta: r#"{"summary":"x"}"#.into(),
            },
            ModelEvent::Done {
                reason: StopReason::End,
                response: None,
            },
        ]]),
    ]);
    let budget = Arc::new(SessionBudget::new(Default::default(), None, None));
    let events = Arc::<Mutex<Vec<EventKind>>>::default();
    let heard = events.clone();
    let mut request = request(Abort::new());
    request.task_budget = Some(budget.clone());
    request.on_event = Some(Arc::new(move |event| heard.lock().unwrap().push(event)));
    let format = || {
        let result = SubagentChildResult {
            text: "invalid".into(),
            usage: SubagentUsage {
                input: 1.0,
                output: 1.0,
                cost: Some(0.0),
                ..SubagentUsage::default()
            },
            ..SubagentChildResult::default()
        };
        let input = ReportInput {
            request: &request,
            provider: provider.clone() as Arc<dyn ModelProvider>,
            provider_id: "local".into(),
            model: "main".into(),
            reasoning: None,
            variant: None,
            history: Vec::new(),
            max_tokens: 500,
            price: fixed(9.0),
            price_for: Some(Arc::new(|_, model| {
                (model == "backup").then(|| fixed(0.03))
            })),
            cut: false,
        };
        format_subagent_report(input, result)
    };
    let known = || budget.view().accounting.unwrap();
    let first = format().await;
    assert_eq!(first.error, None);
    assert_eq!(
        serde_json::from_str::<Value>(&first.text).unwrap()["summary"],
        "Verified"
    );
    assert_eq!(first.usage.cost, None, "a part of it is unknown");
    assert_eq!(
        (known().missing_requests, known().known_cost_usd),
        (1, Some(0.03))
    );
    assert_eq!(format().await.usage.cost, Some(0.03));
    assert_eq!(
        (known().missing_requests, known().known_cost_usd),
        (1, Some(0.06))
    );
    let error = format().await.error.unwrap();
    assert!(error.contains("Report formatting failed"), "{error}");

    let events = events.lock().unwrap();
    let models: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            EventKind::Usage { model, .. } => model.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(models, ["backup"; 3]);
    let missing = events
        .iter()
        .filter(|event| event.name() == "usage.unavailable");
    assert_eq!(missing.count(), 1);
}

struct Unused;

impl Translator for Unused {
    fn model(&self) -> &str {
        "unused"
    }

    fn translate<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: Abort,
        _: Arc<dyn Fn(TranslationUsage) + Send + Sync>,
    ) -> BoxFuture<'a, Result<fl_ports::Translation>> {
        unreachable!("nothing is translated here")
    }
}

#[test]
fn a_chat_translates_with_one_client_until_the_settings_change() {
    let made = Arc::<Mutex<Vec<(u64, u64)>>>::default();
    let log = made.clone();
    let translation = Translation::new(
        make(&ScriptedProvider::new(Vec::new())),
        Arc::new(move |_, timeout, tokens| {
            log.lock().unwrap().push((timeout, tokens));
            Arc::new(Unused)
        }),
    );
    let mut config = config();
    assert!(translation.options(&config).unwrap().is_none());
    let settings = |model: &str| {
        serde_json::from_value(json!({ "enabled": true, "provider": "local", "model": model }))
            .unwrap()
    };
    config.translation = Some(settings("cheap"));
    let first = translation.options(&config).unwrap().unwrap();
    let again = translation.options(&config).unwrap().unwrap();
    assert!(Arc::ptr_eq(&first.client, &again.client));
    let usage = serde_json::from_value(json!({ "input": 20, "output": 10, "cached": 0 })).unwrap();
    assert!(((first.price)(&usage).unwrap() - 0.00004).abs() < 1e-12);
    config.translation = Some(settings("main"));
    let other = translation.options(&config).unwrap().unwrap();
    assert!(!Arc::ptr_eq(&first.client, &other.client));
    assert_eq!(made.lock().unwrap().len(), 2);
    config.translation = None;
    assert!(translation.options(&config).unwrap().is_none());
}

fn event(value: Value) -> Event {
    Event::parse(value).unwrap()
}

fn twin(task: Option<&str>, phase: &str, state: &str, cost: Option<f64>) -> Event {
    let mut activity = json!({
        "phase": phase, "state": state, "emotion": "calm", "voice": "", "instructions": "",
        "entryIds": [], "corrections": 0, "provider": "p", "model": "m",
    });
    if let Some(task) = task {
        activity["taskId"] = json!(task);
    }
    if state != "running" {
        activity["usage"] = json!({ "input": 10, "output": 5, "cached": 0 });
    }
    if let Some(cost) = cost {
        activity["usage"]["costUsd"] = json!(cost);
    }
    event(json!({ "type": "twin.activity", "sessionId": "s", "activity": activity }))
}

/// A run of the chat, or of its Worker, that cost this much.
fn run(spend: &mut RunSpend, worker: bool, cost: f64) {
    let session = if worker { "s_worker" } else { "s" };
    for inner in [
        json!({ "type": "session.started", "provider": "p", "model": "m", "prompt": "Go" }),
        json!({ "type": "budget", "budget": {
            "limits": {}, "spent": { "tokens": 15, "costUsd": cost, "wallClockMs": 1 },
        } }),
    ] {
        let mut inner = inner;
        inner["sessionId"] = json!(session);
        if worker {
            inner = json!({ "type": "worker.event", "sessionId": "s", "event": inner });
        }
        spend.note(&event(inner));
    }
}

#[test]
fn the_cost_of_a_chat_holds_every_look_of_twin_and_every_run_of_the_worker() {
    let mut spend = RunSpend::default();
    let cost = |spend: &RunSpend| spend.get("s").and_then(|spend| spend.cost);
    // A cancelled look was paid too.
    run(&mut spend, false, 1.0);
    for (state, paid) in [
        ("running", None),
        ("cancelled", Some(2.0)),
        ("running", None),
        ("revise", Some(3.0)),
    ] {
        spend.note(&twin(Some("first"), "prepare", state, paid));
    }
    run(&mut spend, true, 4.0);
    run(&mut spend, true, 5.0);
    assert_eq!(cost(&spend), Some(15.0));

    // A late look belongs to the task it was for, and an unknown price makes the whole unknown.
    let mut spend = RunSpend::default();
    run(&mut spend, false, 1.0);
    spend.note(&twin(Some("first"), "prepare", "running", None));
    spend.note(&twin(Some("second"), "prepare", "running", None));
    spend.note(&twin(Some("first"), "prepare", "cancelled", Some(9.0)));
    spend.note(&twin(Some("second"), "prepare", "revise", Some(2.0)));
    assert_eq!(cost(&spend), Some(3.0));
    spend.note(&twin(Some("second"), "prepare", "error", None));
    assert_eq!(cost(&spend), None);

    // A new message of the user begins at nothing.
    let mut spend = RunSpend::default();
    run(&mut spend, false, 1.0);
    run(&mut spend, true, 4.0);
    spend.note(&twin(None, "final", "running", None));
    spend.note(&twin(None, "final", "revise", Some(2.0)));
    run(&mut spend, true, 3.0);
    spend.note(&twin(None, "final", "pass", Some(1.0)));
    assert_eq!(cost(&spend), Some(11.0));
    run(&mut spend, false, 0.5);
    assert_eq!(cost(&spend), Some(0.5));
}
