//! A summary the model writes in its own context: the request repeats the last one and adds an
//! instruction, so nearly all of it comes from the prompt cache.

use std::sync::Arc;

use fl_base::json::{JsonObject, parse, parse_as, stringify};
use fl_base::markdown::markdown_code;
use fl_base::{Abort, Error, Result, prompt, schema};
use fl_context::split_system_parts;
use fl_events::context_summary::SummaryFields;
use fl_events::event::SummaryStage;
use fl_events::provider::{
    ModelEvent, ModelRequest, StructuredOutputFormat, ToolChoice, response_of_error,
};
use fl_events::{AssistantMessage, EventKind, Message, ToolCall, ToolMessage, UserMessage};
use fl_memory::{
    MemoryRuntime, SummaryReceipts, parse_page_summary, strip_json_fence, summary_output_tokens,
};
use futures_util::StreamExt;
use serde_json::Value;

use crate::options::CompactionOptions;
use crate::sizes::context_estimate;
use crate::vision::vision_messages;

const SCHEMA_INVALID: &str = "summary_schema_invalid";
const JSON_INVALID: &str = "summary_json_invalid";

/// Anthropic caches by headers too, so there the request must not say that tools are off.
fn is_anthropic(options: &CompactionOptions, messages: &[Message]) -> bool {
    let kind = |message: &Message| {
        let data = message.as_assistant()?.provider_data.as_ref()?;
        Some(data.get("kind")? == "anthropic")
    };
    matches!(options.provider.id(), "anthropic" | "anthropic-messages")
        || messages.iter().any(|message| kind(message) == Some(true))
}

fn instruction(schema: &str, focus: Option<&str>, memory: Option<&MemoryRuntime>) -> Message {
    let mut content = format!(
        "{}\n\n# Response schema\n\n{}",
        prompt!("in-context-summary.md", trim),
        markdown_code(schema, "json")
    );
    if let Some(focus) = focus.filter(|focus| !focus.is_empty()) {
        content += &format!("\n\nFocus the summary on: {focus}");
    }
    if let Some(memory) = memory {
        content += &format!("\n\n{}", memory.checkpoint_instructions());
    }
    UserMessage {
        content,
        synthetic: true,
        ephemeral: true,
        ..UserMessage::default()
    }
    .into()
}

/// The last request once more, with the instruction at its end.
async fn request(
    messages: &[Message],
    options: &CompactionOptions,
    signal: &Abort,
    focus: Option<&str>,
    memory: Option<&MemoryRuntime>,
) -> Result<ModelRequest> {
    let schema = match memory {
        Some(_) => schema!("model/page-summary.memory.json"),
        None => schema!("model/page-summary.json"),
    };
    let schema = schema.trim_end();
    let mut all = messages.to_vec();
    all.push(instruction(schema, focus, memory));
    let inspect = options.tool_context.inspect_image.as_ref();
    let messages = vision_messages(&Arc::new(all), inspect, signal).await?;
    let system = split_system_parts(&options.system, &options.system_parts);
    let used = context_estimate(&options.system, &messages, &*options.tools);
    let max_tokens = summary_output_tokens(
        options.max_tokens,
        options.reasoning,
        Some(options.limits.window.saturating_sub(used)),
    );
    let waiting = options.tools.waiting_specs();
    let plain = is_anthropic(options, &messages);
    let format = StructuredOutputFormat {
        name: "page_summary".to_owned(),
        schema: parse_as::<JsonObject>(schema)?,
        strict: false,
    };
    Ok(ModelRequest {
        model: options.provider.model().to_owned(),
        system: system.static_text,
        system_dynamic: Some(system.dynamic_text).filter(|text| !text.is_empty()),
        messages,
        tools: Arc::new(options.tools.specs()),
        deferred_tools: (!waiting.is_empty()).then_some(waiting),
        max_tokens,
        reasoning: options.reasoning,
        variant: options.variant.clone(),
        tool_choice: (!plain).then_some(ToolChoice::None),
        response_format: (!plain).then_some(format),
        prompt_cache_key: Some(format!("flecten:{}", options.tool_context.session_id)),
        ..ModelRequest::default()
    })
}

async fn stream(
    options: &CompactionOptions,
    signal: &Abort,
    receipts: &mut SummaryReceipts<'_>,
    request: ModelRequest,
) -> Result<AssistantMessage> {
    let mut events = options.provider.stream(request, signal.clone(), None);
    let mut turn = AssistantMessage::default();
    while let Some(event) = events.next().await {
        match event? {
            ModelEvent::Text { delta } => turn.content += &delta,
            ModelEvent::Reasoning { delta } => turn.reasoning += &delta,
            ModelEvent::ToolCall { id, name, args, .. } => turn.tool_calls.push(ToolCall {
                id,
                name,
                args,
                extra_content: None,
            }),
            ModelEvent::ProviderData { data } => turn.provider_data = Some(data),
            other => receipts.note(other),
        }
    }
    Ok(turn)
}

