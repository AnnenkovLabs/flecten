//! The private question of the probe and its answer.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use fl_base::{Abort, Error, Result, abortable, json, prompt, utf16};
use fl_events::EventKind;
use fl_events::event::UsagePurpose;
use fl_events::provider::{ModelEvent, ModelRequest, StopReason};
use fl_ports::{ModelStream, ProbeInput};
use fl_proto::str_enum;
use fl_proto::task_progress::{EstimateConfidence, TaskProgress, TaskUnit};
use futures_util::StreamExt;
use serde::Deserialize;

use super::probe::{OpenModelStream, ProbeState, lock};

const MIN_CACHED_SHARE: f64 = 0.75;
const MAX_ANSWER: usize = 512;

str_enum!(Confidence { Low = "low", Medium = "medium", High = "high" });

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    percent: f64,
    confidence: Confidence,
}

/// What happened since the run began.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct RuntimeCounts {
    pub successes: u64,
    pub failures: u64,
    pub pages: u64,
    pub delegated: u64,
    pub revisions: u64,
    pub retries: u64,
}

/// Sends the question. `None` is an answer that does not count.
pub(super) async fn ask(
    open: &OpenModelStream,
    input: &ProbeInput,
    request: ModelRequest,
    signal: &Abort,
    state: &Mutex<ProbeState>,
) -> Result<Option<(u8, EstimateConfidence)>> {
    let received = AtomicBool::new(false);
    let model = request.model.clone();
    let stream = open(
        input.provider.clone(),
        request,
        signal.clone(),
        input.services.clone(),
    );
    let reading = read(stream, input, &model, signal, state, &received);
    let text = abortable(Box::pin(reading), signal).await;
    if !received.load(Ordering::Relaxed) {
        lock(state).cold = true;
        (input.emit)(EventKind::UsageUnavailable {
            purpose: Some(UsagePurpose::Progress),
            provider: Some(input.provider.id().to_owned()),
            model: Some(model),
        });
        return text.map(|_| None);
    }
    text?.map_or(Ok(None), |text| parse(&text))
}

/// Reads the answer and books its receipt. `None` when it is more than a short text.
async fn read(
    mut stream: ModelStream,
    input: &ProbeInput,
    model: &str,
    signal: &Abort,
    state: &Mutex<ProbeState>,
    received: &AtomicBool,
) -> Result<Option<String>> {
    let mut text = String::new();
    let mut finished = false;
    let mut valid = true;
    while let Some(event) = stream.next().await {
        let event = event?;
        if signal.is_aborted() {
            break;
        }
        match event {
            ModelEvent::Text { delta } => {
                if utf16::len(&text) + utf16::len(&delta) > MAX_ANSWER {
                    valid = false;
                } else {
                    text.push_str(&delta);
                }
            }
            ModelEvent::ToolCall { .. }
            | ModelEvent::ToolCallProgress { .. }
            | ModelEvent::Route { .. } => valid = false,
            ModelEvent::Done { reason, .. } => finished = reason == StopReason::End,
            ModelEvent::Usage {
                provider,
                model: answered,
                usage,
                ..
            } => {
                received.store(true, Ordering::Relaxed);
                if !is_cached(usage.input, usage.cached) {
                    lock(state).cold = true;
                }
                (input.emit)(EventKind::Usage {
                    usage,
                    purpose: Some(UsagePurpose::Progress),
                    provider: Some(provider.unwrap_or_else(|| input.provider.id().to_owned())),
                    model: Some(answered.unwrap_or_else(|| model.to_owned())),
                    duration_ms: None,
                });
            }
            _ => {}
        }
    }
    Ok((valid && finished).then_some(text))
}

fn parse(text: &str) -> Result<Option<(u8, EstimateConfidence)>> {
    let Answer {
        percent,
        confidence,
    } = json::parse_as(text)?;
    if percent.fract() != 0.0 || !(0.0..=95.0).contains(&percent) {
        return Err(Error::invalid(
            "The estimate is not a whole percent from 0 through 95.",
        ));
    }
    let confidence = match confidence {
        Confidence::Low => return Ok(None),
        Confidence::Medium => EstimateConfidence::Medium,
        Confidence::High => EstimateConfidence::High,
    };
    Ok(Some((percent as u8, confidence)))
}

/// The question with the facts of the run.
pub(super) fn question(
    p: &TaskProgress,
    now: i64,
    elapsed: f64,
    last_ms: f64,
    seen: &RuntimeCounts,
) -> String {
    let seconds = |ms: f64| (ms / 1000.0).floor() as i64;
    let mut lines = vec![
        prompt!("task-progress.md", trim).into_owned(),
        format!(
            "- Active seconds: {}. Wall seconds: {}.",
            seconds(elapsed),
            seconds((now - p.started_at) as f64)
        ),
        format!(
            "- Active seconds since last sample or start: {}.",
            seconds(elapsed - last_ms)
        ),
        format!(
            "- Productive rounds: {}. Verification: {}.",
            p.rounds,
            p.check.as_str()
        ),
        format!(
            "- Since this run began: {} successful tool calls, {} failed, {} provider retries.",
            seen.successes, seen.failures, seen.retries
        ),
        format!(
            "- Completed pages: {}. Successful delegated tasks: {}. Scope revisions: {}.",
            seen.pages, seen.delegated, seen.revisions
        ),
    ];
    if let Some(detail) = p.detail.filter(|detail| detail.unit != TaskUnit::Rounds) {
        let total = detail
            .total
            .map_or_else(|| "unknown".to_owned(), |total| total.to_string());
        lines.push(format!(
            "- {}: {} of {total}.",
            detail.unit.as_str(),
            detail.done
        ));
    }
    lines.join("\n")
}

pub(super) fn is_cached(input: u64, cached: u64) -> bool {
    input > 0 && cached as f64 >= input as f64 * MIN_CACHED_SHARE
}
