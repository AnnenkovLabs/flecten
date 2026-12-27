//! The body of a chat completion.

use fl_base::Result;
use fl_config::{
    MaxTokensParameter, ModelConfig, PromptCacheTtl, ReasoningDetails, ReasoningReplay,
};
use fl_events::message::{AssistantMessage, Message};
use fl_events::provider::ModelRequest;
use fl_provider_wire::ProviderRuntime;
use serde_json::{Value, json};

use super::cache::mark_messages;
use crate::compat::{
    add_extra_fields, api_model, cache_control, cache_key, call_arguments, dynamic_system,
    empty_reasoning, host_of, is_open_router, model_compat, parallel_tools, prompt_cache,
    replay_mode, response_format, strict_tools, supports_prompt_cache_key, whole_system,
};
use crate::fields::{JsonObject, list, object, text};
use crate::forced_tools::resolve_tool_choice;
use crate::input_media::{chat_media, user_parts};
use crate::model_family::uses_completion_tokens;
use crate::schema::{Warn, json_schema_format, openai_parameters};
use crate::thinking::chat_thinking;
use crate::tool_order::{SentTool, ordered};

/// How earlier answers go back to one endpoint.
struct Replay {
    /// The field that takes the reasoning, when the endpoint wants it.
    field: Option<&'static str>,
    /// What stands for reasoning that a message does not have.
    empty: Option<&'static str>,
    has_details: bool,
}

impl Replay {
    fn new(request: &ModelRequest, runtime: &ProviderRuntime, model: Option<&ModelConfig>) -> Self {
        let details = model_compat(model, |compat| compat.reasoning_details)
            .unwrap_or(runtime.config.reasoning_details);
        Self {
            field: match replay_mode(runtime, model) {
                ReasoningReplay::Never => None,
                ReasoningReplay::Alias => Some("reasoning"),
                _ => Some("reasoning_content"),
            },
            empty: empty_reasoning(runtime).filter(|_| !request.tools.is_empty()),
            has_details: is_open_router(runtime) && details != ReasoningDetails::Never,
        }
    }

    /// An answer that ended before its text says nothing, and many services refuse it.
    fn is_empty(&self, message: &Message) -> bool {
        message.as_assistant().is_some_and(|message| {
            message.content.is_empty()
                && message.tool_calls.is_empty()
                && !(self.has_details && open_router_details(message).is_some())
        })
    }

    fn assistant(&self, message: &AssistantMessage) -> Value {
        let filled = |text: &'_ str| (!text.is_empty()).then(|| text.to_owned());
        let mut output = object(json!({
            "role": "assistant",
            "content": filled(&message.content),
        }));
        let details = open_router_details(message).filter(|_| self.has_details);
        let reasoning = filled(&message.reasoning).or_else(|| self.empty.map(str::to_owned));
        if let Some(details) = details {
            output.insert("reasoning_details".into(), details.clone().into());
        } else if let (Some(field), Some(reasoning)) = (self.field, reasoning) {
            output.insert(field.to_owned(), reasoning.into());
        }
        if !message.tool_calls.is_empty() {
            output.insert("tool_calls".into(), tool_calls(message));
        }
        Value::Object(output)
    }

    fn message(&self, message: &Message) -> Result<Value> {
        Ok(match message {
            Message::User(user) if user.images.as_ref().is_none_or(Vec::is_empty) => {
                json!({ "role": "user", "content": user.content })
            }
            Message::User(user) => {
                let part = |content: String| json!({ "type": "text", "text": content });
                json!({ "role": "user", "content": user_parts(user, part, chat_media)? })
            }
            Message::Assistant(answer) => self.assistant(answer),
            Message::Tool(tool) => json!({
                "role": "tool",
                "tool_call_id": tool.tool_call_id,
                "content": tool.content,
            }),
        })
    }
}

fn open_router_details(message: &AssistantMessage) -> Option<&Vec<Value>> {
    let data = message.provider_data.as_ref()?.as_object()?;
    list(data, "details")
        .filter(|details| text(data, "kind") == Some("openrouter") && !details.is_empty())
}

fn tool_calls(message: &AssistantMessage) -> Value {
    let calls = message.tool_calls.iter().map(|call| {
        let mut output = object(json!({ "id": call.id, "type": "function" }));
        // A mark of another protocol means nothing here.
        let extra = call.extra_content.as_ref();
        if let Some(extra) = extra.filter(|extra| extra.get("origin").is_none()) {
            output.insert("extra_content".into(), extra.clone());
        }
        let arguments = call_arguments(&call.args);
        let function = json!({ "name": call.name, "arguments": arguments });
        output.insert("function".into(), function);
        Value::Object(output)
    });
    calls.collect()
}

fn max_tokens_field(model: Option<&ModelConfig>, model_id: &str, base_url: &str) -> &'static str {
    // An Azure deployment has a name of its own, so the address has to say it is OpenAI.
    let is_azure = host_of(base_url).is_some_and(|host| host.ends_with(".openai.azure.com"));
    let own = model.and_then(|model| model.max_tokens_parameter);
    match own.unwrap_or(MaxTokensParameter::Auto) {
        MaxTokensParameter::MaxCompletionTokens => "max_completion_tokens",
        MaxTokensParameter::Auto if is_azure || uses_completion_tokens(model_id) => {
            "max_completion_tokens"
        }
        _ => "max_tokens",
    }
}

