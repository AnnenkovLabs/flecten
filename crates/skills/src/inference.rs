//! One separate question to a model, answered as validated JSON.

use std::sync::Arc;
use std::time::Instant;

use fl_base::json::parse_model_json;
use fl_base::{Abort, BoxFuture, Error, Result, abortable};
use fl_events::provider::{ModelEvent, ModelRequest, StopReason, StructuredOutputFormat};
use fl_events::usage::{Usage, UsagePrice};
use fl_events::{AssistantMessage, Message};
use fl_ports::ModelProvider;
use fl_proto::reasoning_effort::ReasoningEffort;
use futures_util::StreamExt;
use serde_json::Value;

/// Room for hidden reasoning plus a short answer.
const MAX_OUTPUT_TOKENS: u64 = 16_000;
const ATTEMPTS: u32 = 2;

/// The model that chooses or describes skills.
#[derive(Clone)]
pub struct SkillModel {
    pub provider: Arc<dyn ModelProvider>,
    pub provider_id: String,
    pub model: String,
    pub reasoning: Option<ReasoningEffort>,
    pub variant: Option<String>,
    pub max_output_tokens: u64,
    pub price: Option<UsagePrice>,
}

/// A question; `system` stays the same between questions so providers can serve it from cache.
pub struct SkillQuestion<'a> {
    pub system: String,
    /// The part that changes with every question.
    pub data: String,
    pub cache_key: &'static str,
    pub format: StructuredOutputFormat,
    /// Takes the usage and the milliseconds it took.
    pub on_usage: &'a (dyn Fn(Usage, f64) + Send + Sync),
    /// Called when the model begins to answer, so it has already read the shared prefix.
    pub on_start: Option<&'a (dyn Fn() + Send + Sync)>,
}

async fn reply(
    target: &SkillModel,
    question: &SkillQuestion<'_>,
    messages: &[Message],
    structured: bool,
    signal: &Abort,
) -> Result<String> {
    let started = Instant::now();
    let request = ModelRequest {
        model: target.model.clone(),
        system: question.system.clone(),
        messages: Arc::new(messages.to_vec()),
        max_tokens: MAX_OUTPUT_TOKENS.min(target.max_output_tokens),
        prompt_cache_key: Some(question.cache_key.to_owned()),
        response_format: structured.then(|| question.format.clone()),
        reasoning: target.reasoning,
        variant: target.variant.clone(),
        ..ModelRequest::default()
    };
    let mut stream = target.provider.stream(request, signal.clone(), None);
    let mut text = String::new();
    let mut complete = false;
    loop {
        let next = abortable(Box::pin(async { Ok(stream.next().await) }), signal).await?;
        let Some(event) = next else { break };
        let event = event?;
        if let Some(on_start) = question.on_start {
            on_start();
        }
        match event {
            ModelEvent::Text { delta } => text.push_str(&delta),
            ModelEvent::Usage { usage, .. } => {
                let usage = Usage {
                    reasoning: None,
                    ..usage
                };
                (question.on_usage)(usage, started.elapsed().as_millis() as f64);
            }
            ModelEvent::Done { reason, .. } => complete = reason == StopReason::End,
            _ => {}
        }
    }
    signal.check()?;
    if !complete {
        return Err(Error::internal(
            "The model stopped before finishing its answer.",
        ));
    }
    Ok(text)
}

/// Asks until `parse` accepts the answer. It never uses forced tool calls, which several current
/// models reject, and falls back when structured output is unsupported.
pub fn ask_for_json<'a>(
    target: &'a SkillModel,
    question: SkillQuestion<'a>,
    parse: &'a (dyn Fn(Value) -> Result<Value> + Send + Sync),
    signal: &'a Abort,
) -> BoxFuture<'a, Result<Value>> {
    Box::pin(async move {
        let mut messages = vec![Message::user(question.data.clone())];
        let mut structured = true;
        let mut attempt = 1;
        loop {
            let text = match reply(target, &question, &messages, structured, signal).await {
                Ok(text) => text,
                Err(error) if structured && matches!(error.status(), Some(400 | 422)) => {
                    structured = false;
                    reply(target, &question, &messages, structured, signal).await?
                }
                Err(error) => return Err(error),
            };
            match parse_model_json(&text).and_then(parse) {
                Ok(value) => return Ok(value),
                Err(error) if attempt >= ATTEMPTS => return Err(error),
                Err(error) => {
                    messages.push(Message::Assistant(AssistantMessage {
                        content: text,
                        ..AssistantMessage::default()
                    }));
                    messages.push(Message::user(format!(
                        "This answer does not match the required JSON format: {error}\n\nReply with the corrected JSON object only."
                    )));
                    attempt += 1;
                }
            }
        }
    })
}
