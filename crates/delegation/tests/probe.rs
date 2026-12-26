use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_base::time::now_ms;
use fl_delegation::progress::{ProgressProbe, TaskProgressEstimator};
use fl_events::provider::{ModelEvent, ModelRequest, StopReason};
use fl_events::{EventKind, Message, Usage};
use fl_ports::ProbeInput;
use fl_ports::testing::ScriptedProvider;
use serde_json::json;

use crate::support::Events;

const HOT: u64 = 9_500;

struct Harness {
    provider: Arc<ScriptedProvider>,
    probe: ProgressProbe,
    charges: Events,
    estimates: Arc<Mutex<Vec<u8>>>,
}

impl Harness {
    fn new(events: Vec<ModelEvent>) -> Self {
        Self {
            provider: ScriptedProvider::new(vec![events.into_iter().map(Ok).collect()]),
            probe: ProgressProbe::new(Arc::new(|provider, request, signal, _| {
                provider.stream(request, signal, None)
            })),
            charges: Events::default(),
            estimates: Arc::default(),
        }
    }

    fn sample(&self, active_ms: f64, rounds: u64, cached: u64) {
        let mut progress = TaskProgressEstimator::new("task", now_ms(), None, 6)
            .progress()
            .clone();
        progress.active_ms = active_ms;
        progress.rounds = rounds;
        let estimates = self.estimates.clone();
        self.probe.sample(
            ProbeInput {
                request: ModelRequest {
                    purpose: None,
                    model: "scripted-model".to_owned(),
                    system: "system".to_owned(),
                    system_dynamic: None,
                    messages: Arc::default(),
                    tools: Arc::default(),
                    deferred_tools: None,
                    max_tokens: 4096,
                    temperature: None,
                    reasoning: None,
                    variant: None,
                    api_model: None,
                    tool_choice: None,
                    unforced_max_tokens: None,
                    parallel_tool_calls: None,
                    prompt_cache_key: Some("chat".to_owned()),
                    response_format: None,
                    tool_aliases: None,
                },
                provider: self.provider.clone(),
                services: None,
                signal: Abort::new(),
                stop_signal: None,
                usage: Usage {
                    input: 10_000,
                    cached,
                    output: 16,
                    ..Usage::default()
                },
                emit: self.charges.sink(),
            },
            &progress,
            Box::new(move |estimate| estimates.lock().unwrap().push(estimate.percent)),
        );
    }

    fn estimates(&self) -> Vec<u8> {
        self.estimates.lock().unwrap().clone()
    }
}

fn text(delta: &str) -> ModelEvent {
    ModelEvent::Text {
        delta: delta.to_owned(),
    }
}

fn receipt(cached: u64) -> ModelEvent {
    let usage = Usage {
        input: 10_000,
        cached,
        output: 16,
        ..Usage::default()
    };
    ModelEvent::Usage {
        provider: None,
        model: None,
        attempt_id: None,
        usage,
    }
}

fn end(reason: StopReason) -> ModelEvent {
    ModelEvent::Done {
        reason,
        response: None,
    }
}

async fn settle() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

const GOOD: &str = r#"{"percent":75,"confidence":"high"}"#;

#[tokio::test]
async fn a_cached_run_gets_one_private_question_with_the_facts_of_the_run() {
    let h = Harness::new(vec![text(GOOD), receipt(HOT), end(StopReason::End)]);
    h.sample(35_000.0, 2, HOT);
    settle().await;
    assert_eq!(h.estimates(), [75]);
    let requests = h.provider.requests();
    assert_eq!((requests.len(), requests[0].max_tokens), (1, 256));
    let Some(Message::User(question)) = requests[0].messages.last() else {
        panic!("a question")
    };
    assert!(question.synthetic && question.ephemeral);
    let content = &question.content;
    assert!(
        content.contains("- Active seconds: 35. Wall seconds: 0."),
        "{content}"
    );
    assert!(content.contains("- Productive rounds: 2. Verification: absent."));
    let [EventKind::Usage { purpose, .. }] = &h.charges.all()[..] else {
        panic!("one receipt")
    };
    assert_eq!(purpose.map(|purpose| purpose.as_str()), Some("progress"));
}

#[tokio::test]
async fn short_runs_and_cold_prefixes_are_not_asked_and_a_cold_answer_ends_the_questions() {
    let h = Harness::new(vec![text(GOOD), receipt(0), end(StopReason::End)]);
    h.sample(1_000.0, 2, HOT);
    h.sample(35_000.0, 1, HOT);
    h.sample(35_000.0, 2, 0);
    assert!(h.provider.requests().is_empty());
    h.sample(35_000.0, 2, HOT);
    h.sample(150_000.0, 5, HOT);
    settle().await;
    h.sample(260_000.0, 10, HOT);
    settle().await;
    assert_eq!(h.provider.requests().len(), 1);
}

#[tokio::test]
async fn an_answer_that_does_not_count_is_still_paid_for() {
    let call = ModelEvent::ToolCall {
        id: "1".to_owned(),
        name: "write".to_owned(),
        args: json!({}),
        extra_content: None,
    };
    let done = || end(StopReason::End);
    for events in [
        vec![
            text(r#"{"percent":100,"confidence":"high"}"#),
            receipt(HOT),
            done(),
        ],
        vec![
            text(r#"{"percent":55,"confidence":"low"}"#),
            receipt(HOT),
            done(),
        ],
        vec![text("no json"), receipt(HOT), done()],
        vec![text(GOOD), call, receipt(HOT), done()],
        vec![text(GOOD), receipt(HOT), end(StopReason::MaxTokens)],
        vec![text(GOOD), done()],
    ] {
        let h = Harness::new(events);
        h.sample(35_000.0, 2, HOT);
        settle().await;
        assert_eq!(h.estimates(), Vec::<u8>::new());
        assert_eq!(h.charges.all().len(), 1);
    }
}

#[tokio::test]
async fn a_cancelled_question_reports_an_unknown_cost() {
    let h = Harness::new(vec![text(GOOD), receipt(HOT), end(StopReason::End)]);
    h.sample(35_000.0, 2, HOT);
    h.probe.cancel();
    settle().await;
    assert_eq!(h.estimates(), Vec::<u8>::new());
    assert!(matches!(
        h.charges.all()[0],
        EventKind::UsageUnavailable { .. }
    ));
}