fn tool_value(tool: &SentTool<'_>, is_strict: bool, warn: &Warn) -> Value {
    let schema = tool.schema;
    let (parameters, strict) = openai_parameters(&schema.name, &schema.parameters, is_strict, warn);
    let mut function = object(json!({
        "name": schema.name,
        "description": schema.description,
        "parameters": parameters,
    }));
    if strict {
        function.insert("strict".into(), true.into());
    }
    json!({ "type": "function", "function": function })
}

/// OpenAI calls the system prompt of its reasoning models a developer message.
fn system_role(runtime: &ProviderRuntime, model_id: &str) -> &'static str {
    let is_openai = runtime.provider_id == "openai" || runtime.base_url.contains("api.openai.com");
    if is_openai && uses_completion_tokens(model_id) {
        "developer"
    } else {
        "system"
    }
}

/// The system prompt in blocks, so that a cached prefix can end between its two parts.
fn marked_system(request: &ModelRequest, control: &Value) -> Value {
    let stable = Some(&request.system)
        .filter(|text| !text.is_empty())
        .map(|text| json!({ "type": "text", "text": text, "cache_control": control }));
    let dynamic = dynamic_system(request).map(|text| json!({ "type": "text", "text": text }));
    let blocks: Vec<Value> = stable.into_iter().chain(dynamic).collect();
    json!({ "role": "system", "content": blocks })
}

/// Fails when an attachment cannot go to this API.
pub(super) fn build_chat_body(
    request: &ModelRequest,
    runtime: &ProviderRuntime,
    warn: &Warn,
) -> Result<JsonObject> {
    let model = runtime.model_config(&request.model);
    let model_id = api_model(request);
    let thinking = chat_thinking(
        runtime,
        model,
        model_id,
        request.reasoning,
        request.max_tokens,
    );
    let choice = resolve_tool_choice(request, runtime, &thinking);
    let is_router = is_open_router(runtime);
    let cache = prompt_cache(runtime, model);
    let is_claude = {
        let id = model_id.to_lowercase();
        id.contains("claude") || id.starts_with("anthropic/")
    };
    // OpenRouter passes breakpoints on to Claude; the other endpoints cache by themselves.
    let control = cache.filter(|_| is_router && is_claude).map(cache_control);

    let (tools, cached_tool) = ordered(&request.tools);
    let is_strict = strict_tools(runtime, model);
    let mut tools: Vec<Value> = tools
        .iter()
        .map(|tool| tool_value(tool, is_strict, warn))
        .collect();
    if let (Some(control), Some(at)) = (&control, cached_tool) {
        tools[at]["cache_control"] = control.clone();
    }

    let replay = Replay::new(request, runtime, model);
    let sent: Vec<&Message> = request
        .messages
        .iter()
        .filter(|message| !replay.is_empty(message))
        .collect();
    let mut messages: Vec<Value> = sent
        .iter()
        .map(|message| replay.message(message))
        .collect::<Result<_>>()?;
    let system = match &control {
        Some(control) => {
            mark_messages(&mut messages, &sent, control);
            marked_system(request, control)
        }
        None => json!({
            "role": system_role(runtime, model_id),
            "content": whole_system(request),
        }),
    };
    messages.insert(0, system);

    let has_tools = !tools.is_empty();
    let mut body = JsonObject::new();
    let mut put = |key: &str, value: Value| body.insert(key.to_owned(), value);
    put("model", model_id.into());
    put("messages", messages.into());
    if has_tools {
        put("tools", tools.into());
    }
    let has_usage = model_compat(model, |compat| compat.stream_usage);
    if has_usage.unwrap_or(runtime.config.stream_usage) {
        put("stream_options", json!({ "include_usage": true }));
    }
    let limit = max_tokens_field(model, model_id, &runtime.base_url);
    put(limit, choice.max_tokens.into());
    let takes_temperature = model.is_none_or(|model| model.temperature != Some(false));
    if let Some(temperature) = request.temperature.filter(|_| takes_temperature) {
        put("temperature", temperature.into());
    }
    for (key, value) in thinking {
        put(&key, value);
    }
    if let Some(parallel) = parallel_tools(runtime, model, request).filter(|_| has_tools) {
        put("parallel_tool_calls", parallel.into());
    }
    if let Some(ttl) = cache {
        let takes_key = supports_prompt_cache_key(runtime, model);
        if let Some(key) = cache_key(runtime, request).filter(|_| is_router || takes_key) {
            put(
                if is_router {
                    "session_id"
                } else {
                    "prompt_cache_key"
                },
                key.into(),
            );
        }
        if ttl == PromptCacheTtl::OneHour && !is_router && takes_key {
            put("prompt_cache_retention", "24h".into());
        }
    }
    if let Some(choice) = choice.tool_choice {
        put("tool_choice", choice.as_str().into());
    }
    if let Some(format) = response_format(request, model) {
        let format = json_schema_format(format, warn);
        put(
            "response_format",
            json!({ "type": "json_schema", "json_schema": format }),
        );
    }
    add_extra_fields(&mut body, runtime, model, request);
    body.insert("stream".into(), true.into());
    Ok(body)
}
