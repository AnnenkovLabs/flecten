//! The body of a request to the Messages API.

use std::collections::HashMap;

use fl_base::Result;
use fl_config::{ModelConfig, ThinkingOff};
use fl_events::provider::{ModelRequest, ToolChoice};
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_provider_wire::ProviderRuntime;
use serde_json::{Value, json};

use super::deferred::anthropic_tools;
use super::messages::anthropic_messages;
use crate::compat::{
    add_extra_fields, api_model, cache_control, dynamic_system, model_compat, prompt_cache,
    response_format, strict_tools, whole_system,
};
use crate::effort_cache::{default_effort, effort_plan};
use crate::fields::{JsonObject, child, has_type, object, text};
use crate::forced_tools::{documented_claude, resolve_tool_choice};
use crate::schema::{anthropic_schema, claude_strict_schema, strict_schema};
use crate::thinking::{
    Wanted, anthropic_budget, anthropic_effort, is_adaptive, is_always_thinking_minimax,
    is_minimax, own_levels,
};
use crate::tool_order::{SentTool, order_tools};

const MIN_BUDGET: u64 = 1024;

/// `thinking` and `output_config` for a level.
fn thinking_config(
    request: &ModelRequest,
    runtime: &ProviderRuntime,
    effort: Option<ReasoningEffort>,
) -> JsonObject {
    let model = runtime.model_config(&request.model);
    let id = request.model.as_str();
    let effort = match Wanted::of(effort, model, runtime.config.thinking) {
        Wanted::Default => return JsonObject::new(),
        Wanted::Off => return thinking_off(request, model),
        Wanted::Level(effort) => effort,
    };
    let level = json!({ "effort": anthropic_effort(effort, model) });
    if !is_adaptive(id, model) {
        let configured = model.and_then(|model| model.reasoning_budget);
        let budget = anthropic_budget(effort, request.max_tokens, configured);
        if budget < MIN_BUDGET {
            return JsonObject::new();
        }
        let thinking = json!({ "type": "enabled", "budget_tokens": budget });
        let id = id.to_lowercase();
        let has_both = id.contains("opus-4-5") || id.contains("opus-4.5");
        return object(if has_both {
            json!({ "thinking": thinking, "output_config": level })
        } else {
            json!({ "thinking": thinking })
        });
    }
    if is_minimax(id) {
        let takes_level = own_levels(model).is_some() || is_always_thinking_minimax(id);
        let thinking = json!({ "type": "adaptive" });
        return object(if takes_level {
            json!({ "thinking": thinking, "output_config": level })
        } else {
            json!({ "thinking": thinking })
        });
    }
    object(json!({
        "thinking": { "type": "adaptive", "display": "summarized" },
        "output_config": level,
    }))
}

fn thinking_off(request: &ModelRequest, model: Option<&ModelConfig>) -> JsonObject {
    if is_always_thinking_minimax(&request.model) {
        return JsonObject::new();
    }
    let off = model_compat(model, |compat| compat.thinking_off)
        .or_else(|| documented_claude(request, model))
        .unwrap_or(ThinkingOff::Disabled);
    object(match off {
        // A model that always thinks gets its lowest effort instead.
        ThinkingOff::Unavailable => json!({ "output_config": { "effort": "low" } }),
        switch => json!({ "thinking": { "type": switch } }),
    })
}

/// The request keeps the fields of the first recorded level; later levels are messages.
fn planned_thinking(
    request: &ModelRequest,
    runtime: &ProviderRuntime,
) -> (JsonObject, HashMap<usize, ReasoningEffort>) {
    let config = |effort| thinking_config(request, runtime, effort);
    let is_off = |config: &JsonObject| {
        child(config, "thinking").is_some_and(|thinking| !has_type(thinking, "adaptive"))
    };
    let current = config(request.reasoning);
    // The API refuses a new level while thinking is off.
    if is_off(&current) {
        return (current, HashMap::new());
    }
    let plan = effort_plan(request, runtime, |effort| {
        let config = config(effort);
        if is_off(&config) {
            return None;
        }
        let sent = child(&config, "output_config").and_then(|output| text(output, "effort"));
        match (sent, effort) {
            (Some(sent), _) => ReasoningEffort::from_name(sent),
            (None, None) => default_effort(api_model(request)),
            (None, Some(_)) => None,
        }
    });
    match plan {
        Some(plan) => (config(plan.base), plan.updates),
        None => (current, HashMap::new()),
    }
}

/// How the schemas of the tools are sent.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Strictness {
    Off,
    On,
    /// Without a forced call, a strict input is what is left of the guarantee.
    WithinClaude,
}

