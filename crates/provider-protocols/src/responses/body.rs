//! The body of a request to the Responses API.

use fl_base::Result;
use fl_config::{ModelConfig, PromptCacheTtl};
use fl_events::message::{AssistantMessage, Message};
use fl_events::provider::ModelRequest;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_provider_wire::ProviderRuntime;
use serde_json::{Value, json};

use super::input::{input_items, without_orphan_reasoning};
use crate::compat::{
    add_extra_fields, api_model, cache_key, from_elsewhere, is_open_router, parallel_tools,
    prompt_cache, response_format, strict_tools, supports_prompt_cache_key, whole_system,
};
use crate::effort_cache::{default_effort, effort_plan};
use crate::fields::{JsonObject, object};
use crate::forced_tools::resolve_tool_choice;
use crate::schema::{Warn, json_schema_format, openai_parameters};
use crate::thinking::{Wanted, cannot_reason, normalize_effort, own_levels};
use crate::tool_order::{SentTool, ordered};

/// What the ChatGPT backend refuses.
const NOT_FOR_ACCOUNTS: [&str; 3] = ["max_output_tokens", "temperature", "prompt_cache_retention"];

/// The effort that goes out for a level, when one does.
fn sent_effort(wanted: Wanted, model: Option<&ModelConfig>) -> Option<ReasoningEffort> {
    let has = |level| own_levels(model).is_some_and(|levels| levels.contains(&level));
    match wanted {
        Wanted::Default => None,
        Wanted::Off => has(ReasoningEffort::None).then_some(ReasoningEffort::None),
        Wanted::Level(effort) => Some(match normalize_effort(effort, model) {
            ReasoningEffort::Max if !has(ReasoningEffort::Max) => ReasoningEffort::Xhigh,
            effort => effort,
        }),
    }
}

/// The `reasoning` field for a level.
fn reasoning_field(wanted: Wanted, model: Option<&ModelConfig>) -> JsonObject {
    let effort = sent_effort(wanted, model);
    object(match (wanted, effort) {
        (Wanted::Level(_), Some(effort)) => {
            json!({ "reasoning": { "effort": effort, "summary": "auto" } })
        }
        (_, Some(effort)) => json!({ "reasoning": { "effort": effort } }),
        (Wanted::Default, None) if model.is_some_and(|model| model.reasoning == Some(true)) => {
            json!({ "reasoning": { "summary": "auto" } })
        }
        (_, None) => json!({}),
    })
}

/// The reasoning field and the input. The field keeps the first recorded level; later ones are
/// items of the input.
fn reasoning_and_input(
    request: &ModelRequest,
    runtime: &ProviderRuntime,
) -> Result<(JsonObject, Vec<Value>)> {
    let model = runtime.model_config(&request.model);
    let wanted = |effort| Wanted::of(effort, model, runtime.config.thinking);
    let plan = effort_plan(request, runtime, |effort| {
        sent_effort(wanted(effort), model).or_else(|| match effort {
            None => default_effort(api_model(request)),
            Some(_) => None,
        })
    });
    let level = plan.as_ref().map_or(request.reasoning, |plan| plan.base);
    let video = super::video::enabled(request, model);
    let mut input = Vec::new();
    for (at, message) in request.messages.iter().enumerate() {
        if let Some(effort) = plan.as_ref().and_then(|plan| plan.updates.get(&at)) {
            input.push(json!({
                "type": "configuration_update",
                "reasoning": { "effort": effort },
            }));
        }
        // Another server's sealed reasoning and item ids are refused, so its answer is rebuilt.
        let rebuilt;
        let message = match message {
            Message::Assistant(answer) if from_elsewhere(answer, &runtime.base_url) => {
                rebuilt = Message::Assistant(AssistantMessage {
                    provider_data: None,
                    ..answer.clone()
                });
                &rebuilt
            }
            message => message,
        };
        input.extend(input_items(
            message,
            runtime.account.as_deref(),
            video,
            &request.messages,
            &runtime.provider_id,
        )?);
    }
    let reasoning = reasoning_field(wanted(level), model);
    Ok((reasoning, without_orphan_reasoning(input)))
}

fn tool_value(tool: &SentTool<'_>, is_strict: bool, warn: &Warn) -> Value {
    let schema = tool.schema;
    let (parameters, strict) = openai_parameters(&schema.name, &schema.parameters, is_strict, warn);
    let mut value = json!({
        "type": "function",
        "name": schema.name,
        "description": schema.description,
        "parameters": parameters,
    });
    if strict {
        value["strict"] = true.into();
    }
    value
}

/// Fails when an attachment cannot go to this API.
pub(super) fn build_responses_body(
    request: &ModelRequest,
    runtime: &ProviderRuntime,
    warn: &Warn,
) -> Result<JsonObject> {
    let model = runtime.model_config(&request.model);
    let (reasoning, input) = reasoning_and_input(request, runtime)?;
    let choice = resolve_tool_choice(request, runtime, &reasoning);
    let is_strict = strict_tools(runtime, model);
    let (tools, _) = ordered(&request.tools);
    let mut tools: Vec<Value> = tools
        .iter()
        .map(|tool| tool_value(tool, is_strict, warn))
        .collect();
    if super::video::enabled(request, model) {
        tools.push(json!({"type":"video_read","execution":"client"}));
    }
    let has_tools = !tools.is_empty();

    let mut body = JsonObject::new();
    let mut put = |key: &str, value: Value| body.insert(key.to_owned(), value);
    put("model", api_model(request).into());
    put("instructions", whole_system(request).into());
    put("input", input.into());
    if has_tools {
        put("tools", tools.into());
    }
    put("stream", true.into());
    put("store", false.into());
    if !cannot_reason(model) {
        put("include", json!(["reasoning.encrypted_content"]));
    }
    put("max_output_tokens", choice.max_tokens.into());
    if let Some(format) = response_format(request, model) {
        let mut fields = object(json!({ "type": "json_schema" }));
        fields.extend(json_schema_format(format, warn));
        put("text", json!({ "format": fields }));
    }
    let takes_temperature = model.is_none_or(|model| model.temperature != Some(false));
    if let Some(temperature) = request.temperature.filter(|_| takes_temperature) {
        put("temperature", temperature.into());
    }
    for (key, value) in reasoning {
        put(&key, value);
    }
    if let Some(parallel) = parallel_tools(runtime, model, request).filter(|_| has_tools) {
        put("parallel_tool_calls", parallel.into());
    }
    let cache = prompt_cache(runtime, model);
    if let Some(ttl) = cache.filter(|_| supports_prompt_cache_key(runtime, model)) {
        if let Some(key) = cache_key(runtime, request) {
            put("prompt_cache_key", key.into());
        }
        if ttl == PromptCacheTtl::OneHour && !is_open_router(runtime) {
            put("prompt_cache_retention", "24h".into());
        }
    }
    if let Some(choice) = choice.tool_choice {
        put("tool_choice", choice.as_str().into());
    }
    add_extra_fields(&mut body, runtime, model, request);
    body.insert("stream".into(), true.into());
    if runtime.account.is_some() {
        for key in NOT_FOR_ACCOUNTS {
            body.shift_remove(key);
        }
    }
    Ok(body)
}
