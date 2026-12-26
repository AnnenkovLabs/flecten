//! The cheap check whether an event is worth a turn of the line.

use std::sync::Arc;
use std::time::Duration;

use fl_base::redact::Redactor;
use fl_base::{Error, Result, abortable, json, prompt, utf16};
use fl_config::{HarnessConfig, cost_of, model_of, small_tasks_target};
use fl_events::event::ErrorEvent;
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_events::{Event as RunEvent, Message};
use fl_proto::model_choice::ModelChoice;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto_services::lines::LinesJournalKind;
use fl_proto_services::lines_acts::LINES_GATE_FAILED;
use futures_util::StreamExt;
use serde::Deserialize;

use crate::greeting::open_threads;
use crate::line::{EXCERPT, Line};
use crate::lock;
use crate::model::{Wanted, target};
use crate::runtime::LinesRuntime;

const LIMIT: Duration = Duration::from_secs(30);

/// What happened, for the gate.
pub(crate) struct Event<'a> {
    pub kind: LinesJournalKind,
    pub source: &'a str,
    pub body: &'a str,
}

/// The answer of the gate.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Gate {
    pub act: bool,
    pub reason: String,
    pub cost: Option<f64>,
}

#[derive(Deserialize)]
struct Answer {
    act: bool,
    reason: String,
}

/// The model of the gate: the one the line names, else the one for small tasks.
fn gate_config(config: &HarnessConfig, named: Option<String>) -> HarnessConfig {
    let named = named.map(Wanted::Id);
    let small = || {
        let small = small_tasks_target(config)?;
        Some(Wanted::Choice(ModelChoice {
            provider: small.provider,
            model: small.model,
            reasoning: Some(small.reasoning),
            variant: small.variant,
        }))
    };
    target(config, named.or_else(small))
}

async fn ask(
    line: &Arc<Line>,
    config: &HarnessConfig,
    event: Event<'_>,
    cost: &mut Option<f64>,
) -> Result<Answer> {
    let options = &line.home.options;
    let provider = options.models.provider(config);
    let presence = line.home.presence().describe();
    let open = open_threads(&lock(&line.book));
    let lands = line.memory.body("what-lands").await?;
    let content = [
        "## Event",
        event.kind.as_str(),
        event.source,
        &presence,
        event.body,
        "## Open threads",
        &open,
        "## What lands",
        &lands,
    ]
    .join("\n\n");
    let request = ModelRequest {
        model: config.model.clone(),
        system: prompt!("lines/gate.md", trim).to_string(),
        messages: Arc::new(vec![Message::user(content)]),
        // Models that cannot turn reasoning off spend it from the same budget.
        max_tokens: 4096,
        reasoning: Some(ReasoningEffort::None),
        ..ModelRequest::default()
    };
    let signal = line.signal.with_timeout(LIMIT);
    let mut stream = provider.stream(request, signal.clone(), None);
    let read = async {
        let mut text = String::new();
        while let Some(item) = stream.next().await {
            match item? {
                ModelEvent::Text { delta } => text.push_str(&delta),
                ModelEvent::Usage { usage, .. } => {
                    let model = model_of(config, &config.provider, &config.model);
                    let price = cost_of(&usage, model, config.variant.as_deref());
                    *cost = Some(cost.unwrap_or_default() + price.unwrap_or_default());
                }
                _ => {}
            }
        }
        Ok::<_, Error>(text)
    };
    let text = abortable(Box::pin(read), &signal).await?;
    Ok(json::read(json::parse_model_json(&text)?)?)
}

impl LinesRuntime {
    /// Connects the diagnostics log. Such an event is not published: it would reach the screen.
    pub fn record_to(&self, log: impl Fn(&RunEvent) + Send + Sync + 'static) {
        let _ = self.diagnostics.set(Box::new(log));
    }
}

fn report(line: &Line, config: &HarnessConfig, error: &Error) {
    let secrets = (line.home.options.secrets)(config);
    let message = format!(
        "Wake check on {}/{}: Error: {}",
        config.provider, config.model, error.message
    );
    let failed = ErrorEvent {
        code: "gate_failed".to_owned(),
        message: Redactor::new(&secrets).text(&message).into_owned(),
        ..ErrorEvent::default()
    };
    let session = lock(&line.book).session_id.clone();
    if let Some(log) = line.home.diagnostics.get() {
        log(&RunEvent::new(&session, failed.into()));
    }
}

/// Asks whether the event may wake the line. A skipped event is lost for a day through its key, so
/// a gate that fails wakes the line.
pub(crate) async fn check_gate(line: &Arc<Line>, event: Event<'_>) -> Gate {
    let mut cost = None;
    let named = lock(&line.book).line.gate_model.clone();
    let config = gate_config(&(line.home.options.config)(), named);
    match ask(line, &config, event, &mut cost).await {
        Ok(answer) => Gate {
            act: answer.act,
            reason: utf16::head(&answer.reason, EXCERPT).to_owned(),
            cost,
        },
        Err(error) => {
            if !line.signal.is_aborted() {
                report(line, &config, &error);
            }
            Gate {
                act: !line.signal.is_aborted(),
                reason: LINES_GATE_FAILED.to_owned(),
                cost,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_runs_on_the_small_tasks_model_not_on_a_free_one_nobody_chose() {
        let provider = |model: &str, price: f64| {
            serde_json::json!({ "protocol": "openai-chat", "baseUrl": "https://example.invalid/v1",
                "models": { model: { "cost": { "input": price, "output": price } } } })
        };
        let config = fl_config::parse_config(serde_json::json!({
            "useDefaults": false,
            "providers": { "broken": provider("free", 0.0), "works": provider("small", 1.0) },
            "smallTasks": { "provider": "works", "model": "small" },
            "provider": "works", "model": "small",
        }))
        .unwrap();
        let chosen = gate_config(&config, None);
        assert_eq!((&*chosen.provider, &*chosen.model), ("works", "small"));
        let named = gate_config(&config, Some("broken/free".to_owned()));
        assert_eq!((&*named.provider, &*named.model), ("broken", "free"));
    }
}