fn tool_value(tool: &SentTool<'_>, strictness: Strictness) -> Value {
    let SentTool { schema, deferred } = *tool;
    let parameters = &schema.parameters;
    // Waiting tools stay out of the strict grammar, which has room for few tools.
    let strict = match strictness {
        _ if deferred => None,
        Strictness::Off => None,
        Strictness::On => strict_schema(parameters).ok(),
        Strictness::WithinClaude => claude_strict_schema(parameters),
    };
    let is_strict = strict.is_some();
    let mut value = json!({
        "name": schema.name,
        "description": schema.description,
        "input_schema": strict.unwrap_or_else(|| anthropic_schema(parameters)),
    });
    if is_strict {
        value["strict"] = true.into();
    }
    if deferred {
        value["defer_loading"] = true.into();
    }
    value
}

/// A request and what its headers depend on.
pub(super) struct AnthropicBody {
    pub fields: JsonObject,
    /// The model thinks within a budget, not by a level.
    pub has_budget: bool,
}

/// Fails when an attachment cannot go to this API.
pub(super) fn build_anthropic_body(
    request: &ModelRequest,
    runtime: &ProviderRuntime,
) -> Result<AnthropicBody> {
    let model = runtime.model_config(&request.model);
    let (thinking, updates) = planned_thinking(request, runtime);
    let cache = prompt_cache(runtime, model);
    let choice = resolve_tool_choice(request, runtime, &thinking);

    let is_unforced = request.tool_choice == Some(ToolChoice::Required)
        && choice.tool_choice == Some(ToolChoice::Auto);
    let is_documented = documented_claude(request, model).is_some();
    let within_claude = model_compat(model, |compat| compat.strict_tools)
        .unwrap_or(runtime.config.strict_tools || is_documented);
    let strictness = match is_unforced {
        true if within_claude => Strictness::WithinClaude,
        false if strict_tools(runtime, model) => Strictness::On,
        _ => Strictness::Off,
    };

    let sent = anthropic_tools(request, runtime);
    let (tools, cached_tool) = order_tools(sent.tools);
    let mut tool_values: Vec<Value> = tools
        .iter()
        .map(|tool| tool_value(tool, strictness))
        .collect();
    if let (Some(ttl), Some(at)) = (cache, cached_tool)
        // The API refuses a cache breakpoint on a deferred tool.
        && !tools[at].deferred
    {
        tool_values[at]["cache_control"] = cache_control(ttl);
    }

    let mut output_config = child(&thinking, "output_config")
        .cloned()
        .unwrap_or_default();
    if let Some(format) = response_format(request, model) {
        let strict = format.strict.then(|| strict_schema(&format.schema).ok());
        let schema = strict
            .flatten()
            .unwrap_or_else(|| anthropic_schema(&format.schema));
        let format = json!({ "type": "json_schema", "schema": schema });
        output_config.insert("format".into(), format);
    }

    let messages = anthropic_messages(
        &request.messages,
        cache,
        &updates,
        &sent.references,
        &runtime.base_url,
    )?;
    let mut body = JsonObject::new();
    let mut put = |key: &str, value: Value| body.insert(key.to_owned(), value);
    put("model", api_model(request).into());
    put("max_tokens", choice.max_tokens.into());
    if let Some(system) = system_value(request, cache.map(cache_control)) {
        put("system", system);
    }
    put("messages", messages.into());
    if !tool_values.is_empty() {
        put("tools", tool_values.into());
    }
    put("stream", true.into());
    let switch = child(&thinking, "thinking");
    let is_thinking = switch.is_some_and(|thinking| !has_type(thinking, "disabled"));
    let takes_temperature = model.is_none_or(|model| model.temperature != Some(false));
    if let Some(temperature) = request.temperature
        && !is_thinking
        && takes_temperature
    {
        put("temperature", temperature.into());
    }
    if let Some(switch) = switch {
        put("thinking", switch.clone().into());
    }
    if !output_config.is_empty() {
        put("output_config", output_config.into());
    }
    if let Some(choice) = choice.tool_choice {
        let kind = match choice {
            ToolChoice::Required => "any",
            choice => choice.as_str(),
        };
        put("tool_choice", json!({ "type": kind }));
    }
    add_extra_fields(&mut body, runtime, model, request);
    body.insert("stream".into(), true.into());
    let has_budget = switch.is_some_and(|thinking| has_type(thinking, "enabled"));
    Ok(AnthropicBody {
        fields: body,
        has_budget,
    })
}

/// Blocks when a cached prefix ends in the system prompt, else one text.
fn system_value(request: &ModelRequest, cache: Option<Value>) -> Option<Value> {
    let Some(cache) = cache else {
        return Some(whole_system(request))
            .filter(|text| !text.is_empty())
            .map(Value::String);
    };
    let stable = Some(&request.system)
        .filter(|text| !text.is_empty())
        .map(|text| json!({ "type": "text", "text": text, "cache_control": cache }));
    let dynamic = dynamic_system(request).map(|text| json!({ "type": "text", "text": text }));
    let blocks: Vec<Value> = stable.into_iter().chain(dynamic).collect();
    (!blocks.is_empty()).then(|| blocks.into())
}