/// Tells the model that its calls did not run. The refused turn stays in the request, so the cached
/// start is the same.
fn refuse_calls(request: &ModelRequest, turn: AssistantMessage) -> ModelRequest {
    let refusal = prompt!("loop/summary-tool-rejection.md", trim);
    let results: Vec<Message> = turn
        .tool_calls
        .iter()
        .map(|call| {
            ToolMessage {
                tool_call_id: call.id.clone(),
                name: call.name.clone(),
                content: refusal.clone().into_owned(),
                is_error: Some(true),
                ..ToolMessage::default()
            }
            .into()
        })
        .collect();
    let mut messages = request.messages.to_vec();
    messages.push(turn.into());
    messages.extend(results);
    ModelRequest {
        messages: Arc::new(messages),
        ..request.clone()
    }
}

/// The text of the answer. A provider that refuses the format is asked without it, and a model that
/// calls tools instead is asked once more.
async fn ask(
    options: &CompactionOptions,
    signal: &Abort,
    receipts: &mut SummaryReceipts<'_>,
    mut request: ModelRequest,
) -> Result<String> {
    let mut answer = stream(options, signal, receipts, request.clone()).await;
    let refused = |error: &Error| matches!(error.status(), Some(400 | 422));
    if request.response_format.is_some()
        && answer.as_ref().is_err_and(refused)
        && !signal.is_aborted()
    {
        request.response_format = None;
        answer = stream(options, signal, receipts, request.clone()).await;
    }
    let turn = answer?;
    let silent = fl_base::strings::trim(&turn.content).is_empty();
    if !silent || turn.tool_calls.is_empty() || signal.is_aborted() {
        return Ok(turn.content);
    }
    let again = refuse_calls(&request, turn);
    Ok(stream(options, signal, receipts, again).await?.content)
}

/// The fields of an answer and what it wants to remember, or the reason it is no summary.
fn read_answer(
    text: &str,
    remembers: bool,
) -> Result<(SummaryFields, Option<Value>), &'static str> {
    if !remembers {
        return parse_page_summary(text)
            .map(|fields| (fields, None))
            .ok_or(SCHEMA_INVALID);
    }
    let answer = parse(strip_json_fence(text)).map_err(|_| JSON_INVALID)?;
    let Value::Object(mut answer) = answer else {
        return Err(SCHEMA_INVALID);
    };
    let candidates = answer.shift_remove("memoryCandidates");
    let fields = parse_page_summary(&stringify(&Value::Object(answer))).ok_or(SCHEMA_INVALID)?;
    Ok((fields, candidates))
}

/// Asks the model of the run for a summary of `messages`. `None` when it gave none, which is
/// reported; an error only when the run stops. `focus` is in the language of the model.
pub(crate) async fn warm_summary(
    messages: &[Message],
    options: &CompactionOptions,
    signal: &Abort,
    focus: Option<&str>,
    memory: Option<&MemoryRuntime>,
) -> Result<Option<SummaryFields>> {
    let failed = |stage, reason: String| {
        (options.emit)(EventKind::ContextSummaryFailed { stage, reason });
    };
    let mut receipts = SummaryReceipts::new(&*options.emit, options.provider.model());
    let answer = match request(messages, options, signal, focus, memory).await {
        Ok(request) => {
            let answer = ask(options, signal, &mut receipts, request).await;
            if let Err(error) = &answer
                && !signal.is_aborted()
            {
                receipts.failed(error);
            }
            receipts.finish();
            answer
        }
        Err(error) => Err(error),
    };
    let text = match answer {
        Ok(text) => text,
        Err(error) => {
            signal.check()?;
            let reason = response_of_error(&error).map_or_else(
                || error.code.as_str().to_owned(),
                |response| response.outcome,
            );
            failed(SummaryStage::Provider, reason);
            return Ok(None);
        }
    };
    let (fields, candidates) = match read_answer(&text, memory.is_some()) {
        Ok(answer) => answer,
        Err(reason) => {
            failed(SummaryStage::Schema, reason.to_owned());
            return Ok(None);
        }
    };
    // What cannot be remembered is a notice for the next turn; the summary itself is fine.
    if let (Some(memory), Some(candidates)) = (memory, candidates)
        && candidates != Value::Array(Vec::new())
        && let Err(error) = memory.capture(candidates, messages, messages).await
    {
        memory.checkpoint_failed(&error);
    }
    Ok(Some(fields))
}
